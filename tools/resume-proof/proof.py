"""Synthetic, single-process reference model; not a production filesystem adapter."""
import hashlib
import os
from pathlib import Path
import tempfile
import unittest

BLOCK = 4096

def identity(path):
    s = path.stat(follow_symlinks=False)
    if (not path.is_file() or path.is_symlink() or not s.st_ino
            or s.st_nlink != 1):
        raise ValueError("unsupported identity")
    return (s.st_dev, s.st_ino)

def digest(data):
    return hashlib.sha256(data).hexdigest()

def source_state(path):
    ident = identity(path)
    s = path.stat()
    if s.st_size > 1024 * 1024:
        raise ValueError("fixture too large")
    data = path.read_bytes()
    return (ident, s.st_size, s.st_mtime_ns, digest(data)), data

def checkpoint(source, requested, actual, part):
    state, data = source_state(source)
    prefix = data[:BLOCK]
    if not prefix or len(prefix) == len(data):
        raise ValueError("must interrupt mid-file")
    with part.open("xb") as f:
        f.write(prefix)
        f.flush()
        os.fsync(f.fileno())
    return (str(source), str(requested), str(actual), state,
            identity(part), len(prefix), digest(prefix))

def resume(record, source, requested, actual, part, cancel=lambda: False,
           apply_metadata=lambda p, s: None):
    paths = (str(source), str(requested), str(actual))
    state, data = source_state(source)
    paths0, state0, part_id, offset, expected_prefix = record[:3], *record[3:]
    if paths != paths0 or state != state0 or identity(part) != part_id:
        raise ValueError("checkpoint identity mismatch")
    if not 0 < offset < len(data) or part.stat().st_size != offset:
        raise ValueError("checkpoint length mismatch")
    if digest(part.read_bytes()) != expected_prefix or digest(data[:offset]) != expected_prefix:
        raise ValueError("checkpoint prefix mismatch")
    def check_cancel():
        if cancel():
            raise InterruptedError("cancel before publication")
    with part.open("r+b") as f:
        if (os.fstat(f.fileno()).st_dev, os.fstat(f.fileno()).st_ino) != part_id:
            raise ValueError("opened different partial")
        f.seek(offset)
        for i in range(offset, len(data), BLOCK):
            check_cancel()
            f.write(data[i:i+BLOCK])
        f.flush()
        os.fsync(f.fileno())
    apply_metadata(part, state)
    if (identity(part) != part_id or part.stat().st_size != len(data)
            or digest(part.read_bytes()) != state[3] or source_state(source)[0] != state):
        raise ValueError("final verification failed")
    check_cancel()
    os.link(part, actual)  # No replace; synthetic model only. Leave alias for identity assertions.
    return offset, len(data) - offset

class Tests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        p = Path(temp.name)
        self.source, self.requested, self.actual, self.part = (
            p / n for n in ("source", "requested", "alternate", ".private-part")
        )
        self.data = bytes(range(256)) * 64
        self.source.write_bytes(self.data)
        self.requested.write_bytes(b"keep me")
        self.args = self.source, self.requested, self.actual, self.part
        self.record = checkpoint(*self.args)

    def unavailable(self, exc, **kwargs):
        with self.assertRaises(exc):
            resume(self.record, *self.args, **kwargs)
        self.assertFalse(self.actual.exists())
        self.assertEqual(self.requested.read_bytes(), b"keep me")

    def test_same_file(self):
        self.assertEqual(resume(self.record, *self.args), (BLOCK, len(self.data)-BLOCK))
        self.assertTrue(os.path.samefile(self.actual, self.part))
        self.assertEqual(self.actual.read_bytes(), self.data)
        self.assertEqual(self.requested.read_bytes(), b"keep me")

    def test_changed_prefix(self):
        self.part.write_bytes(b"x" * BLOCK)
        self.unavailable(ValueError)

    def test_source_changed_same_size_and_mtime(self):
        s = self.source.stat()
        self.source.write_bytes(b"x" * len(self.data))
        os.utime(self.source, ns=(s.st_atime_ns, s.st_mtime_ns))
        self.unavailable(ValueError)

    def test_source_replaced_same_bytes(self):
        replacement = self.source.with_name("replacement")
        replacement.write_bytes(self.data)
        os.replace(replacement, self.source)
        self.unavailable(ValueError)

    def test_alt_changed(self):
        with self.assertRaises(ValueError):
            resume(self.record, self.source, self.requested, self.actual.with_name("other"), self.part)
        self.assertFalse(self.actual.with_name("other").exists())

    def test_requested_changed(self):
        with self.assertRaises(ValueError):
            resume(self.record, self.source, self.requested.with_name("other"), self.actual, self.part)
        self.assertFalse(self.actual.exists())

    def test_colliding_final_unchanged(self):
        self.actual.write_bytes(b"winner")
        with self.assertRaises(FileExistsError):
            resume(self.record, *self.args)
        self.assertEqual(self.actual.read_bytes(), b"winner")

    def test_canceled_after_write(self):
        decisions = iter((False, True))
        self.unavailable(InterruptedError, cancel=lambda: next(decisions))
        self.unavailable(ValueError)  # Uncheckpointed tail must not be silently reused.

    def test_metadata_failure(self):
        def fail(*_):
            raise OSError("metadata unsupported")
        self.unavailable(OSError, apply_metadata=fail)

    def test_multiple_partial_links(self):
        os.link(self.part, self.part.with_name("other-link"))
        self.unavailable(ValueError)

    def test_missing_partial(self):
        self.part.rename(self.part.with_name("moved-away"))
        self.unavailable(FileNotFoundError)

if __name__ == "__main__":
    unittest.main(verbosity=2)

# Windows native staged copy proof

This test does not add a copy engine or a user command. Normal transfers still
use the Tokio stream. The Windows-only Rust tests generate files in a temporary
NTFS directory. No input path, user file, or pre-existing destination is used.

```powershell
rustup run stable cargo test --locked --release native_copy_proof
```

The probe uses buffered [CopyFileExW](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-copyfileexw)
with `COPY_FILE_FAIL_IF_EXISTS`. It creates the stage in a new directory beside
the final file. It measures no throughput and makes no zero-copy claim.
It uses the same verification and no-replace commit as the normal transfer:
BLAKE3 of the expected bytes, stage, and reread source must match. The shared
commit checks the NTFS last-write time and then installs the file without
replacing an existing entry. The native test uses a separate initial source read.

The tests check output bytes and exact last-write time, same-size data damage,
native-stage and final-name collisions, native callback cancellation, stage
cleanup, and a named stream. A separate raw native copy of the synthetic
source proves that Windows copies the named stream if we do not refuse it.
The raw experiment stays within the temporary directory and is not an example
for production transfers.

The API can also copy NTFS extended and security resource attributes. These
checks do not establish detection or preservation policy for those metadata.
They do not establish ACL/owner parity, native pause/resume, runtime cancel
latency, reparse paths under concurrent mutation, filesystem or storage
compatibility, or power-loss durability. A user-selectable backend stays off
until those applicable gates have evidence. Do not silently fall back after
native copy starts.

For timings and the reusable native cancellation API check, use the
[aitools Windows sequential copy pilot](https://github.com/SeanShaffer88/aitools/blob/main/docs/WINDOWS-SEQUENTIAL-COPY.md).
Compare paths only when both do the same checksum and flush work.


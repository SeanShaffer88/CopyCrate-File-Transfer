# CopyCrate File Transfer

CopyCrate is a free, open-source Rust file copier. This first source build is for testing ordinary files and directory trees on Windows 11 x64. It is not yet a full TeraCopy Pro replacement.

## Try it

Install a stable Rust toolchain and run `cargo build --release --locked`. Create the destination directories first, then save a UTF-8 JSON queue such as:

```json
{
  "files": ["C:/Sandbox/in/photo.png", "C:/Sandbox/in/notes.txt"],
  "destinations": ["C:/Sandbox/out-one", "D:/Backup/sandbox"]
}
```

```powershell
cargo run --release --locked -- queue.json --workers 4 --pause-file "$env:TEMP\copycrate-example.pause"
```

- Create the pause marker to pause between I/O chunks. Remove it to resume. This cannot interrupt an OS operation that is already in progress.
- Edit the JSON to add, remove or reorder entries before starting. Worker scheduling and completion order can differ. This version does not reload a running queue.
- If you stop the process, review any `.copycrate-*.part` files in the destination directories. A new run starts failed or interrupted transfers from the beginning. Use `--accept-verified-existing` to validate completed files without rewriting them. Keep the same queue and sources. The process-interruption test kills the copier after staging but before committing a file, then reruns the queue. CopyCrate does not read or resume an orphaned staging file. This does not test power loss.
- The final report goes to standard output. Choose JSON (default), CSV, or HTML with `--report`. Protect these reports because they contain local paths. For a separate stream that shows scan, copy, verify, and per-destination results as they happen, use [progress JSON Lines](docs/PROGRESS.md).
- Exit 0 means all transfers copied or already verified, 1 means some transfers failed, and 2 means queue, runtime, or report error. Retry transient sharing violations and some temporary errors with bounded backoff (`--retries`, default 2).

Optional: [Windows desktop pilot](docs/DESKTOP.md).

## Safety and limits

Each file is staged in its destination directory and flushed before BLAKE3 readback. The source is also reread before the result is committed. CopyCrate never overwrites an existing target or deletes a source. Multiple destinations are independent; one failure does not roll back other successful destinations. Windows device and UNC paths, reparse points, and named streams (including Zone.Identifier) are rejected. The CLI can read ordinary files and folders from a read-only CDFS volume when Windows confirms that the volume does not support named streams. Other unqualified volume types still fail closed on ambiguous stream errors. For a new regular file going to NTFS, CopyCrate checks and preserves its last-write time. It does not preserve creation/access times, directory timestamps, attributes, ACLs, layout or extended metadata. It refuses sparse, compressed, encrypted and offline files. See the [Windows fidelity matrix](docs/NTFS-FIDELITY.md). Do not use it for system backups.

Use trusted, stable directories and quiescent source files. Path-based checks do not defend against simultaneous hostile path replacement, and verification does not snapshot an actively edited file. An interrupted process may leave a staging file. Filesystem or sudden power-loss durability is not qualified. Entries in the JSON "files" list can be ordinary files or directories. Each directory is copied under its own name. CopyCrate preserves empty directories and refuses a destination inside its own source tree. The UTF-8 queue is limited to 8 MiB, 100,000 expanded entries, and 128 directory levels. No shell registration, admin access, network service, telemetry, or file signing is required.

## Development

Run `cargo test --locked`. CLI tests use synthetic files. See [roadmap](ROADMAP.md) for remaining work and the performance test plan.

## License

[MIT](LICENSE).

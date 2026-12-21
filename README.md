# Fluxit

Fluxit, formerly CopyCrate, copies files and folders without overwriting files at the destination. This copy-only beta is for Windows 11 x64. It is portable and works offline. Keep both EXEs together after extracting the ZIP.

## Copy with the desktop app

1. Open **copycrate-desktop.exe**. Add files or folders and at least one existing destination folder.
2. Select **Preview transfer**. Check planned copies, folders, and conflicts. Preview does not create transfer files or folders.
3. Select **Copy and verify**. Fluxit verifies staged file contents before it commits the copy. Existing files are not overwritten.
4. If anything fails or you stop the job, fix the cause and select **Retry unresolved**. Previously successful items are skipped and are not verified again. To continue after closing the app, open **Advanced → Recovery files** and save a new recovery session. Reopen the session for review, then choose **Retry unresolved**.


**Keep both** is optional. It copies a conflicting ordinary file to an unused sibling name without changing the existing file. **Queued jobs** runs saved or current queues one at a time and pauses the sequence when a job needs attention. An optional write limit is shared by workers in each job.

For optional Explorer handoff, open **Advanced → Explorer Send To shortcut**. Sending a selection to Fluxit fills the source list only. It does not choose a destination or start a transfer.

See the [desktop guide](docs/DESKTOP.md) for exact controls, limits, and build steps.

## Command line

The CLI retains its existing filename, **copycrate.exe**. Create the destination folder first. To preview a direct transfer:

    copycrate.exe --source "C:\Test\Input folder" --destination "D:\Test\Output" --preview

Remove **--preview** to copy. Repeat **--source** or **--destination** as needed. Each source goes to each destination. You can also pass a UTF-8 JSON file with **files** and **destinations** arrays. The following PowerShell 7.4+ example keeps retry reports outside the transfer folders:

    .\copycrate.exe queue.json --report retry-json > first.json
    .\copycrate.exe queue.json --retry-failed first.json --report retry-next-json > next.json

Keep the source list, destinations, exclusions, and their order unchanged for a retry. Use only your own trusted reports. A report can expose local paths and does not prove previously copied bytes still match. Exit 0 means the selected work succeeded, 1 means at least one row failed or stopped, and 2 means an input or setup error.

Use **--keep-both** to opt in for a new job, or **--limit-mib 8** to cap its combined destination writes to about 8 MiB/s. Verify-existing mode and Keep both are separate choices. On retry, Fluxit uses the alternate filenames from the report, not a newly numbered copy.

## Limits

- Copy only. No Move, delete-source, existing-file replacement, installer, default Explorer handlers, shell extension, or automatic copying from Explorer.
- Pause and Stop are cooperative. Retry starts an unfinished file from the beginning, not at its last byte.
- Preview is a snapshot. Paths, permissions, free space, and file contents may change before Copy.
- Not a backup tool. Broad ACL, alternate-stream, sparse-file, and system metadata fidelity are not promised. See [NTFS fidelity and the optional origin-marker setting](docs/NTFS-FIDELITY.md).
- This preview has no signing certificate. See the release notes for tested configurations and limits.

## Build and license

On Windows with Rust 1.100 or a compatible stable toolchain and the MSVC linker, run **cargo build --release --locked --features desktop --bins**. Use **cargo test --locked --features desktop --all-targets** for the source tests. The desktop uses native Windows dialogs. The runtime does not require a browser engine.

[MIT license](LICENSE).

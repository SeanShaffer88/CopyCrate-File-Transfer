# Fluxit Copier

Fluxit Copier is a free, open-source file copier for Windows 11 x64. It verifies each copy with BLAKE3 and leaves existing files alone by default. It runs offline and needs no installer.

**[Download Fluxit Beta 3](https://github.com/SeanShaffer88/Fluxit-File-Transfer/releases/tag/v0.1.0-beta.3)** · [Desktop guide](docs/DESKTOP.md) · [Roadmap](ROADMAP.md)

## Quick start

1. Extract the ZIP and keep both executables together. Open **`copycrate-desktop.exe`**. The current ZIP still uses the old executable names.
2. Add files or folders and choose an existing destination. Select **Preview transfer** to check the plan without writing transfer files.
3. Select **Copy and verify**. Fluxit verifies the staged file before it commits the copy.
4. If a row fails, fix the cause and select **Retry unresolved**. Earlier successes are not recopied or rechecked. In **Advanced → Recovery files**, save the queue and report together to reopen the job later.

The optional **Send To** shortcut opens the selected files for review. It does not start a copy or change Explorer’s default Copy or Move.

## Command line

```powershell
copycrate.exe --source "C:\Test\Input folder" --destination "D:\Test\Output" --preview
```

Remove `--preview` to copy. Repeat `--source` or `--destination` as needed. The CLI also accepts JSON queues, exports reports, and retries failed rows from a matching report.

## Beta limitations

Fluxit does not move files, replace existing files, or resume partway through an interrupted file after closing. Pause and Stop are cooperative. See [NTFS fidelity](docs/NTFS-FIDELITY.md) for metadata limits. The portable Windows build is unsigned and uses Direct3D 12.

## Build from source

Use Rust 1.100 and the MSVC linker to build the published renderer:

```powershell
cargo build --locked --release --features desktop-dx12-pilot --bins
```

[MIT license](LICENSE) · [Report an issue](https://github.com/SeanShaffer88/Fluxit-File-Transfer/issues)

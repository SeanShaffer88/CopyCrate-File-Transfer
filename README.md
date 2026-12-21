# Fluxit

Fluxit is a portable, offline file copier for Windows 11 x64. It verifies copied bytes and does not overwrite existing files. This beta uses Direct3D 12. Keep both executables together after you extract the ZIP.

[Download Fluxit Beta 3](https://github.com/SeanShaffer88/CopyCrate-File-Transfer/releases/tag/v0.1.0-beta.3)

1. Open **copycrate-desktop.exe**. Add sources and an existing destination folder.
2. Select **Preview transfer** to check the plan without creating transfer files.
3. Select **Copy and verify**. Fluxit verifies the staged file before it commits the copy.
4. If a row fails, resolve the cause and select **Retry unresolved**. Successful files are not recopied or rechecked. In **Advanced → Recovery files**, save the queue and validation report together to continue later.

The optional **Send To** shortcut opens a selection for review; it never starts a transfer or changes Explorer’s default Copy or Move. See the [desktop guide](docs/DESKTOP.md) for controls and limitations.

## Command line

    copycrate.exe --source "C:\Test\Input folder" --destination "D:\Test\Output" --preview

Remove **--preview** to copy. Repeat **--source** or **--destination** as needed. The CLI can also load a JSON queue, export reports and retry failed rows from a matching report.

No Move, existing-file replacement, or resume at a byte offset after closing. Pause and Stop are cooperative. See [NTFS fidelity](docs/NTFS-FIDELITY.md) for metadata limits.

Build the published renderer on Windows with Rust 1.100 and the MSVC linker:

    cargo build --locked --release --features desktop-dx12-pilot --bins

The beta binaries are unsigned. [MIT license](LICENSE).

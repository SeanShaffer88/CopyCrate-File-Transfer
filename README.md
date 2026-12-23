<div align="center">

# Fluxit Copier

**Copy files with verification. Keep the originals safe.**

A free, open-source file copier for Windows 11 x64 that verifies each copy with BLAKE3 and leaves existing files alone by default.

**Documentation:** **English** · [Español](docs/i18n/README.es.md) · [Français](docs/i18n/README.fr.md) · [Deutsch](docs/i18n/README.de.md) · [Italiano](docs/i18n/README.it.md) · [Português (Brasil)](docs/i18n/README.pt-BR.md) · [Polski](docs/i18n/README.pl.md) · [日本語](docs/i18n/README.ja.md) · [简体中文](docs/i18n/README.zh-Hans.md)

[Download](#start-here) · [Quick start](#quick-start) · [Desktop guide](docs/DESKTOP.md) · [NTFS fidelity](docs/NTFS-FIDELITY.md) · [Roadmap](ROADMAP.md)

[![Latest preview](https://img.shields.io/github/v/release/SeanShaffer88/Fluxit-Copier?include_prereleases&label=Preview)](https://github.com/SeanShaffer88/Fluxit-Copier/releases)
[![Windows 11 x64](https://img.shields.io/badge/Windows-11%20x64-0078d4)](#beta-limitations)
[![MIT license](https://img.shields.io/badge/license-MIT-green)](LICENSE)

</div>

Fluxit runs offline and needs no installer. It previews transfer plans, copies
without overwriting by default, and verifies staged file content before commit.
The released beta is a copy utility, not a replacement for Windows' default
Copy or Move.

## Start here

**Latest public preview: [Fluxit 0.1.0 Beta 3](https://github.com/SeanShaffer88/Fluxit-Copier/releases/tag/v0.1.0-beta.3).** There is no stable release yet.
Use this beta for testing on backed-up files rather than relying on it as your
only copy or recovery tool.

| Package | Download Beta 3 |
| --- | --- |
| Portable Windows 11 x64 ZIP | [Download ZIP](https://github.com/SeanShaffer88/Fluxit-Copier/releases/download/v0.1.0-beta.3/Fluxit-0.1.0-beta.3-Windows-x64.zip) |
| File integrity | [SHA256SUMS.txt](https://github.com/SeanShaffer88/Fluxit-Copier/releases/download/v0.1.0-beta.3/SHA256SUMS.txt) |

[All releases](https://github.com/SeanShaffer88/Fluxit-Copier/releases) · [Desktop guide](docs/DESKTOP.md) · [Release notes](https://github.com/SeanShaffer88/Fluxit-Copier/releases/tag/v0.1.0-beta.3)

**Download safely:** download from the official GitHub release and compare the
file's SHA-256 with the published checksum. The Windows beta is unsigned.
Do not bypass Windows warnings automatically; stop if the source or file
cannot be verified. A matching hash checks file integrity, not independent
publisher identity.

Beta 3 introduces a compact transfer screen, skipped-file recovery, saved queue
and report review, and an optional Explorer Send To review shortcut.
Release qualification included actual Explorer handoff, copy/conflict and
failed-only recovery, keyboard workflow at 100%, and non-writing Preview/focus
checks at 125%, 150% and 175%. At 200% the window and primary controls fitted in
the test guest; full keyboard operation at 200% and Narrator were not qualified.
See [the exact release notes](https://github.com/SeanShaffer88/Fluxit-Copier/releases/tag/v0.1.0-beta.3).

Localized documentation links are machine-translated quick guides awaiting
review; the detailed manual remains canonical English. Translations of the
documentation do not imply a localized application UI.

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

[MIT license](LICENSE) · [Report an issue](https://github.com/SeanShaffer88/Fluxit-Copier/issues)

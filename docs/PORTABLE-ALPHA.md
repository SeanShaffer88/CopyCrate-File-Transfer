# Windows 11 x64 portable alpha

This is CopyCrate 0.1.0-alpha.1. It is an early test build, not a backup tool.
Use ordinary files in trusted, stable directories. Keep a separate copy of
anything important before you test it.

1. Check the ZIP SHA-256 against the checksum posted with the download.
2. Extract the full ZIP into a new local folder. Keep both EXEs together.
3. Start `copycrate-desktop.exe`. Select files or a folder, add a destination
   folder, then start the copy. Use **Needs attention** to review failed rows.
   Change the conflicting file yourself before you retry. The retry covers only
   the selected failed item. CopyCrate does not overwrite existing data.
4. For a JSON queue and command-line options, run `copycrate.exe --help`.

No installer, Explorer integration, network account, or administrator access is
included. The files are unsigned. Windows can warn about an unsigned download;
do not turn off protection. If you cannot verify the checksums, do not run it.

CopyCrate reads back data before it installs a file at its final name. It never
deletes the source. It refuses named streams, which include the download mark
on some source files, and other unsupported Windows file types. It preserves
new regular-file last-write times on NTFS, but not all Windows metadata, access
rights, or link relationships. It cannot resume partway through a file or
guarantee recovery from power loss. Do not use it to copy a system or to make
the only backup of your files.

See `LICENSE.txt` for CopyCrate, `notices` for third-party notices,
`BUILD-MANIFEST.json` for the source revision and paired output hashes,
and `SHA256SUMS` for the packaged file checksums.

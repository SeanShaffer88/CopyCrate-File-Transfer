# Fluxit desktop

Extract the Windows x64 ZIP to a local folder. Keep copycrate.exe next to copycrate-desktop.exe. The desktop starts that exact adjacent CLI without a command shell. There is no installer, Explorer registration, or online service.

- **Preview transfer** reads the plan without creating transfer files or folders. Expand **Show conflicts and blocked items** for up to 50 examples. Save the CLI preview report for a full list. Changing queue fields clears an old preview.
- **Copy and verify** scans the current queue again. A destination name conflict is reported rather than overwritten.
- **Pause** takes effect between I/O chunks. **Stop** ends the queue cooperatively. An OS operation already underway can finish. Wait for the result before closing the app.
- **Retry this item** attempts only one file and destination. **Retry unresolved** attempts failed or stopped rows from the latest report without rewriting or rechecking earlier successes.
- **Save new queue** and **Save new retry report** write only to a new file. To continue after reopening, use **Open queue**, then **Retry from saved report**. Opening a queue never starts copying automatically. A queue with changed paths or traversal will not match an earlier report.
- The desktop retains up to 2,000 transfer rows and shows its display limit separately. Use the CLI for full reports. Keep queue and retry files private; they contain local paths.

Build both EXEs from the same source with cargo build --release --locked --features desktop --bins. Opening an existing queue from the command line for review uses copycrate-desktop.exe --open-queue followed by the queue path. Source-only and design notes outside this page may describe older pilots or future features, not this release.

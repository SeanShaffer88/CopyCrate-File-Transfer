# Fluxit desktop

Extract the Windows x64 ZIP to a local folder. Keep copycrate.exe next to copycrate-desktop.exe. The desktop starts that exact adjacent CLI without a command shell. There is no installer, Explorer registration, or online service.

- **Preview transfer** reads the plan without creating transfer files or folders. Expand **Show conflicts and blocked items** for up to 50 examples. Save the CLI preview report for a full list. Changing queue fields clears an old preview.
- **Copy and verify** scans the current queue again. A destination name conflict is reported rather than overwritten.
- **Pause** takes effect between I/O chunks. **Stop** ends the queue cooperatively. An OS operation already underway can finish. Wait for the result before closing the app.
- **Retry this item** attempts only one file and destination. **Retry unresolved** attempts failed or stopped rows from the latest report without rewriting or rechecking earlier successes.
- **Save new queue** and **Save new retry report** write only to a new file. To continue after reopening, use **Open queue**, then **Retry from saved report**. Opening a queue never starts copying automatically. A queue with changed paths or traversal will not match an earlier report.
- **Favorites and presets** saves the current destinations or current exclusions under a name. **Use destinations** or **Use exclusions** replaces just that part of the queue. It does not select sources or start a transfer. Preview the changed queue before copying.
- Each saved item is a new JSON file in **FluxitPresets** beside the two EXEs. Existing files are never replaced. There are no writes until you choose **Save**. Keep the folder with the portable app to take presets with you; favorites contain absolute local paths that might not exist on another PC. To remove a saved item, remove its file in Explorer and choose **Refresh saved items**. Extract the app to a writable local folder to use Save.

- **Keep both files on name conflicts** leaves the old file intact and plans a distinct sibling name for the new copy, without identifying duplicates by size. Preview lists the alternate names; Copy checks again. A collision that appears after Copy starts is reported, not overwritten. Retry unresolved uses the previously selected alternate name for that row.
- **Write limit** sets the aggregate write pace in MiB/s across workers in a job. Zero leaves it unlimited. Reading, verification, and device buffering are not capped.
- **Queued jobs** adds snapshots of the current or saved queues to a run list (up to 24 pending). Move or remove pending jobs without disturbing the active job. The sequence runs one job at a time and pauses if a job is stopped or has anything to review, retaining its retry report. Pending jobs are session-only. Save important queue files before closing.
- The desktop retains up to 2,000 transfer rows and shows its display limit separately. Use the CLI for full reports. Keep queue and retry files private; they contain local paths.

Build both EXEs from the same source with cargo build --release --locked --features desktop --bins. Opening an existing queue from the command line for review uses copycrate-desktop.exe --open-queue followed by the queue path. Source-only and design notes outside this page may describe older pilots or future features, not this release.

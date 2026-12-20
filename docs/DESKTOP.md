# Fluxit desktop

Extract the Windows x64 ZIP to a local folder. Keep copycrate.exe next to copycrate-desktop.exe. The desktop starts that exact adjacent CLI without a command shell. There is no installer, automatic Explorer registration, or online service.

Start in **From** and **To**. **Advanced** holds saved queues and jobs, presets, recovery files, exclusions, and the write limit. Active options and results stay visible when Advanced closes. Preview transfer, Copy and verify, Advanced, and Retry unresolved stay at the top while the queue, expanded conflicts, and results scroll below. Advanced has a fixed close button. The application fits a normal window inside the available Windows work area when the monitor or scaling changes.

- **Preview transfer** reads the plan without creating transfer files or folders. Expand **Show conflicts and blocked items** for up to 50 examples. Save the CLI preview report for a full list. Changing queue fields clears an old preview.
- **Copy and verify** scans the current queue again. A destination name conflict is reported rather than overwritten.
- **Skip this file** asks the active worker to stop that file without stopping the other files in the job. Fluxit discards uncommitted staged data; an operation that already committed is still reported as copied. Retry unresolved includes the skipped rows.
- **Pause** takes effect between I/O chunks. **Stop** ends the queue cooperatively. An OS operation already underway can finish. Wait for the result before closing the app.
- **Retry this item** attempts only one file and destination. **Retry unresolved** attempts failed or stopped rows from the latest report without rewriting or rechecking earlier successes.
- **Save new queue** and **Save new retry report** write only to a new file. To continue after reopening, use **Open queue**, then **Retry from saved report**. Opening a queue never starts copying automatically. A queue with changed paths or traversal will not match an earlier report.
- **Favorites and presets** saves the current destinations or current exclusions under a name. **Use destinations** or **Use exclusions** replaces just that part of the queue. It does not select sources or start a transfer. Preview the changed queue before copying.
- Each saved item is a new JSON file in **FluxitPresets** beside the two EXEs. Existing files are never replaced. There are no writes until you choose **Save**. Keep the folder with the portable app to take presets with you; favorites contain absolute local paths that might not exist on another PC. To remove a saved item, remove its file in Explorer and choose **Refresh saved items**. Extract the app to a writable local folder to use Save.

- **Keep both files on name conflicts** leaves the old file intact and plans a distinct sibling name for the new copy, without identifying duplicates by size. Preview lists the alternate names; Copy checks again. A collision that appears after Copy starts is reported, not overwritten. Retry unresolved uses the previously selected alternate name for that row.
- **Write limit** sets the aggregate write pace in MiB/s across workers in a job. Zero leaves it unlimited. Reading, verification, and device buffering are not capped.
- **Queued jobs** adds snapshots of the current or saved queues to a run list (up to 24 pending). Move or remove pending jobs without disturbing the active job. The sequence runs one job at a time and pauses if a job is stopped or has anything to review, retaining its retry report. **Save new job list** saves pending snapshots, including their conflict and write-limit choices, without replacing an existing file. **Replace pending from job list** validates the whole file first and does not start it. Running and completed jobs are not part of that file; keep the matching retry report separately.
- **Recovery files** can save a queue and its latest retry report as one recovery session. Open it for review, then choose **Retry unresolved** to attempt only unresolved rows. This does not resume at a byte offset or assert that prior successes still match. The 16 MiB session limit does not change the separate queue and retry-report limits.
- The desktop retains up to 2,000 transfer rows and shows its display limit separately. Use the CLI for full reports. Keep queue and retry files private; they contain local paths.

## Optional Explorer Send to

The source tree includes **tools/Set-FluxitSendTo.ps1**. It adds only a shortcut in the current user's **Send to** menu. It does not change Explorer defaults or register a shell extension. Use **-WhatIf** to preview either action.

    .\tools\Set-FluxitSendTo.ps1 -Action Install -DesktopExe 'E:\Apps\Fluxit\copycrate-desktop.exe' -WhatIf
    .\tools\Set-FluxitSendTo.ps1 -Action Install -DesktopExe 'E:\Apps\Fluxit\copycrate-desktop.exe'
    .\tools\Set-FluxitSendTo.ps1 -Action Remove -DesktopExe 'E:\Apps\Fluxit\copycrate-desktop.exe'

**Fluxit (review sources)** opens the selected paths in the editor without choosing a destination or starting a copy. Review the inputs, choose a destination, and then preview or copy. The helper refuses to replace an existing shortcut or remove a shortcut for another Fluxit path.

Build both EXEs from the same source with cargo build --release --locked --features desktop --bins. Opening an existing queue from the command line for review uses copycrate-desktop.exe --open-queue followed by the queue path. Source-only and design notes outside this page may describe older pilots or future features, not this release.

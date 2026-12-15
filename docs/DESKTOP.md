# Windows desktop pilot

On Windows 11 x64, build both programs from the same checkout:

```powershell
cargo build --release --locked --features desktop --bins
.\target\release\copycrate-desktop.exe
```

To open a queue file for review, pass --open-queue followed by its path. It does not start copying automatically. Keep the desktop EXE next to the CLI EXE. It starts that local CLI without a command shell and reads the same verified progress stream. There is no WebView, installer, Explorer registration, service, or network requirement.

1. Add files or source folders and one or more destination folders. Remove waiting entries before starting.
2. Select **Copy and verify**. **Pause** takes effect between I/O chunks. **Resume** removes the pause request. Wait for an active queue to finish before closing.
3. Review the phase of each transfer. **Copied and verified** appears only after the worker reports that it committed the destination. No speed or ETA is estimated.
4. Filter to items that need attention. Resolve the issue, then select **Retry this item** to attempt only that file and destination. It does not overwrite a conflicting file or recreate missing parent folders. Successful rows stay visible.

This pilot keeps the input list and displayed result history in memory. The pilot retains up to 2,000 transfer rows and displays the first 200 that match the filter. It labels omitted rows. To edit a persistent queue or keep a full report, use the CLI. UI controls and phase text are a starting point; physical mixed DPI, assistive technology, and real Explorer use are not qualified.

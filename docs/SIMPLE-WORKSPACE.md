# Fluxit desktop direction

The default workspace supports one everyday task: choose what to copy and where it goes, preview, then copy and verify. Keep recovery one click away instead of making the user learn the queue manager first.

```text
Fluxit                                         Ready
Verified local copies. Existing files are never overwritten.

From                          To
[Add files] [Add folder]      [Add destination]
Selected sources              Selected destinations

[Preview transfer] [Copy and verify] [Advanced]

Results   Attention needed: 0        Retry unresolved
```

**In this change:** larger text and targets, two distinct input groups, an Advanced dialog for job lists, saved recovery, presets, exclusions, and the write limit. Active options remain visible after Advanced closes. Results, transfer controls, and retry after errors stay in the main screen. The copy engine and default verification do not change.

**Qualify on Windows:** startup screen and disabled copy until both sides exist; add files/folders and destinations through native dialogs; keyboard focus and dismissal; close Advanced without resetting the queue; errors and retry still visible; check populated panels at the minimum viewport, 100%, 125% and 150% Windows scaling. Do not equate UI Automation with a spoken screen-reader test.

**Separate milestones:**
1. Add a compact progress view that does not take focus automatically. Time first paint before stating a latency target was met. Hide ETA until enough real transfer data exists.
2. Verify opt-in Explorer Send To from the real Windows context menu. Treat tray, autostart and deeper Explorer integration as separately tested features. Do not replace Windows copy/paste by default.
3. Keep collision preview and non-destructive choices. Do not treat equal size as file identity. Move, overwrite and byte-offset recovery require distinct, failure-first qualification.
4. Review job inspector, persisted layout, theme and keyboard shortcuts separately. Do not assign the same shortcut to verification and a file operation.

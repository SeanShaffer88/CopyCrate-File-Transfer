# Focused copy task and full workspace

Fluxit now separates a single Explorer copy from the general workspace. Opening Fluxit normally or opening a saved queue still shows the complete workspace. The existing opt-in **Send to → Fluxit (review sources)** entry opens only one copy task. The copy task does not register a default Windows copy handler, decide which shell operations to intercept, or silently copy files.

A future Explorer adapter can pass one task with an optional existing destination:

    copycrate-desktop.exe --copy-task --destination "D:\Incoming" -- "C:\Example\File.txt"

Omit the destination to pick one in the app. The final separator is mandatory. The app does not copy anything until **Copy and Verify**. Existing files are not overwritten and sources are not removed.

| Task | Pinned controls | Expandable panels |
| --- | --- | --- |
| Choosing a destination or ready | Choose/Change Destination, Copy and Verify, Cancel | Sources |
| Scanning or copying | Pause/Resume, Stop | Sources; Current Transfer when workers are active |
| Finished | Close | Sources, Results |
| Needs attention | Retry Unresolved when a recovery report exists, Close | Sources; Results opens automatically after the run |

Transfer-engine behavior is shared with the workspace. The compact surface has no Advanced menu, project queues, preset editor, multi-destination controls, or Explorer configuration. The current file progress describes the current pass, not end-to-end percentage or estimated time remaining. If the worker exits without returning a fresh transfer report, the focused window shows **Transfer Needs Attention**, even on a zero exit code. It does not offer an earlier retry report as though it described the last attempt.

References: Code Sector [Main Screen](https://support.codesector.com/en/articles/8789947-main-screen), [Progress Panel](https://support.codesector.com/en/articles/9902730-progress-panel), [TeraCopy command line and SendTo](https://support.codesector.com/en/articles/8789945-teracopy-command-line). The controls are a deliberate first slice, not a claim of TeraCopy Pro parity. Move, replace, history, resume within an interrupted file, and default Windows shell takeover remain separate work.

The rounded progress fill uses the Windows account accent through UISettings. Diagonal stripes move only during an active transfer and honor the Windows animation setting. The percentage stays visible as text, and Windows High Contrast removes the gradient and stripes.

## Requirements before calling Fluxit a default copier

TeraCopy documents taking over both Explorer paste and drag/drop. The currently verified Fluxit entry is a deliberate Send To action. Microsoft's documented [ICopyHookW](https://learn.microsoft.com/en-us/windows/win32/api/shlobj/nn-shlobj-icopyhookw) approves or vetoes folder and printer operations; it is not a general file-transfer replacement. [IFileOperation](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nn-shobjidl_core-ifileoperation) is an API for the application initiating an operation, not evidence of a system-wide default selector.

Do not label the Send To action a default takeover. Preserve ordinary Windows paste and drag/drop. Before shipping any opt-in native adapter, verify:
- Copy and cut are distinguishable. Unsupported actions stay with Explorer; a Cut must not silently become a copy or delete a source.
- Source items and destination are bound to a single request. An unavailable or non-file-system destination must not trigger a write.
- No duplicate transfers if Explorer retries the handoff. Cancel or closing before Copy leaves both source and destination unchanged.
- Standard-user opt-in and removal work in a clean VM. Decline, crash, upgrade, removal, and reboot must not break ordinary Explorer copying.
- Headless replays remain synthetic. They do not establish real Explorer integration, mid-file crash recovery, or TeraCopy Pro parity.

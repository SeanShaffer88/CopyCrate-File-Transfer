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

Transfer-engine behavior is shared with the workspace. The compact surface has no Advanced menu, project queues, preset editor, multi-destination controls, or Explorer configuration. The current file progress describes the current pass, not end-to-end percentage or estimated time remaining.

References: Code Sector [Main Screen](https://support.codesector.com/en/articles/8789947-main-screen), [Progress Panel](https://support.codesector.com/en/articles/9902730-progress-panel), [TeraCopy command line and SendTo](https://support.codesector.com/en/articles/8789945-teracopy-command-line). The controls are a deliberate first slice, not a claim of TeraCopy Pro parity. Move, replace, history, resume within an interrupted file, and default Windows shell takeover remain separate work.

The rounded progress fill uses the Windows account accent through UISettings. Diagonal stripes move only during an active transfer and honor the Windows animation setting. The percentage stays visible as text, and Windows High Contrast removes the gradient and stripes.

# Fluxit qualification helpers

These tools are for development, not part of normal copying. Use only new, synthetic files and trusted candidates.

## Native job-list and Explorer shortcut proof

Place the two EXEs, pins.json (an object with one SHA-256 property per EXE filename), Set-FluxitSendTo.ps1 and Invoke-FluxitNextUiProof.ps1 together. On an offline interactive Windows 11 VirtualBox guest with COM1 logging, run:

    .\Invoke-FluxitNextUiProof.ps1 -DisposableInteractiveGuest

This checks native Save/Open across restart, no automatic copy, current-user shortcut installation/removal, and review-only command-line handoff. It does not click the actual Explorer menu or test OS sign-in.

## Verified copy comparison

    python .\tools\compare-fluxit-verified-copy.py --zip .\Fluxit-Windows-x64.zip --sha256 YOUR_VERIFIED_SHA256 --scratch E:\DevWork\FluxitBench --runs 2

Use an existing scratch directory. The helper compares the verified local copy workflow with Robocopy, then checks independent SHA-256 snapshots of both destinations. It uses 256 small files and one 32 MiB file. It does not reset caches or establish speed rankings, CPU, SMB, ReFS, or power-loss behavior.

## Resume model

    python .\tools\resume-proof\proof.py

This is a synthetic model of checkpoint binding, verified same-file continuation, and no-clobber publication. See its [limits](resume-proof/README.md). It is not part of the product or proof of native crash durability.

Set-FluxitSendTo.ps1 is an optional user tool. See the [desktop guide](../docs/DESKTOP.md). It never runs automatically.

## Windows recovery-session dialogs

On a disposable, disconnected Windows 11 VirtualBox desktop with clipboard sharing disabled, put the reviewed candidate executables and pins JSON beside the script. Run with Windows PowerShell in STA mode:

    powershell -NoProfile -STA -File .\Invoke-FluxitRecoveryUiProof.ps1 -DisposableInteractiveGuest

The harness opens a real exclusive source lock, copies through the desktop GUI, saves a new recovery session in the native file dialog, closes Fluxit, relaunches it, opens the session without copying, releases the lock, then invokes Retry unresolved. It asserts that the earlier successful destination retains both its contents and sentinel modification time. The clipboard contains a synthetic path and is used only inside the disposable guest. Read the result through COM1; do not run this harness on the host. Verify exact executable hashes on both sides.

Verified Windows 11 build 26200 against f8c5f699371c0cf43e8830ab728bd4f4b405699c (desktop SHA-256 fada09995d26cb7a27671b6e13f5b6c98d278530784867962becc06364fa6588). This is file-level retry after a clean close, not mid-file resume, abrupt termination recovery, or a general platform qualification.

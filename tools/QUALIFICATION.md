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

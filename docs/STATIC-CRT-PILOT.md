# Static-CRT desktop pilot build

Use Windows 11 x64 with Rust's x86-64 MSVC host. This is a packaging test for the private desktop branch, not the default build and not a release.

From a clean checkout, run in PowerShell 7:

```powershell
.\tools\Build-CopyCrateStaticPilot.ps1 -NewTargetDirectory 'E:\Scratch\CopyCrate-CrtPilot' -PeInspector 'E:\Scratch\DevTools\Get-DllInfo.ps1'
```

Supply a reviewed checkout of [DevTools Get-DllInfo.ps1](https://github.com/SeanShaffer88/DevTools/blob/main/Get-DllInfo.ps1). The command builds both EXEs in a new directory and writes a source-bound JSON manifest with SHA-256 and direct PE imports. It sets a process-scoped Rust flag and restores the original value on exit. No PATH changes, deployment, installation, runtime download or signing.

The manifest does not prove startup, delay-loaded or transitive dependencies, or runtime integrity. Test the exact read-back pair on a clean, supported Windows guest without app-local CRT DLLs. Start the desktop and the CLI, then run an end-to-end verified operation with independently hashed fixtures. Store those results outside this build manifest.

Static CRT links runtime code into each binary. It can remove a separately installed prerequisite, but a runtime security fix requires another app build and release. A supported system redistributable is Microsoft-serviced and can serve multiple apps, but it adds an installation dependency. App-local signed DLLs require keeping those specific files current as part of an app update. Use only approved redistributable material, and do not substitute the private diagnostic media for a production package.

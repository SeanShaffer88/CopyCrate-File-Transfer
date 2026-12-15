#requires -Version 7.0
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string] $NewTargetDirectory,
    [Parameter(Mandatory)] [string] $PeInspector
)
$ErrorActionPreference = 'Stop'
if (-not $IsWindows) { throw 'This pilot is for Windows 11 x64.' }
$target = [System.IO.Path]::GetFullPath($NewTargetDirectory)
$inspector = (Resolve-Path -LiteralPath $PeInspector).ProviderPath
if ([System.IO.Path]::GetFileName($inspector) -cne 'Get-DllInfo.ps1') {
    throw 'Supply the reviewed DevTools Get-DllInfo.ps1 file.'
}
if (Test-Path -LiteralPath $target) { throw 'Choose a new target directory to avoid stale output.' }
$root = Split-Path -Parent $PSScriptRoot
$old = Get-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
if (Test-Path Env:CARGO_ENCODED_RUSTFLAGS) { throw 'Run without CARGO_ENCODED_RUSTFLAGS so the intended flags are unambiguous.' }
Push-Location -LiteralPath $root
try {
    $version = @(rustc -vV)
    if ($LASTEXITCODE -ne 0 -or 'host: x86_64-pc-windows-msvc' -notin $version) {
        throw 'Use the Windows x64 MSVC Rust toolchain.'
    }
    $source = git rev-parse HEAD
    if ($LASTEXITCODE -ne 0 -or $source -notmatch '^[0-9a-f]{40}$') { throw 'Cannot identify source revision.' }
    $dirty = git status --porcelain
    if ($LASTEXITCODE -ne 0 -or $dirty) { throw 'Build from a clean source checkout.' }
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
    $sysroot = rustc --print sysroot
    if ($LASTEXITCODE -ne 0 -or -not $sysroot) { throw 'Cannot identify Rust sysroot.' }
    # Cargo's encoded form preserves remapping prefixes with spaces.
    $map = [ordered]@{
        $HOME = '/build-home'
        $cargoHome = '/cargo'
        $sysroot = '/rust-toolchain'
        $root = '/copycrate'
        $target = '/copycrate-build'
    }
    $flags = @('-C', 'target-feature=+crt-static', '-C', 'link-arg=/PDBALTPATH:%_PDB%')
    foreach ($prefix in $map.Keys) {
        $replacement = $map[$prefix]
        $flags += "--remap-path-prefix=$prefix=$replacement"
        $other = $prefix.Replace('\','/')
        if ($other -cne $prefix) { $flags += "--remap-path-prefix=$other=$replacement" }
    }
    Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    & cargo build --release --locked --features desktop --bins --target-dir $target
    if ($LASTEXITCODE -ne 0) { throw 'Static CRT candidate build failed.' }

    $files=foreach ($name in 'copycrate.exe','copycrate-desktop.exe') {
        $path = Join-Path (Join-Path $target 'release') $name
        $report = (& $inspector -Path $path -Json) | ConvertFrom-Json
        if ($LASTEXITCODE -ne 0 -or -not $report.valid -or $report.image.Architecture -ne 'x64') {
            throw "Could not establish native x64 import evidence for $name."
        }
        $imports = @($report.image.Imports.Library)
        $crt = @($imports -match '^(?:VCRUNTIME|MSVCP|UCRTBASE|API-MS-WIN-CRT)')
        if ($imports.Count -eq 0 -or $crt.Count -ne 0) { throw "Unexpected direct import result for $name." }
        [ordered]@{file=$name; bytes=(Get-Item -LiteralPath $path).Length; sha256=(Get-FileHash -LiteralPath $path).Hash.ToLowerInvariant(); machine=$report.image.Architecture; directImports=$imports}
    }
    $manifest = [ordered]@{
        schema=1; product='CopyCrate File Transfer'; source=$source
        build='cargo build --release --locked --features desktop --bins'
        rustFlags=@('target-feature=+crt-static','link-arg=/PDBALTPATH:%_PDB%','local build paths remapped')
        toolchain=($version -join "\n")
        lockSha256=(Get-FileHash -LiteralPath (Join-Path $root 'Cargo.lock')).Hash.ToLowerInvariant()
        peInspectorSha256=(Get-FileHash -LiteralPath $inspector).Hash.ToLowerInvariant()
        files=@($files)
        limitations=@('Direct imports only; no startup, delayed/transitive loading, or signature proof.','Clean guest validation is separate.','Not a release artifact.')
    }
    $manifestPath=Join-Path $target 'static-crt-proof.json'
    $manifest | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $manifestPath -Encoding utf8NoBOM
    Write-Output $manifestPath
} finally {
    Remove-Item Env:CARGO_ENCODED_RUSTFLAGS -ErrorAction SilentlyContinue
    if ($null -eq $old) { Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue }
    else { $env:RUSTFLAGS = $old.Value }
    Pop-Location
}

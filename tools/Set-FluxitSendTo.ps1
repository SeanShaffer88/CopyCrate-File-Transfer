[CmdletBinding(SupportsShouldProcess=$true, ConfirmImpact='Low')]
param(
    [Parameter(Mandatory)][ValidateSet('Install','Remove')][string]$Action,
    [Parameter(Mandatory)][string]$DesktopExe
)
$ErrorActionPreference = 'Stop'
function OrdinaryPath([string]$Path) {
    $full = [IO.Path]::GetFullPath($Path)
    if ($full -notmatch '^[A-Za-z]:\\') { throw 'Choose an absolute local Windows path.' }
    $folder = [IO.Path]::GetDirectoryName($full)
    while ($folder) {
        $item = Get-Item -LiteralPath $folder -Force
        if (!$item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'This operation requires ordinary folders, not junctions or links.'
        }
        $folder = [IO.Path]::GetDirectoryName($folder)
    }
    return $full
}
if ($DesktopExe -notmatch '^[A-Za-z]:\\') { throw 'Provide the full path to copycrate-desktop.exe.' }
$desktop = [IO.Path]::GetFullPath($DesktopExe)
if ([IO.Path]::GetFileName($desktop) -ine 'copycrate-desktop.exe') { throw 'Choose copycrate-desktop.exe.' }

$sendTo = [Environment]::GetFolderPath([Environment+SpecialFolder]::SendTo)
if (!$sendTo -or !(Test-Path -LiteralPath $sendTo -PathType Container)) { throw 'Cannot find the current-user Windows Send To folder.' }
$link = OrdinaryPath (Join-Path $sendTo 'Fluxit (review sources).lnk')
$description = 'Review selected sources in Fluxit. Does not copy until confirmed.'
$argument = '--review-sources'

if ($Action -eq 'Install') {
    $desktop = OrdinaryPath $desktop
    $cli = Join-Path ([IO.Path]::GetDirectoryName($desktop)) 'copycrate.exe'
    foreach ($exe in $desktop,$cli) {
        $item = Get-Item -LiteralPath $exe -Force
        if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'Keep the two ordinary Fluxit executable files together.'
        }
    }
    if (Test-Path -LiteralPath $link) { throw 'A shortcut already exists. This tool will not replace it.' }
    if (!$PSCmdlet.ShouldProcess($link,'Add the current-user Fluxit shortcut')) { return }
    $temporary = Join-Path $sendTo ('.fluxit-' + [guid]::NewGuid().ToString('N') + '.lnk')
    $shell = New-Object -ComObject WScript.Shell
    try {
        $shortcut = $shell.CreateShortcut($temporary)
        $shortcut.TargetPath = $desktop
        $shortcut.Arguments = $argument
        $shortcut.Description = $description
        $shortcut.WorkingDirectory = [IO.Path]::GetDirectoryName($desktop)
        $shortcut.IconLocation = "$desktop,0"
        $shortcut.Save()
        [IO.File]::Move($temporary, $link)
    } finally {
        if (Test-Path -LiteralPath $temporary) { Remove-Item -LiteralPath $temporary }
    }
    return
}

if (!(Test-Path -LiteralPath $link)) { return }
$item = Get-Item -LiteralPath $link -Force
if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Refusing to remove an unexpected shortcut type.' }
$shell = New-Object -ComObject WScript.Shell
$shortcut = $shell.CreateShortcut($link)
if ($shortcut.TargetPath -ine $desktop -or $shortcut.Arguments -cne $argument -or $shortcut.Description -cne $description) {
    throw 'This shortcut does not match the supplied Fluxit copy. No files were removed.'
}
if ($PSCmdlet.ShouldProcess($link,'Remove the current-user Fluxit shortcut')) {
    Remove-Item -LiteralPath $link
}

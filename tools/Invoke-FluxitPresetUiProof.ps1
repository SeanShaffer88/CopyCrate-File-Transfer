param(
    [Parameter(Mandatory)][string]$Candidate,
    [Parameter(Mandatory)][string]$Pins,
    [Parameter(Mandatory)][string]$Scratch,
    [Parameter(Mandatory)][switch]$DisposableInteractiveGuest
)
$ErrorActionPreference = 'Stop'
function Need($Condition, $Message) { if (!$Condition) { throw $Message } }
function Hash($Path) { (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash }
$port = [IO.Ports.SerialPort]::new('COM1', 115200)
$bios = Get-ItemProperty 'HKLM:\HARDWARE\DESCRIPTION\System\BIOS'
$os = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
Need ($DisposableInteractiveGuest -and [Environment]::UserInteractive -and $bios.SystemProductName -eq 'VirtualBox' -and [int]$os.CurrentBuildNumber -ge 22000) 'Use an interactive disposable Windows 11 VirtualBox guest.'
Need (-not ([Net.NetworkInformation.NetworkInterface]::GetAllNetworkInterfaces() | Where-Object { $_.NetworkInterfaceType -ne 'Loopback' -and $_.OperationalStatus -eq 'Up' })) 'Disconnect guest networking.'
$port.Open()
function Report($Result) { $port.WriteLine('PRESET '+($Result | ConvertTo-Json -Compress -Depth 5)) }
$app = $null
$window = $null
try {
    Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,System.Windows.Forms
    $pinsObject = Get-Content -LiteralPath $Pins -Raw | ConvertFrom-Json
    $parent = Get-Item -LiteralPath $Scratch
    Need ($parent.PSIsContainer -and !($parent.Attributes -band [IO.FileAttributes]::ReparsePoint)) 'Scratch must be an ordinary directory.'
    $trial = Join-Path $parent.FullName ('fluxit-presets-'+[guid]::NewGuid().ToString('N'))
    $bin = Join-Path $trial 'bin'
    $source = Join-Path $trial 'source'
    $left = Join-Path $trial 'left'
    $right = Join-Path $trial 'right'
    [void](New-Item -ItemType Directory -Path $bin,$source,$left,$right)
    foreach ($name in 'copycrate.exe','copycrate-desktop.exe') {
        $from = Join-Path $Candidate $name
        Need ((Hash $from) -eq $pinsObject.$name) "Candidate pin mismatch: $name"
        Copy-Item -LiteralPath $from -Destination $bin
        Need ((Hash (Join-Path $bin $name)) -eq $pinsObject.$name) "Copied pin mismatch: $name"
    }
    $keep = Join-Path $source 'keep.txt'
    $skip = Join-Path $source 'skip.tmp'
    [IO.File]::WriteAllText($keep, 'Synthetic included file')
    [IO.File]::WriteAllText($skip, 'Synthetic excluded file')
    $keepHash = Hash $keep
    $skipHash = Hash $skip
    $queueA = Join-Path $trial 'queue-a.json'
    $queueB = Join-Path $trial 'queue-b.json'
    $utf8 = [Text.UTF8Encoding]::new($false)
    [IO.File]::WriteAllText($queueA, (@{ files=@($source); destinations=@($left); exclude_names=@('*.tmp') } | ConvertTo-Json), $utf8)
    [IO.File]::WriteAllText($queueB, (@{ files=@($source); destinations=@($right); exclude_names=@('*.log') } | ConvertTo-Json), $utf8)
    function Await([scriptblock]$Probe, $Failure) {
        $timer = [Diagnostics.Stopwatch]::StartNew()
        do { $value = & $Probe; if ($value) { return $value }; Start-Sleep -Milliseconds 125 } while ($timer.Elapsed.TotalSeconds -lt 20)
        if ($script:window -and $script:app -and !$script:app.HasExited) {
            $dump = $script:window.FindAll([Windows.Automation.TreeScope]::Descendants, [Windows.Automation.Condition]::TrueCondition)
            Report @{ phase='controls'; names=@($dump | ForEach-Object { $_.Current.Name } | Where-Object { $_ } | Select-Object -First 45) }
        }
        throw $Failure
    }
    function StartOwned($queue) {
        $info = [Diagnostics.ProcessStartInfo]::new((Join-Path $bin 'copycrate-desktop.exe'), ('--open-queue "'+$queue+'"'))
        $info.UseShellExecute = $false
        $info.WorkingDirectory = $trial
        $script:app = [Diagnostics.Process]::Start($info)
        $handle = Await {
            $script:app.Refresh()
            if ($script:app.HasExited) { throw "Fluxit exited ($($script:app.ExitCode))." }
            if ($script:app.MainWindowHandle -ne 0 -and $script:app.MainWindowTitle -eq 'Fluxit') { $script:app.MainWindowHandle }
        } 'No Fluxit window.'
        $script:window = [Windows.Automation.AutomationElement]::FromHandle($handle)
        Need ($script:window.Current.ProcessId -eq $script:app.Id) 'Unexpected window owner.'
    }
    function EndOwned {
        Need ($script:app.CloseMainWindow() -and $script:app.WaitForExit(10000) -and $script:app.ExitCode -eq 0) 'Fluxit did not close cleanly.'
    }
    function FindOwned($Label, $Type, [switch]$Enabled) {
        $entries = $script:window.FindAll([Windows.Automation.TreeScope]::Descendants,
            [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty, $Label))
        foreach ($element in $entries) {
            $a = $element.Current
            if ($a.ProcessId -eq $script:app.Id -and (!$Type -or $a.ControlType -eq $Type) -and (!$Enabled -or $a.IsEnabled)) { return $element }
        }
    }
    function ClickOwned($Label) {
        $control = Await { FindOwned $Label ([Windows.Automation.ControlType]::Button) -Enabled } "Missing Fluxit button: $Label"
        $invoke = $null
        Need ($control.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern, [ref]$invoke)) "No InvokePattern: $Label"
        $invoke.Invoke()
    }
    function ExpectLabel($Label) {
        $null = Await { FindOwned $Label $null } "Missing Fluxit status: $Label"
    }
    function SetPresetName {
        $editor = Await { FindOwned 'Preset name' ([Windows.Automation.ControlType]::Edit) -Enabled } 'Missing named preset editor.'
        $editor.SetFocus()
        $null = Await {
            $focused = [Windows.Automation.AutomationElement]::FocusedElement
            $focused.Current.ProcessId -eq $script:app.Id -and $focused.Current.Name -eq 'Preset name'
        } 'Preset editor did not take focus.'
        # Use real typing for the eframe editor, not the UIA Value setter.
        [Windows.Forms.SendKeys]::SendWait('Daily')
    }
    StartOwned $queueA
    $catalog = Join-Path $bin 'FluxitPresets'
    ClickOwned 'Favorites and presets'
    Need (!(Test-Path -LiteralPath $catalog)) 'Opening the dialog wrote a catalog.'
    SetPresetName
    ClickOwned 'Save destination favorite'
    ExpectLabel 'Saved in FluxitPresets beside the app.'
    SetPresetName
    ClickOwned 'Save exclusion preset'
    ExpectLabel 'Saved in FluxitPresets beside the app.'
    $favoritePath = Join-Path $catalog 'Daily.favorite.json'
    $exclusionsPath = Join-Path $catalog 'Daily.exclusions.json'
    [void](Await { Test-Path -LiteralPath $exclusionsPath } 'No saved exclusions file.')
    $favoriteHash = Hash $favoritePath
    $exclusionsHash = Hash $exclusionsPath
    $favorite = Get-Content -LiteralPath $favoritePath -Raw | ConvertFrom-Json
    $exclusions = Get-Content -LiteralPath $exclusionsPath -Raw | ConvertFrom-Json
    Need ($favorite.schema -eq 1 -and $favorite.preset.kind -eq 'destinations' -and $favorite.preset.values.Count -eq 1 -and $favorite.preset.values[0] -eq $left) 'Wrong destination favorite.'
    Need ($exclusions.schema -eq 1 -and $exclusions.preset.kind -eq 'exclusions' -and $exclusions.preset.values.Count -eq 1 -and $exclusions.preset.values[0] -eq '*.tmp') 'Wrong exclusions preset.'
    Need ((Get-ChildItem -LiteralPath $left,$right -Force | Measure-Object).Count -eq 0) 'Saving presets started a transfer.'
    EndOwned
    Report @{ phase='saved'; explicitOnly=$true; files=2 }

    StartOwned $queueB
    ClickOwned 'Preview transfer'
    ExpectLabel 'Preview ready'
    ClickOwned 'Favorites and presets'
    SetPresetName
    ClickOwned 'Save destination favorite'
    [void](Await { $script:window.FindAll([Windows.Automation.TreeScope]::Descendants, [Windows.Automation.Condition]::TrueCondition) | Where-Object { $_.Current.Name -match '^Cannot save preset: A file already exists' } } 'An existing favorite was not refused.')
    Need ((Hash $favoritePath) -eq $favoriteHash) 'A duplicate save changed the existing favorite.'
    ClickOwned 'Use destinations: Daily'
    ExpectLabel 'Replaced the queue destinations. Preview before copying.'
    ClickOwned 'Use exclusions: Daily'
    ExpectLabel 'Replaced the queue exclusions. Preview before copying.'
    ClickOwned 'Close favorites and presets'
    Need (!(FindOwned 'Preview ready' $null)) 'Old preview remained eligible after applying presets.'
    Need ((Get-ChildItem -LiteralPath $left,$right -Force | Measure-Object).Count -eq 0) 'Applying presets started a transfer.'
    ClickOwned 'Preview transfer'
    ExpectLabel 'Preview ready'
    ClickOwned 'Copy and verify'
    ExpectLabel 'Finished'
    $targets = @(Get-ChildItem -LiteralPath $left -File -Recurse)
    Need ($targets.Count -eq 1 -and $targets[0].Name -eq 'keep.txt' -and (Hash $targets[0].FullName) -eq $keepHash) 'Copy did not use the saved destination and exclusion.'
    Need ((Get-ChildItem -LiteralPath $right -Force | Measure-Object).Count -eq 0 -and (Hash $keep) -eq $keepHash -and (Hash $skip) -eq $skipHash -and (Hash $favoritePath) -eq $favoriteHash -and (Hash $exclusionsPath) -eq $exclusionsHash) 'Source, alternate destination, or preset changed.'
    EndOwned
    StartOwned $queueA
    $check = Await { FindOwned 'Keep both files on name conflicts' ([Windows.Automation.ControlType]::CheckBox) -Enabled } 'Missing Keep both toggle.'
    $toggle = $null
    Need ($check.TryGetCurrentPattern([Windows.Automation.TogglePattern]::Pattern, [ref]$toggle)) 'No Keep both TogglePattern.'
    $toggle.Toggle()
    ClickOwned 'Preview transfer'
    ExpectLabel 'Preview ready'
    ExpectLabel 'Keep both: 1 alternate names selected in this preview.'
    Need (@(Get-ChildItem -LiteralPath $left -File -Recurse).Count -eq 1) 'Preview wrote the alternate.'
    ClickOwned 'Copy and verify'
    ExpectLabel 'Finished'
    $alternate = @(Get-ChildItem -LiteralPath $left -File -Recurse | Where-Object Name -eq 'keep (Fluxit 1).txt')
    Need ($alternate.Count -eq 1 -and (Hash $alternate[0].FullName) -eq $keepHash -and (Hash $targets[0].FullName) -eq $keepHash) 'Keep both did not preserve the original destination.'
    EndOwned
    Report @{ phase='keep-both'; previewNonwriting=$true; originalPreserved=$true }

    StartOwned $queueB
    ClickOwned 'Queued jobs (0)'
    for($i=1;$i -le 3;$i++) {
        ClickOwned 'Add current queue to jobs'
        ExpectLabel ("Queued jobs ($i)")
    }
    Need ((Get-ChildItem -LiteralPath $right -Force | Measure-Object).Count -eq 0) 'Queued job started without a request.'
    ClickOwned 'Run queued jobs'
    ClickOwned 'Close queued jobs'
    ExpectLabel 'Finished with items to review'
    ExpectLabel 'Queued jobs (1)'
    $rightFiles = @(Get-ChildItem -LiteralPath $right -File -Recurse)
    Need ($rightFiles.Count -eq 2) 'The first sequenced job did not finish before the second conflicted.'
    Need ((Hash ($rightFiles | Where-Object Name -eq 'keep.txt').FullName) -eq $keepHash -and (Hash ($rightFiles | Where-Object Name -eq 'skip.tmp').FullName) -eq $skipHash) 'Sequenced copy data differed.'
    EndOwned
    Report @{ phase='PASS'; build=$os.CurrentBuildNumber; desktop=$pinsObject.'copycrate-desktop.exe'; cli=$pinsObject.'copycrate.exe'; restart=$true; duplicateRefused=$true; invalidatedPreview=$true; verifiedCopy=$true; keepBoth=$true; sequenceStopsOnConflict=$true }
} catch {
    Report @{ phase='ERROR'; message=$_.Exception.Message; line=$_.InvocationInfo.ScriptLineNumber }
    throw
} finally {
    if ($app -and !$app.HasExited) {
        try { $null=$app.CloseMainWindow(); if (!$app.WaitForExit(5000)) { $app.Kill() } } catch {}
    }
    $port.Dispose()
}

param([Parameter(Mandatory)][switch]$DisposableInteractiveGuest)
$ErrorActionPreference='Stop'
function Need($ok,$message){if(!$ok){throw $message}}
$bios=Get-ItemProperty 'HKLM:\HARDWARE\DESCRIPTION\System\BIOS'
$os=Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
Need ($DisposableInteractiveGuest -and [Environment]::UserInteractive -and $bios.SystemProductName -eq 'VirtualBox' -and [int]$os.CurrentBuildNumber -ge 22000) 'Owned interactive Windows 11 VirtualBox guest required.'
Need (!( [Net.NetworkInformation.NetworkInterface]::GetAllNetworkInterfaces() | Where-Object {$_.NetworkInterfaceType -ne 'Loopback' -and $_.OperationalStatus -eq 'Up'})) 'Disconnect guest networking.'
$port=[IO.Ports.SerialPort]::new('COM1',115200);$port.Open()
function Emit($report){$port.WriteLine('NEXT '+($report|ConvertTo-Json -Compress -Depth 5))}
function Hash($path){(Get-FileHash -LiteralPath $path).Hash}
$app=$null
$added=$false
try{
 Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,System.Windows.Forms
 $pins=Get-Content "$PSScriptRoot\pins.json" -Raw|ConvertFrom-Json
 $trial=Join-Path $env:TEMP ('fluxit-next-'+[guid]::NewGuid().ToString('N'))
 $bin=Join-Path $trial 'bin'
 $dest=Join-Path $trial 'destination'
 [void](New-Item -ItemType Directory -Path $bin,$dest)
 foreach($name in 'copycrate.exe','copycrate-desktop.exe'){
  Need ((Hash "$PSScriptRoot\$name") -eq $pins.$name) "Candidate mismatch: $name"
  Copy-Item -LiteralPath "$PSScriptRoot\$name" -Destination $bin
  Need ((Hash "$bin\$name") -eq $pins.$name) "Copied candidate mismatch: $name"
 }
 $a=Join-Path $trial 'one with spaces.txt';$b=Join-Path $trial 'two.txt'
 [IO.File]::WriteAllText($a,'first synthetic')
 [IO.File]::WriteAllText($b,'second synthetic')
 $aHash=Hash $a;$bHash=Hash $b
 $queue=Join-Path $trial 'queue.json';$saved=Join-Path $trial 'saved jobs.json'
 [IO.File]::WriteAllText($queue,(@{files=@($a,$b);destinations=@($dest)}|ConvertTo-Json),[Text.UTF8Encoding]::new($false))
 function Await([scriptblock]$test,$reason){
  $sw=[Diagnostics.Stopwatch]::StartNew()
  do {$value=& $test;if($value){return $value};Start-Sleep -Milliseconds 140}while($sw.Elapsed.TotalSeconds -lt 20)
  throw $reason
 }
 function Launch($arguments){
  $start=[Diagnostics.ProcessStartInfo]::new("$bin\copycrate-desktop.exe",$arguments)
  $start.UseShellExecute=$false
  $script:app=[Diagnostics.Process]::Start($start)
  $hwnd=Await {$script:app.Refresh(); if($script:app.HasExited){throw "Fluxit exited ($($script:app.ExitCode))"}; if($script:app.MainWindowHandle -ne 0 -and $script:app.MainWindowTitle -eq 'Fluxit'){$script:app.MainWindowHandle}} 'No Fluxit editor.'
  $script:main=[Windows.Automation.AutomationElement]::FromHandle($hwnd)
  Need ($script:main.Current.ProcessId -eq $script:app.Id) 'Unexpected window owner.'
 }
 function Find($window,$name,$type){
  $nodes=$window.FindAll([Windows.Automation.TreeScope]::Descendants,[Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty,$name))
  foreach($node in $nodes){
   if($node.Current.ProcessId -eq $script:app.Id -and (!$type -or $node.Current.ControlType -eq $type)){return $node}
  }
 }
 function Click($name,$window=$script:main){
  $e=Await {Find $window $name ([Windows.Automation.ControlType]::Button)} "Missing button $name"
  Need $e.Current.IsEnabled "Disabled button $name"
  $invoke=$null;Need ($e.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern,[ref]$invoke)) "Not invocable: $name"
  $invoke.Invoke()
 }
 function Expect($name){$null=Await {Find $script:main $name $null} "Missing label: $name"}
 function EndOwned{Need ($script:app.CloseMainWindow() -and $script:app.WaitForExit(10000) -and $script:app.ExitCode -eq 0) 'Cannot close owned editor.'}
 function FillNativeDialog($title,$action,$path){
  $root=[Windows.Automation.AutomationElement]::RootElement
  $condition=[Windows.Automation.AndCondition]::new(
      [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty,$title),
      [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ProcessIdProperty,[int]$script:app.Id)
  )
  $dialog=Await {$root.FindFirst([Windows.Automation.TreeScope]::Children,$condition)} "Missing owned dialog: $title"
  # The English native dialog owns Alt+N (File name). Test the actual keyboard
  # path: sibling UIA providers do not reliably expose a named Edit element.
  if(!('FluxitDialogProof' -as [type])){
     Add-Type 'using System; using System.Runtime.InteropServices; public static class FluxitDialogProof { [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow(); }'
  }
  $handle=[IntPtr]$dialog.Current.NativeWindowHandle
  Need ($handle -ne [IntPtr]::Zero -and [FluxitDialogProof]::GetForegroundWindow() -eq $handle) 'The owned native dialog is not foreground.'
  [Windows.Forms.SendKeys]::SendWait('%n')
  Need ([FluxitDialogProof]::GetForegroundWindow() -eq $handle) 'Native dialog lost focus.'
  [Windows.Forms.SendKeys]::SendWait('^a'+$path)
  Need ([FluxitDialogProof]::GetForegroundWindow() -eq $handle) 'Native dialog lost focus before acceptance.'
  [Windows.Forms.SendKeys]::SendWait('{ENTER}')
 }
 Launch ('--open-queue "'+$queue+'"')
 Click 'Queued jobs (0)'
 Click 'Add current queue to jobs'
 Expect 'Queued jobs (1)'
 Click 'Save new job list'
 FillNativeDialog 'Save new job list' 'Save' $saved
 [void](Await {Test-Path -LiteralPath $saved} 'Job list file was not saved.')
 $jobHash=Hash $saved
 $record=Get-Content -LiteralPath $saved -Raw|ConvertFrom-Json
 Need ($record.version -eq 1 -and $record.jobs.Count -eq 1 -and $record.jobs[0].queue.destinations[0] -eq $dest) 'Job list payload differs.'
 Click 'Close queued jobs'
 EndOwned
 Launch ''
 Click 'Queued jobs (0)'
 Click 'Replace pending from job list'
 FillNativeDialog 'Open saved job list and replace pending jobs' 'Open' $saved
 Expect 'Queued jobs (1)'
 Expect 'Pending jobs replaced. Select Run queued jobs to start.'
 Need ((Hash $saved) -eq $jobHash -and (Get-ChildItem -LiteralPath $dest -Force|Measure-Object).Count -eq 0) 'Opening the list wrote data or copied files.'
 Click 'Close queued jobs'
 EndOwned
 Emit @{phase='job-list'; verifiedNativeSaveOpen=$true; restart=$true; nonwriting=$true}

 $sendto=[Environment]::GetFolderPath([Environment+SpecialFolder]::SendTo)
 $link=Join-Path $sendto 'Fluxit (review sources).lnk'
 Need (!(Test-Path -LiteralPath $link)) 'This disposable profile already has a Fluxit shortcut; do not replace it.'
 & "$PSScriptRoot\Set-FluxitSendTo.ps1" -Action Install -DesktopExe "$bin\copycrate-desktop.exe" -WhatIf
 Need (!(Test-Path -LiteralPath $link)) 'WhatIf wrote a shortcut.'
 & "$PSScriptRoot\Set-FluxitSendTo.ps1" -Action Install -DesktopExe "$bin\copycrate-desktop.exe"
 $added=$true
 $linkHash=Hash $link
 $com=New-Object -ComObject WScript.Shell
 $icon=$com.CreateShortcut($link)
 Need ($icon.TargetPath -ieq "$bin\copycrate-desktop.exe" -and $icon.Arguments -ceq '--review-sources') 'Incorrect shortcut target or review flag.'
 $wrong=Join-Path $trial 'other\copycrate-desktop.exe'
 $refused=$false
 try{& "$PSScriptRoot\Set-FluxitSendTo.ps1" -Action Remove -DesktopExe $wrong}catch{$refused=$true}
 Need ($refused -and (Hash $link) -eq $linkHash) 'An unrelated executable could remove the shortcut.'
 Launch ('--review-sources "'+$a+'" "'+$b+'"')
 Expect 'Review these sources, then choose a destination. Nothing has been copied.'
 Expect $a
 Expect $b
 $copy=Find $script:main 'Copy and verify' ([Windows.Automation.ControlType]::Button)
 Need ($copy -and !$copy.Current.IsEnabled) 'Review has an eligible transfer without choosing a destination.'
 Need ((Hash $a) -eq $aHash -and (Hash $b) -eq $bHash -and (Get-ChildItem -LiteralPath $dest -Force|Measure-Object).Count -eq 0) 'Review changed transfer data.'
 EndOwned
 & "$PSScriptRoot\Set-FluxitSendTo.ps1" -Action Remove -DesktopExe "$bin\copycrate-desktop.exe"
 Need (!(Test-Path -LiteralPath $link)) 'Expected shortcut still exists after removal.'
 $added=$false
 Emit @{phase='PASS'; jobs=$true; sendToInstallRemove=$true; reviewOnly=$true; explorerMenuClick=$false; build=$os.CurrentBuildNumber; desktop=$pins.'copycrate-desktop.exe'; cli=$pins.'copycrate.exe'}
}catch{
 Emit @{phase='ERROR';message=$_.Exception.Message;line=$_.InvocationInfo.ScriptLineNumber}
 throw
}finally{
 if($app -and !$app.HasExited){try{$null=$app.CloseMainWindow();if(!$app.WaitForExit(5000)){$app.Kill()}}catch{}}
 if($added){try{& "$PSScriptRoot\Set-FluxitSendTo.ps1" -Action Remove -DesktopExe "$bin\copycrate-desktop.exe"}catch{}}
 $port.Dispose()
}

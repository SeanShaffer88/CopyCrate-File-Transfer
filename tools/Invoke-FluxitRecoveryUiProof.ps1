param([Parameter(Mandatory)][switch]$DisposableInteractiveGuest)
$ErrorActionPreference='Stop'
function Need($ok,$message){if(!$ok){throw $message}}
$bios=Get-ItemProperty 'HKLM:\HARDWARE\DESCRIPTION\System\BIOS'
$os=Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
Need ($DisposableInteractiveGuest -and [Environment]::UserInteractive -and $bios.SystemProductName -eq 'VirtualBox' -and [int]$os.CurrentBuildNumber -ge 22000) 'Owned interactive Windows 11 VirtualBox guest required.'
Need (!( [Net.NetworkInformation.NetworkInterface]::GetAllNetworkInterfaces() | Where-Object {$_.NetworkInterfaceType -ne 'Loopback' -and $_.OperationalStatus -eq 'Up'})) 'Disconnect guest networking.'
$port=[IO.Ports.SerialPort]::new('COM1',115200);$port.Open()
function Emit($report){$port.WriteLine('RECOVERY '+($report|ConvertTo-Json -Compress -Depth 5))}
function Hash($path){(Get-FileHash -LiteralPath $path).Hash}
$app=$null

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
  $e=Await { $candidate=Find $window $name ([Windows.Automation.ControlType]::Button);if($candidate -and $candidate.Current.IsEnabled){$candidate} } "Missing or disabled button $name"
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
  # Only this disposable guest clipboard is used; the host shares no clipboard.
  [Windows.Forms.Clipboard]::SetText($path)
  [Windows.Forms.SendKeys]::SendWait('^a^v')
  Need ([FluxitDialogProof]::GetForegroundWindow() -eq $handle) 'Native dialog lost focus before acceptance.'
  [Windows.Forms.SendKeys]::SendWait('{ENTER}')
 }

 $report=Join-Path $trial 'probe-initial.json'
 $recovery=Join-Path $trial 'job recovery.json'
 $outA=Join-Path $dest 'one with spaces.txt'
 $outB=Join-Path $dest 'two.txt'
 $lock=[IO.File]::Open($a,'Open','Read','None')
 try{
  Launch ('--open-queue "'+$queue+'"')
  Click 'Copy and verify'
  Expect 'Needs attention'
  Expect 'Copied and verified'
  Need (!(Test-Path -LiteralPath $outA) -and (Hash $outB) -eq $bHash) 'Unexpected initial outputs.'
  $stamp=[DateTime]::new(2001,2,3,4,5,6,[DateTimeKind]::Utc)
  [IO.File]::SetLastWriteTimeUtc($outB,$stamp)
  Emit @{run=2;phase='initial-transfer';lockedItemReported=$true;goodFileVerified=$true}
  Click 'Advanced'
  Click 'Recovery files'
  Click 'Save new recovery session'
  FillNativeDialog 'Save new recovery session' 'Save' $recovery
  Expect 'Saved a new recovery session with this queue and its retry report.'
  Need ((Get-Content -LiteralPath $recovery -Raw|ConvertFrom-Json).version -eq 1) 'Recovery session schema mismatch.'
  EndOwned
  Launch ''
  Expect 'From'
  Expect 'To'
  Expect 'Results'
  Need (!(Find $script:main 'Open recovery session' $null)) 'Advanced controls are visible by default.'
  Click 'Advanced'
  Click 'Recovery files'
  Click 'Open recovery session'
  FillNativeDialog 'Open recovery session' 'Open' $recovery
  Expect 'Recovery session opened for review. Use Retry unresolved to retry the prior failed rows.'
  Expect 'Saved results ready for retry'
  Need (!(Test-Path -LiteralPath $outA) -and [IO.File]::GetLastWriteTimeUtc($outB) -eq $stamp) 'Opening the session changed destinations.'
 }finally{$lock.Dispose()}
 Click 'Retry unresolved'
 [void](Await {(Test-Path -LiteralPath $outA) -and (Hash $outA) -eq $aHash} 'Recovered file was not copied correctly.')
 Need ((Hash $outB) -eq $bHash -and [IO.File]::GetLastWriteTimeUtc($outB) -eq $stamp) 'The prior successful destination changed.'
 [void](Await { $copy=Find $script:main 'Copy and verify' ([Windows.Automation.ControlType]::Button); if($copy -and $copy.Current.IsEnabled){$true} } 'Worker did not finish before close.')
 EndOwned
 Emit @{run=2;phase='PASS';nativeRecoverySaveOpen=$true;explicitRetry=$true;priorResultUnchanged=$true;desktop=$pins.'copycrate-desktop.exe';build=$os.CurrentBuildNumber}

}catch{
 Emit @{run=2;phase='ERROR';message=$_.Exception.Message;line=$_.InvocationInfo.ScriptLineNumber}
 throw
}finally{
 if($app -and !$app.HasExited){try{$null=$app.CloseMainWindow();if(!$app.WaitForExit(5000)){$app.Kill()}}catch{}}
 $port.Dispose()
}

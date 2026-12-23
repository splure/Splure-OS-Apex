param([string]$ResultFile)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$logDir = Join-Path $env:ProgramData 'AME\Logs'
New-Item $logDir -ItemType Directory -Force -ErrorAction SilentlyContinue | Out-Null
$logFile = Join-Path $logDir 'DefenderON.log'
function Log($m) { "$(Get-Date -Format 'HH:mm:ss') $m" | Out-File $logFile -Append -Encoding utf8 }

$failed = New-Object System.Collections.Generic.List[string]
function Step($name, [scriptblock]$block) {
  try { & $block; Log "OK   $name" }
  catch { Log "FAIL $name - $($_.Exception.Message)"; $failed.Add($name) }
}

function Finish($text) {
  Log "=== finished: $text ==="
  if ($ResultFile) {
    $tmp = "$ResultFile.tmp"
    [IO.File]::WriteAllText($tmp, $text)
    Move-Item $tmp $ResultFile -Force
  }
  exit 0
}

function Set-Dword($path, $name, $value) {
  if (!(Test-Path $path)) { New-Item $path -Force | Out-Null }
  Set-ItemProperty -Path $path -Name $name -Value $value -Type DWord -Force
}

function Remove-Values($path, [string[]]$names) {
  if (!(Test-Path $path)) { return }
  foreach ($n in $names) { Remove-ItemProperty -Path $path -Name $n -Force -ErrorAction SilentlyContinue }
}

function Get-UserHives {
  Get-ChildItem 'Registry::HKEY_USERS' -ErrorAction SilentlyContinue |
    Where-Object { $_.PSChildName -match '^S-1-5-21-[\d-]+$' } |
    ForEach-Object { "Registry::HKEY_USERS\$($_.PSChildName)" }
}

Log '=== enable-defender.ps1 started ==='

$tiSid = 'S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464'
$isTI = [Security.Principal.WindowsIdentity]::GetCurrent().Groups | Where-Object { $_.Value -eq $tiSid }
if (!$isTI) { Finish 'FAIL: not running as TrustedInstaller' }

Step 'remove Splure-DefenderDisable task' {
  Unregister-ScheduledTask -TaskName 'Splure-DefenderDisable' -Confirm:$false -ErrorAction SilentlyContinue
  Remove-Item "$env:SystemRoot\Splure-DD.ps1" -Force -ErrorAction SilentlyContinue
}

Step 'Defender policy values' {
  $vals = 'DisableAntiSpyware','DisableAntiVirus','PassiveMode','ServiceKeepAlive','PreviousRunningMode','IsServiceRunning'
  Remove-Values 'HKLM:\SOFTWARE\Policies\Microsoft\Windows Defender' $vals
  Remove-Values 'HKLM:\SOFTWARE\Microsoft\Windows Defender' $vals
  Remove-Values 'HKLM:\SOFTWARE\Policies\Microsoft\Windows Defender\Real-Time Protection' @('DisableRealtimeMonitoring')
  Remove-Values 'HKLM:\SOFTWARE\Microsoft\Windows Defender\Real-Time Protection' @(
    'DisableBehaviorMonitoring','DisableIOAVProtection','DisableOnAccessProtection','DisableScanOnRealtimeEnable','DisableRealtimeMonitoring')
  Remove-Values 'HKLM:\SOFTWARE\Microsoft\Windows Defender\Spynet' @('DisableBlockAtFirstSeen')
}

Step 'service start types' {
  $services = [ordered]@{
    'WinDefend' = 2; 'WdNisSvc' = 3; 'WdNisDrv' = 3; 'WdFilter' = 0; 'WdBoot' = 0; 'MDCoreSvc' = 2
    'Sense' = 3; 'MsSecCore' = 0; 'MsSecFlt' = 0; 'MsSecWfp' = 3; 'SgrmBroker' = 2
    'wscsvc' = 2; 'SecurityHealthService' = 3; 'wtd' = 2; 'webthreatdefsvc' = 3; 'webthreatdefusersvc' = 2
  }
  foreach ($s in $services.Keys) {
    $k = "HKLM:\SYSTEM\CurrentControlSet\Services\$s"
    if (Test-Path $k) { Set-ItemProperty -Path $k -Name 'Start' -Value $services[$s] -Type DWord -Force }
  }
}

Step 'restore MpCmdRun.exe' {
  $dirs = @("$env:ProgramFiles\Windows Defender")
  $platform = "$env:ProgramData\Microsoft\Windows Defender\Platform"
  if (Test-Path $platform) { $dirs += Get-ChildItem $platform -Directory -ErrorAction SilentlyContinue | ForEach-Object { $_.FullName } }
  foreach ($d in $dirs) {
    $off = Join-Path $d 'OFFmeansOFF.exe'
    if ((Test-Path $off) -and !(Test-Path (Join-Path $d 'MpCmdRun.exe'))) { Rename-Item $off 'MpCmdRun.exe' -Force }
  }
}

Step 'SmartScreen' {
  Remove-Values 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\smartscreen.exe' @('Debugger')
  $ssOld = "$env:SystemRoot\System32\smartscreen.old"
  if ((Test-Path $ssOld) -and !(Test-Path "$env:SystemRoot\System32\smartscreen.exe")) { Rename-Item $ssOld 'smartscreen.exe' -Force }

  Set-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer' 'SmartScreenEnabled' 'Warn' -Type String -Force
  if (Test-Path 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Explorer') {
    Set-ItemProperty 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Explorer' 'SmartScreenEnabled' 'Warn' -Type String -Force
  }
  Remove-Values 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer' @('AicEnabled')
  Remove-Values 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\System' @('EnableSmartScreen','ShellSmartScreenLevel')
  Remove-Values 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AppHost' @('Enabled','PreventOverride')
  Remove-Values 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\CurrentVersion\AppHost' @('EnableWebContentEvaluation')

  foreach ($u in Get-UserHives) {
    $sw = "$u\Software\Microsoft"
    if (!(Test-Path $sw)) { continue }
    Set-Dword "$sw\Windows\CurrentVersion\AppHost" 'EnableWebContentEvaluation' 1
    Remove-Values "$sw\Windows\CurrentVersion\AppHost" @('PreventOverride')
    Set-Dword "$sw\Edge\SmartScreenEnabled" '(Default)' 1
  }
}

Step 'Web Threat Defense' {
  $notify = 'CaptureThreatWindow','NotifyMalicious','NotifyPasswordReuse','NotifyUnsafeApp'
  Remove-Values 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WTDS\Components' (@('ServiceEnabled') + $notify)
  Set-Dword 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\WTDS\Components' 'ServiceEnabled' 1
  Remove-Values 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\WTDS\Components' $notify
  Remove-Values 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\WTDS\FeatureFlags' @('BlockUxDisabled','TelemetryCallsEnabled')
}

Step 'Defender scheduled tasks' {
  $tasks = @(
    @('\Microsoft\Windows\Windows Defender\', 'Windows Defender Cache Maintenance'),
    @('\Microsoft\Windows\Windows Defender\', 'Windows Defender Cleanup'),
    @('\Microsoft\Windows\Windows Defender\', 'Windows Defender Scheduled Scan'),
    @('\Microsoft\Windows\Windows Defender\', 'Windows Defender Verification'),
    @('\Microsoft\Windows\ExploitGuard\', 'ExploitGuard MDM policy Refresh')
  )
  foreach ($t in $tasks) {
    if (Get-ScheduledTask -TaskPath $t[0] -TaskName $t[1] -ErrorAction SilentlyContinue) {
      Enable-ScheduledTask -TaskPath $t[0] -TaskName $t[1] | Out-Null
    }
  }
}

Step 'ETW loggers' {
  foreach ($l in 'DefenderApiLogger','DefenderAuditLogger') {
    $k = "HKLM:\SYSTEM\CurrentControlSet\Control\WMI\Autologger\$l"
    if (Test-Path $k) { Set-ItemProperty -Path $k -Name 'Start' -Value 1 -Type DWord -Force }
  }
}

Step 'Windows Security UI' {
  if (Test-Path "$env:SystemRoot\System32\SecurityHealthSystray.exe") {
    Set-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Run' 'SecurityHealth' '%windir%\system32\SecurityHealthSystray.exe' -Type ExpandString -Force
  }
  Remove-Values 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run' @('SecurityHealth')

  foreach ($u in Get-UserHives) {
    Remove-Values "$u\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\Windows.SystemToast.SecurityAndMaintenance" @('Enabled')
  }

  $k = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Explorer'
  $v = (Get-ItemProperty $k -Name SettingsPageVisibility -ErrorAction SilentlyContinue).SettingsPageVisibility
  if ($v -and $v -match '^hide:') {
    $pages = @($v.Substring(5).Split(';') | Where-Object { $_ -and $_ -ne 'windowsdefender' })
    if ($pages.Count -eq 0) { Remove-ItemProperty $k -Name SettingsPageVisibility -Force }
    else { Set-ItemProperty $k -Name SettingsPageVisibility -Value ('hide:' + ($pages -join ';')) -Type String -Force }
  }
}

Step 'MpCmdRun -EnableService' {
  $mp = "$env:ProgramFiles\Windows Defender\MpCmdRun.exe"
  if (Test-Path $mp) {
    $p = Start-Process $mp -ArgumentList '-EnableService -HighPriority' -WindowStyle Hidden -PassThru
    if (!$p.WaitForExit(60000)) { $p.Kill() }
  }
}

foreach ($s in 'wscsvc','WinDefend','SecurityHealthService') { Start-Service $s -ErrorAction SilentlyContinue }

if ($failed.Count -eq 0) { Finish 'OK' }
Finish ("FAIL: " + ($failed -join ', ') + " (see $logFile)")

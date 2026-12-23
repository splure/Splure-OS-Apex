param([string]$ResultFile)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$logDir = Join-Path $env:ProgramData 'AME\Logs'
New-Item $logDir -ItemType Directory -Force -ErrorAction SilentlyContinue | Out-Null
$logFile = Join-Path $logDir 'DefenderOFF.log'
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

function Get-UserHives {
  Get-ChildItem 'Registry::HKEY_USERS' -ErrorAction SilentlyContinue |
    Where-Object { $_.PSChildName -match '^S-1-5-21-[\d-]+$' } |
    ForEach-Object { "Registry::HKEY_USERS\$($_.PSChildName)" }
}

Log '=== disable-defender.ps1 started ==='

$tiSid = 'S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464'
$me = [Security.Principal.WindowsIdentity]::GetCurrent()
$isTI = ($me.Groups.Value -contains $tiSid) -or ($me.User.Value -eq $tiSid)
if (!$isTI) { Finish 'FAIL: not running as TrustedInstaller' }

Step 'check tamper protection' {
  $tp = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Defender\Features' -Name TamperProtection -ErrorAction SilentlyContinue).TamperProtection
  Log "TamperProtection = $tp"
}

Step 'Defender policy values' {
  $vals = [ordered]@{ DisableAntiSpyware = 1; DisableAntiVirus = 1; PassiveMode = 1; ServiceKeepAlive = 0; PreviousRunningMode = 0; IsServiceRunning = 0 }
  foreach ($k in 'HKLM:\SOFTWARE\Policies\Microsoft\Windows Defender', 'HKLM:\SOFTWARE\Microsoft\Windows Defender') {
    foreach ($n in $vals.Keys) { Set-Dword $k $n $vals[$n] }
  }
  Set-Dword 'HKLM:\SOFTWARE\Policies\Microsoft\Windows Defender\Real-Time Protection' 'DisableRealtimeMonitoring' 1
  foreach ($n in 'DisableBehaviorMonitoring','DisableIOAVProtection','DisableOnAccessProtection','DisableScanOnRealtimeEnable','DisableRealtimeMonitoring') {
    Set-Dword 'HKLM:\SOFTWARE\Microsoft\Windows Defender\Real-Time Protection' $n 1
  }
  Set-Dword 'HKLM:\SOFTWARE\Microsoft\Windows Defender\Spynet' 'DisableBlockAtFirstSeen' 1
}

Step 'stop Security Center' {
  $wsc = Get-Service wscsvc -ErrorAction SilentlyContinue
  if ($wsc -and $wsc.Status -ne 'Stopped') {
    try { $wsc.Stop(); $wsc.WaitForStatus('Stopped', [TimeSpan]::FromSeconds(15)) } catch {}
  }
}

Step 'disable running engine' {
  $dirs = @("$env:ProgramFiles\Windows Defender")
  $svcImage = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Services\WinDefend' ImagePath -ErrorAction SilentlyContinue).ImagePath
  if ($svcImage) {
    $svcDir = Split-Path $svcImage.Trim('"')
    if ($svcDir -and (Test-Path $svcDir) -and ($dirs -notcontains $svcDir)) { $dirs += $svcDir }
  }
  $ran = $false
  foreach ($d in $dirs) {
    $mp = Join-Path $d 'MpCmdRun.exe'
    if (Test-Path $mp) {
      try {
        $p = Start-Process $mp -ArgumentList '-DisableService -HighPriority' -WindowStyle Hidden -PassThru
        if (!$p.WaitForExit(60000)) { $p.Kill() }
        $ran = $true
      } catch { Log "MpCmdRun in $d failed: $($_.Exception.Message)" }
    }
  }
  if (!$ran) { Log 'no MpCmdRun found to disable the service' }

  $wait = 14
  while ((Get-Process MsMpEng -ErrorAction SilentlyContinue) -and $wait -gt 0) { Start-Sleep 1; $wait-- }

  foreach ($d in $dirs) {
    $mp = Join-Path $d 'MpCmdRun.exe'
    $off = Join-Path $d 'OFFmeansOFF.exe'
    if ((Test-Path $mp) -and !(Test-Path $off)) {
      for ($i = 0; $i -lt 10; $i++) {
        try { Rename-Item $mp 'OFFmeansOFF.exe' -Force -ErrorAction Stop; Log "renamed MpCmdRun in $d"; break }
        catch { Stop-Process -Name MpCmdRun -Force -ErrorAction SilentlyContinue; Start-Sleep 3 }
      }
    }
  }
}

Step 'service start types' {
  $services = [ordered]@{
    'WinDefend' = 4; 'WdNisSvc' = 4; 'Sense' = 4; 'MDCoreSvc' = 4
    'webthreatdefsvc' = 4; 'webthreatdefusersvc' = 4; 'wscsvc' = 4
  }
  foreach ($s in $services.Keys) {
    $k = "HKLM:\SYSTEM\CurrentControlSet\Services\$s"
    if (Test-Path $k) { Set-Dword $k 'Start' $services[$s] }
  }
}

Step 'ETW loggers' {
  foreach ($l in 'DefenderApiLogger','DefenderAuditLogger') {
    $k = "HKLM:\SYSTEM\CurrentControlSet\Control\WMI\Autologger\$l"
    if (Test-Path $k) { Set-Dword $k 'Start' 0 }
  }
}

Step 'SmartScreen' {
  Set-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer' 'SmartScreenEnabled' 'Off' -Type String -Force
  if (Test-Path 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Explorer') {
    Set-ItemProperty 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Explorer' 'SmartScreenEnabled' 'Off' -Type String -Force
  }
  Set-Dword 'HKLM:\SYSTEM\CurrentControlSet\Control\CI\Policy' 'VerifiedAndReputablePolicyState' 0
  foreach ($u in Get-UserHives) {
    $sw = "$u\Software\Microsoft"
    if (!(Test-Path $sw)) { continue }
    Set-Dword "$sw\Windows\CurrentVersion\AppHost" 'EnableWebContentEvaluation' 0
    Set-Dword "$sw\Windows\CurrentVersion\AppHost" 'PreventOverride' 0
    Set-Dword "$sw\Edge\SmartScreenEnabled" '(Default)' 0
  }
  Stop-Process -Name smartscreen -Force -ErrorAction SilentlyContinue
  $ss = "$env:SystemRoot\System32\smartscreen.exe"
  if (Test-Path $ss) {
    try { Rename-Item $ss 'smartscreen.old' -Force -ErrorAction Stop; Log 'renamed smartscreen.exe' } catch { Log "smartscreen rename failed: $($_.Exception.Message)" }
  }
}

Step 'Web Threat Defense' {
  $notify = 'CaptureThreatWindow','NotifyMalicious','NotifyPasswordReuse','NotifyUnsafeApp'
  Set-Dword 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WTDS\Components' 'ServiceEnabled' 0
  foreach ($n in $notify) { Set-Dword 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\WTDS\Components' $n 0 }
}

Step 'Defender scheduled tasks' {
  $tasks = @(
    @('\Microsoft\Windows\Windows Defender\', 'Windows Defender Cache Maintenance'),
    @('\Microsoft\Windows\Windows Defender\', 'Windows Defender Cleanup'),
    @('\Microsoft\Windows\Windows Defender\', 'Windows Defender Scheduled Scan'),
    @('\Microsoft\Windows\Windows Defender\', 'Windows Defender Verification')
  )
  foreach ($t in $tasks) {
    if (Get-ScheduledTask -TaskPath $t[0] -TaskName $t[1] -ErrorAction SilentlyContinue) {
      Disable-ScheduledTask -TaskPath $t[0] -TaskName $t[1] -ErrorAction SilentlyContinue | Out-Null
    }
  }
}

Step 'suppress Security notifications' {
  foreach ($u in Get-UserHives) {
    $n = "$u\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\Windows.SystemToast.SecurityAndMaintenance"
    Set-Dword $n 'Enabled' 0
  }
  Remove-Item 'HKLM:\SOFTWARE\Microsoft\Windows Security Health\State\Persist' -Recurse -Force -ErrorAction SilentlyContinue
}

if ($failed.Count -eq 0) { Finish 'OK' }
Finish ("FAIL: " + ($failed -join ', ') + " (see $logFile)")

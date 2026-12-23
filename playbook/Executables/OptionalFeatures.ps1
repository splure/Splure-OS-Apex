# Turns Windows optional features off or on, touching only the ones that need a change.
. "$PSScriptRoot\ApexCommon.ps1"

$wanted = @{ DirectPlay = $true }
@'
SMBDirect
MSRDC-Infrastructure
Workfolders-Client
WCF-Services45
WCF-TCP-PortSharing45
Microsoft-Hyper-V-All
Microsoft-Hyper-V
Microsoft-Hyper-V-Tools-All
Microsoft-Hyper-V-Management-PowerShell
Microsoft-Hyper-V-Hypervisor
Microsoft-Hyper-V-Services
Microsoft-Hyper-V-Management-Clients
'@ -split '\r?\n' | ForEach-Object { $wanted[$_] = $false }

foreach ($feature in Get-WindowsOptionalFeature -Online | Where-Object { $wanted.ContainsKey($_.FeatureName) }) {
    $name = $feature.FeatureName
    $isOn = "$($feature.State)" -notlike 'Disabled*'
    if ($isOn -eq $wanted[$name]) { continue }
    if ($isOn) { [void](Disable-WindowsOptionalFeature -Online -FeatureName $name -NoRestart) }
    else { [void](Enable-WindowsOptionalFeature -Online -FeatureName $name -All -NoRestart) }
    Write-Log "$name turned $(if ($isOn) { 'off' } else { 'on' })"
}

Get-WindowsCapability -Online -Name 'App.StepsRecorder*' | Where-Object { "$($_.State)" -ne 'NotPresent' } | ForEach-Object {
    [void](Remove-WindowsCapability -Online -Name $_.Name)
    Write-Log "$($_.Name) removed"
}

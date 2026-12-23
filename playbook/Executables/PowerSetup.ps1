# Power settings for desktops and laptops, plus a power plan menu on the desktop's right-click menu.
. "$PSScriptRoot\ApexCommon.ps1"
$system = "$HKLM\SYSTEM\CurrentControlSet"
$menu = "$HKLM\SOFTWARE\Classes\DesktopBackground\Shell\PowerPlan"

function Add-MenuItem([string]$Id, [string]$Text, [string]$Command, [switch]$LineAbove) {
    $item = "$menu\shell\${Id}menu"
    Set-Reg $item 'MUIVerb' $Text String
    Set-Reg $item 'Icon' 'powercpl.dll' String
    if ($LineAbove) { Set-Reg $item 'CommandFlags' 32 }
    Set-Reg "$item\command" '' $Command String
}

# Shows a hidden power setting in Power Options and sets it on the active plan.
function Set-PowerValue([string]$Group, [string]$Setting, [int]$Value, [switch]$PluggedInOnly) {
    Set-Reg "$system\Control\Power\PowerSettings\$Group\$Setting" 'Attributes' 2
    powercfg.exe /setacvalueindex SCHEME_CURRENT $Group $Setting $Value 2>&1 | Out-Null
    if (-not $PluggedInOnly) { powercfg.exe /setdcvalueindex SCHEME_CURRENT $Group $Setting $Value 2>&1 | Out-Null }
}

# Turns off every listed value found below a key. Walks with .NET because the tree is huge.
function Clear-ValueBelow([Microsoft.Win32.RegistryKey]$Key, [string[]]$Names) {
    foreach ($name in $Key.GetValueNames()) {
        if ($Names -contains $name) { Set-Reg $Key.Name $name 0 }
    }
    foreach ($child in $Key.GetSubKeyNames()) {
        $sub = try { $Key.OpenSubKey($child) } catch { $null }
        if ($sub) { Clear-ValueBelow $sub $Names; $sub.Close() }
    }
}

Set-Reg $menu 'MUIVerb' 'Choose Power Plan' String
Set-Reg $menu 'Icon' 'powercpl.dll' String
Set-Reg $menu 'Position' 'Middle' String
Set-Reg $menu 'SubCommands' '' String
Add-MenuItem '01' 'Power Saver' 'powercfg.exe /setactive a1841308-3541-4fab-bc81-f71556f20b4a'
Add-MenuItem '02' 'Balanced' 'powercfg.exe /setactive 381b4222-f694-41f0-9685-ff5bb260df2e'
Add-MenuItem '03' 'High Performance' 'powercfg.exe /setactive 8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c'
Add-MenuItem '07' 'Power Options' 'control.exe powercfg.cpl' -LineAbove

$kind = Get-PcKind -CheckBattery
Write-Log "this PC: $kind"

if ($kind -eq 'Laptop') {
    # Keep what laptops need: serial devices, Wi-Fi, ACPI events and power throttling.
    'serenum', 'sermouse', 'serial' | ForEach-Object { Set-Reg "$system\Services\$_" 'Start' 3 }
    'wlansvc', 'wmiacpi' | ForEach-Object { Set-Reg "$system\Services\$_" 'Start' 2 }
    Set-Reg "$system\Control\Power\PowerThrottling" 'PowerThrottlingOff' 0
}
if ($kind -ne 'Desktop') { return }

# The playbook only creates this plan on desktops.
Add-MenuItem '04' 'Ultimate Performance' 'powercfg.exe /setactive 79c774c4-4bb0-4c5c-b527-795d17cd9628'

# Switching the processor's idle states off and on.
$idle = 'cmd.exe /c powercfg /setacvalueindex scheme_current sub_processor 5d76a2ca-e8c0-402f-a133-2158492d58ad {0} && powercfg /setactive scheme_current'
Add-MenuItem '05' 'Disable Idle' ($idle -f 1) -LineAbove
Add-MenuItem '06' 'Enable Idle' ($idle -f 0)

# Devices must not power down or wake the PC.
$enum = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey('SYSTEM\CurrentControlSet\Enum')
if ($enum) {
    Clear-ValueBelow $enum ('EnhancedPowerManagementEnabled AllowIdleIrpInD3 EnableSelectiveSuspend DeviceSelectiveSuspended ' +
        'SelectiveSuspendEnabled SelectiveSuspendOn WaitWakeEnabled D3ColdSupported WdfDirectedPowerTransitionEnable ' +
        'EnableIdlePowerManagement IdleInWorkingState WakeEnabled').Split(' ')
}
$usb = "$system\Services\USBHUB3\Parameters"
Set-Reg $usb 'DisableLPM' 1
Set-Reg $usb 'DisableSelectiveSuspendUI' 1
Set-Reg $usb 'Ceip' 0
'USBHUB3', 'usbccgp', 'pci' | ForEach-Object { Set-Reg "$system\Services\$_\Parameters" 'D3ColdSupported' 0 }
Set-Reg "$system\Services\pci\Parameters" 'D3ColdSupport' 0
Get-WmiObject MSPower_DeviceEnable -Namespace root\wmi | ForEach-Object {
    $_.Enable = $false
    try { [void]$_.Put() } catch { }
}

# No hibernation and no timeouts.
powercfg.exe /hibernate off
'monitor', 'disk', 'standby', 'hibernate' | ForEach-Object { powercfg.exe /change "$_-timeout-dc" 0 }

# USB selective suspend.
'/setacvalueindex', '/setdcvalueindex' | ForEach-Object {
    powercfg.exe $_ SCHEME_CURRENT 2a737441-1930-4402-8d77-b2bebba308a3 48e6b7a6-50f5-4782-a5d4-53bb8f07e226 0 2>&1 | Out-Null
}
# Processor: all cores stay unparked.
$processor = '54533251-82be-4824-96c1-47b60b740d00'
'0cc5b647-c1df-4637-891a-dec35c318583', 'ea062031-0e34-4ff1-9b6d-eb1059334028', '943c8cb6-6f93-4227-ad87-e9a3feec08d1' |
    ForEach-Object { Set-PowerValue $processor $_ 100 }
'f7277c87-9043-4248-9e8d-db20e412c751', 'df142941-20f1-4cc0-928d-fde8c3378dce', 'a55612aa-f624-42c6-a443-7397d064c04f', '2430ab6f-a520-44a2-9601-f7f23b5134b1' |
    ForEach-Object { Set-PowerValue $processor $_ 0 }
# Disk: no SATA link power saving while plugged in.
Set-PowerValue '0012ee47-9041-4b5d-9b77-535fba8b1442' '0b2d69d7-a2a1-449c-9680-f91c70521c60' 0 -PluggedInOnly
powercfg.exe /setactive SCHEME_CURRENT

# Battery and power-estimation parts a desktop doesn't use.
'CmBatt', 'acpiex', 'acpipagr', 'acpipmi', 'acpitime', 'bam' | ForEach-Object { Set-Reg "$system\Services\$_" 'Start' 4 }
Set-Reg "$system\Control\Power" 'EnergyEstimationEnabled' 0
Set-Reg "$system\Control\Power\PowerThrottling" 'PowerThrottlingOff' 1
Set-Reg "$system\Services\iphlpsvc\Teredo" 'AllowLowPowerMode' 0
Set-Reg "$HKLM\$CurrentVersion\Policies\MobilityCenter" 'NoMobilityCenter' 1
'SleepStudy', 'Kernel-Processor-Power', 'UserModePowerService' | ForEach-Object {
    wevtutil.exe set-log "Microsoft-Windows-$_/Diagnostic" /enabled:false 2>&1 | Out-Null
}

Disable-MMAgent -MemoryCompression
foreach ($user in Get-UserHive) { Set-Reg "$user\Software\Microsoft\input\Settings" 'InsightsEnabled' 0 }

# Device settings: DMA remapping off, message signaled interrupts on, unused system devices off.
. "$PSScriptRoot\ApexCommon.ps1"
# Desktops only. On laptops these can break graphics, storage or sleep.
if ((Get-PcKind -CheckBattery) -ne 'Desktop') { Write-Log 'skipped: not a desktop PC'; return }
$system = "$HKLM\SYSTEM\CurrentControlSet"

# Kernel DMA Protection: allow all devices, and no remapping in drivers that declare support for it.
Set-Reg "$HKLM\SOFTWARE\Microsoft\PolicyManager\default\DmaGuard\DeviceEnumerationPolicy" 'value' 2
foreach ($service in [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey('SYSTEM\CurrentControlSet\Services').GetSubKeyNames()) {
    $key = "$system\Services\$service\Parameters"
    if ($null -ne (Get-Reg $key 'DmaRemappingCompatible')) { Set-Reg $key 'DmaRemappingCompatible' 0 }
}

# Message signaled interrupts for storage, graphics and network cards.
'Win32_IDEController', 'Win32_VideoController', 'Win32_NetworkAdapter' | ForEach-Object { Get-CimInstance $_ } |
    ForEach-Object { $_.PNPDeviceID } | Where-Object { $_ -like 'PCI\VEN_*' } | Select-Object -Unique |
    ForEach-Object { Set-Reg "$system\Enum\$_\Device Parameters\Interrupt Management\MessageSignaledInterruptProperties" 'MSISupported' 1 }

# Default interrupt priority for every PCI device.
Get-ChildItem "Registry::$system\Enum\PCI" | Get-ChildItem | ForEach-Object {
    Remove-RegValue "$($_.Name)\Device Parameters\Interrupt Management\Affinity Policy" 'DevicePriority'
}

$unused = 'ACPI Processor Aggregator', 'ACPI Wake Alarm', 'AMD Crash Defender', 'High Precision Event Timer', 'Intel(R) Platform Monitoring Technology Device'
foreach ($device in Get-CimInstance Win32_PnPEntity) {
    if ($unused | Where-Object { "$($device.Name)".Contains($_) }) {
        pnputil.exe /disable-device $device.DeviceID 2>&1 | Out-Null
        Write-Log "disabled $($device.Name)"
    }
}

# Desktops: lower network latency and no power saving on wired network adapters.
. "$PSScriptRoot\ApexCommon.ps1"
if ((Get-PcKind -CheckBattery) -ne 'Desktop') { return }
$system = "$HKLM\SYSTEM\CurrentControlSet"

Set-Reg "$system\Services\Dnscache\Parameters" 'DisableCoalescing' 1
'Local', 'GroupPolicy' | ForEach-Object { Set-Reg "$HKLM\SOFTWARE\Policies\Microsoft\Windows\WcmSvc\$_" 'fDisablePowerManagement' 1 }

# Every network adapter has a numbered key here. Only wireless ones have a *PhyType value.
$adapters = Get-ChildItem "Registry::$system\Control\Class\{4d36e972-e325-11ce-bfc1-08002be10318}" | Where-Object { $_.PSChildName -match '^\d{4}$' }
$wireless = @($adapters | Where-Object { $_.GetValueNames() -contains '*PhyType' })
$wirelessIds = @($wireless | ForEach-Object { $_.GetValue('NetCfgInstanceId') })

foreach ($interface in Get-ChildItem "Registry::$system\Services\Tcpip\Parameters\Interfaces") {
    if ($wirelessIds -contains $interface.PSChildName) { continue }
    'TcpAckFrequency', 'TCPNoDelay' | ForEach-Object { Set-Reg $interface.Name $_ 1 }
}

# Driver options, grouped by what they do. Only options the driver already has are changed.
$options = @{}
$off = @(
    # Energy efficient Ethernet and link speed reduction
    '*EEE AdvancedEEE EEELinkAdvertisement EeePhyEnable EnableGreenEthernet EnableGigaLite GigaLite ReduceSpeedOnPowerDown'
    # Sleep states and idle power
    '*DeviceSleepOnDisconnect *SipsEnabled *SelectiveSuspend *NicAutoPowerSaver *EnableDynamicPowerGating DynamicPowerGating EnableAspm ASPM'
    'AutoPowerSaveModeEnabled EnableModernStandby EnableD3ColdInS0 EnablePowerManagement EnableSavePowerNow SavePowerNowEnabled'
    'PowerDownPll PowerSaveEnable PowerSavingMode ULPMode'
    # Waking the PC
    '*ModernStandbyWoLMagicPacket *WakeOnMagicPacket *WakeOnPattern EnablePME ForceWakeFromMagicPacketOnModernStandby S5WakeOnLan'
    'WakeFromPowerOff WakeFromS5 WakeOn WakeOnLink WakeOnLinkChg WakeOnLinkUp WakeOnSlot WakeUpModeCap'
    # Logging
    'LogLinkStateEvent'
)
($off -join ' ').Split(' ') | ForEach-Object { $options[$_] = '0' }
'WakeOnMagicPacketFromS5', 'WolShutdownLinkSpeed' | ForEach-Object { $options[$_] = '2' }

foreach ($adapter in $adapters) {
    $has = $adapter.GetValueNames()
    if ($has -notcontains '*SpeedDuplex' -or $has -contains '*PhyType') { continue }
    foreach ($name in $has) {
        if ($options.ContainsKey($name)) { Set-Reg $adapter.Name $name $options[$name] String }
        elseif ($name -eq 'PnPCapabilities') { Set-Reg $adapter.Name $name 24 }
    }
}

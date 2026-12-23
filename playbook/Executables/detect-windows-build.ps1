# Look and behavior settings that depend on the Windows version.
. "$PSScriptRoot\ApexCommon.ps1"
$build = Get-WindowsBuild
$advanced = "$CurrentVersion\Explorer\Advanced"
$gpu = 'Software\Microsoft\DirectX\UserGpuPreferences'

# Per-user values: key, name, value, kind.
$settings = @(
    , @('Control Panel\Desktop', 'DragFullWindows', '0', 'String')
    , @('Control Panel\Desktop', 'UserPreferencesMask', [byte[]](0x90, 0x12, 0x03, 0x80, 0x12, 0, 0, 0), 'Binary')
    , @('Control Panel\Desktop\WindowMetrics', 'MinAnimate', '0', 'String')
    , @($advanced, 'ListviewAlphaSelect', 0, 'DWord')
    , @($advanced, 'ListviewShadow', 0, 'DWord')
    , @($advanced, 'TaskbarAnimations', 0, 'DWord')
    , @("$CurrentVersion\Explorer\VisualEffects", 'VisualFXSetting', 3, 'DWord')
    , @('Software\Microsoft\Windows\DWM', 'EnableAeroPeek', 0, 'DWord')
    , @("$CurrentVersion\PenWorkspace", 'PenWorkspaceButtonDesiredVisibility', 0, 'DWord')
)

if ($build -ge 22000) {
    $classicMenu = 'Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}'
    $settings += @(
        , @($classicMenu, '', '', 'String')
        , @("$classicMenu\InprocServer32", '', '', 'String')
        , @($gpu, 'DirectXUserGlobalSettings', 'SwapEffectUpgradeEnable=1;VRROptimizeEnable=0;', 'String')
        , @($advanced, 'ShowTaskViewButton', 0, 'DWord')
        , @("$CurrentVersion\Themes\Personalize", 'EnableTransparency', 0, 'DWord')
        , @('Software\Microsoft\Windows\DWM', 'AlwaysHibernateThumbnails', 0, 'DWord')
        , @("$CurrentVersion\CrossDeviceResume\Configuration", 'IsResumeAllowed', 0, 'DWord')
    )
    if ($build -ge 22631) { $settings += , @("$advanced\TaskbarDeveloperSettings", 'TaskbarEndTask', 1, 'DWord') }
    if ((Get-PcKind -CheckBattery) -eq 'Desktop') { Set-Reg "$HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers" 'HwSchMode' 2 }
} else {
    if ($build -ge 18362) { $settings += , @($gpu, 'DirectXUserGlobalSettings', 'VRROptimizeEnable=0;', 'String') }
    $settings += @(
        , @('Software\Microsoft\TabletTip\1.7', 'TipbandDesiredVisibility', 0, 'DWord')
        , @("$advanced\People", 'PeopleBand', 0, 'DWord')
        , @("$CurrentVersion\Policies\Explorer", 'HideSCAMeetNow', 1, 'DWord')
    )
    Set-Reg "$HKLM\$CurrentVersion\Policies\Explorer" 'HideSCAMeetNow' 1
    # The 3D Objects folder in This PC.
    'Software', 'Software\WOW6432Node' | ForEach-Object {
        Remove-RegKey "$HKLM\$_\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{0DB7E03F-FC29-4DC6-9020-FF41B59E513A}"
    }
}

foreach ($user in Get-UserHive) {
    foreach ($s in $settings) { Set-Reg "$user\$($s[0])" $s[1] $s[2] $s[3] }
}

# Windows Server: no Server Manager at sign-in, no MSDTC, no Azure Arc setup icon.
if ((Get-CimInstance Win32_OperatingSystem).ProductType -ne 1) {
    Set-Reg "$HKLM\Software\Policies\Microsoft\Windows\Server\InitialConfigurationTasks" 'DoNotOpenAtLogon' 1
    [void](Disable-ScheduledTask -TaskPath '\Microsoft\Windows\Server Manager\' -TaskName 'ServerManager')
    Stop-Service MSDTC -Force
    Set-Service MSDTC -StartupType Disabled

    $arc = "$env:SystemRoot\AzureArcSetup\Systray"
    $remover = Get-ChildItem $arc -Recurse -Include '*uninstall*.exe', '*remove*.exe' | Select-Object -First 1
    if ($remover) { Start-Process $remover.FullName '/quiet /norestart' -Wait }
    Remove-RegValue "$HKLM\$CurrentVersion\Run" 'AzureArcSetup'
    Remove-Item -LiteralPath $arc -Recurse -Force
    Get-ScheduledTask -TaskName '*Azure*Arc*' | Unregister-ScheduledTask -Confirm:$false
}

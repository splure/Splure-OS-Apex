# Windows 11: forget the current Start pins, so Start loads the Splure OS layout.
. "$PSScriptRoot\ApexCommon.ps1"
$package = "$env:LOCALAPPDATA\Packages\Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy\LocalState"
foreach ($user in Get-UserHive) { Remove-RegKey "$user\$CurrentVersion\CloudStore\Store\Cache\DefaultAccount" }
Get-Process StartMenuExperienceHost | Stop-Process -Force
'start.bin', 'start2.bin' | ForEach-Object { Remove-Item -LiteralPath "$package\$_" -Force }

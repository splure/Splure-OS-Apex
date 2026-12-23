# Clears what Windows Subsystem for Linux leaves behind after its features are turned off.
. "$PSScriptRoot\ApexCommon.ps1"
$store = "$HKLM\$CurrentVersion\Appx\AppxAllUserStore"
$repository = "Local Settings\$CurrentVersion\AppModel\Repository\Packages"
$lists = @("$store\Applications", "$store\Config", "$store\Staged", "$HKLM\Software\Classes\$repository")
$lists += Get-UserHive | ForEach-Object { "$_\Software\Classes\$repository" }
$lists | ForEach-Object { Get-ChildItem "Registry::$_" } | Where-Object { $_.PSChildName -like '*WindowsSubsystemForLinux*' } | ForEach-Object { Remove-RegKey $_.Name }

$menus = @("$env:ProgramData\Microsoft\Windows\Start Menu\Programs", "$env:SystemDrive\Users\*\AppData\Roaming\Microsoft\Windows\Start Menu\Programs")
Remove-Item -LiteralPath "$($menus[0])\WSL" -Recurse -Force
foreach ($menu in $menus) { Remove-Item "$menu\*Linux*", "$menu\*WSL*" -Recurse -Force }
'wsl', 'wslconfig', 'wslg', 'wslhost' | ForEach-Object { Remove-Item -LiteralPath "$env:SystemRoot\System32\$_.exe" -Force }

# The Linux entry in File Explorer's sidebar.
$linux = "$HKLM\$CurrentVersion\Explorer\Desktop\NameSpace\{B2B4A4D1-2754-4140-A2EB-9A76D9D7CDC6}"
if ((Get-Reg $linux '') -eq 'Linux') { Remove-RegKey $linux }

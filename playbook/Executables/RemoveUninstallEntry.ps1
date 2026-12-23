# Removes leftover entries from the installed apps list by display name (regular expression).
param([Parameter(Mandatory)][string]$Name)
. "$PSScriptRoot\ApexCommon.ps1"
'Software', 'Software\WOW6432Node' |
    ForEach-Object { Get-ChildItem "Registry::$HKLM\$_\Microsoft\Windows\CurrentVersion\Uninstall" } |
    Where-Object { $_.GetValue('DisplayName') -match $Name } |
    ForEach-Object { Remove-RegKey $_.Name }

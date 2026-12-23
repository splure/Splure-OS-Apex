# Windows 10: empty Start layout for this user and for new users.
. "$PSScriptRoot\ApexCommon.ps1"
if ((Get-WindowsBuild) -ge 22000) { return }

function Restart-Shell {
    # Windows starts the shell again by itself; only help when it doesn't.
    Stop-Process -Name explorer -Force
    for ($i = 0; $i -lt 10 -and -not (Get-Process explorer); $i++) { Start-Sleep -Milliseconds 500 }
    if (-not (Get-Process explorer)) { Start-Process explorer.exe }
}

$empty = "$PSScriptRoot\LayoutModification.xml"
$mine = "$env:LOCALAPPDATA\Microsoft\Windows\Shell"
$newUsers = "$env:SystemDrive\Users\Default\AppData\Local\Microsoft\Windows\Shell"
foreach ($folder in $mine, $newUsers) {
    [void][IO.Directory]::CreateDirectory($folder)
    Copy-Item -LiteralPath $empty -Destination "$folder\LayoutModification.xml" -Force
}
Remove-Item -LiteralPath "$newUsers\DefaultLayouts.xml" -Force
Remove-Item "$mine\*.bin" -Force
Import-StartLayout -LayoutPath $empty -MountPath "$env:SystemDrive\"

$users = @(Get-UserHive)
foreach ($user in $users) {
    Get-ChildItem "Registry::$user\$CurrentVersion\CloudStore\Store\Cache\DefaultAccount" |
        Where-Object { $_.PSChildName -match 'start\.tilegrid\$windows\.data\.(primary|curated)tilecollection' } |
        Remove-Item -Recurse -Force
}

# Locking the layout for a moment makes Start load it; unlocking lets people pin things again.
$policy = 'Software\Policies\Microsoft\Windows\Explorer'
foreach ($user in $users) {
    Set-Reg "$user\$policy" 'StartLayoutFile' "$mine\LayoutModification.xml" ExpandString
    Set-Reg "$user\$policy" 'LockedStartLayout' 1
}
Restart-Shell
Start-Sleep -Seconds 3
foreach ($user in $users) { Set-Reg "$user\$policy" 'LockedStartLayout' 0 }
Restart-Shell

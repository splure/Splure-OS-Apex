# Uninstalls OneDrive for everyone on this PC and clears what it leaves behind.
# A user's OneDrive folder is only deleted when it is empty.
. "$PSScriptRoot\ApexCommon.ps1"
$sidebar = '{018D5C66-4533-4307-9B53-224DE2ED1FE6}'
$programFiles = @($env:ProgramFiles, ${env:ProgramFiles(x86)} | Where-Object { $_ })
$accounts = Get-ChildItem "$env:SystemDrive\Users" -Directory -Force | Where-Object { -not ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) }

function Hide-Sidebar([string]$Hive) {
    'CLSID', 'WOW6432Node\CLSID' | ForEach-Object { Set-Reg "$Hive\Software\Classes\$_\$sidebar" 'System.IsPinnedToNameSpaceTree' 0 }
    Remove-RegKey "$Hive\$CurrentVersion\Explorer\Desktop\NameSpace\$sidebar"
    'OneDrive', 'OneDriveSetup' | ForEach-Object { Remove-RegValue "$Hive\$CurrentVersion\Run" $_ }
}

function Remove-OneDriveKeys([string]$Parent) {
    Get-ChildItem "Registry::$Parent" | Where-Object { $_.PSChildName -like '*OneDrive*' } | ForEach-Object { Remove-RegKey $_.Name }
}

Stop-Process -Name OneDrive, OneDrive.App, FileCoAuth -Force

# Installed copies first, then the setup files Windows ships with.
$uninstallKeys = 'Software', 'Software\WOW6432Node' | ForEach-Object { "$HKLM\$_\Microsoft\Windows\CurrentVersion\Uninstall\OneDrive" }
foreach ($key in $uninstallKeys) {
    $command = Get-Reg $key 'UninstallString'
    if ($command) { Start-Process cmd.exe "/c `"$command`"" -Wait -WindowStyle Hidden }
}
$folders = @($programFiles | ForEach-Object { "$_\Microsoft OneDrive" }) + "$env:LOCALAPPDATA\Microsoft\OneDrive"
$setups = @(Get-ChildItem $folders -Recurse -Filter OneDriveSetup.exe | ForEach-Object { $_.FullName })
$setups += 'System32', 'SysWOW64' | ForEach-Object { "$env:SystemRoot\$_\OneDriveSetup.exe" }
foreach ($setup in $setups | Where-Object { Test-Path -LiteralPath $_ }) {
    Write-Log "running $setup /uninstall"
    Start-Process $setup '/uninstall' -Wait -WindowStyle Hidden
}

# Files
$folders + "$env:ProgramData\Microsoft OneDrive" | ForEach-Object { Remove-Item -LiteralPath $_ -Recurse -Force }
$startMenus = @("$env:ProgramData\Microsoft\Windows\Start Menu\Programs")
foreach ($account in $accounts) {
    Remove-Item -LiteralPath "$($account.FullName)\AppData\Local\Microsoft\OneDrive" -Recurse -Force
    try { [IO.Directory]::Delete("$($account.FullName)\OneDrive") } catch { }
    $startMenus += "$($account.FullName)\AppData\Roaming\Microsoft\Windows\Start Menu\Programs"
}
$startMenus | ForEach-Object { Remove-Item "$_\OneDrive*.lnk" -Force }

# Machine settings
$uninstallKeys | ForEach-Object { Remove-RegKey $_ }
Remove-OneDriveKeys "$HKLM\$CurrentVersion\Explorer\SyncRootManager"
Get-ScheduledTask -TaskName 'OneDrive Reporting Task*', 'OneDrive Standalone Update Task*' | Unregister-ScheduledTask -Confirm:$false

# Everyone's settings
foreach ($user in Get-UserHive) {
    Hide-Sidebar $user
    "$CurrentVersion\Explorer\BannerStore", "$CurrentVersion\Explorer\AutoplayHandlers\Handlers", "$CurrentVersion\App Paths",
    "$CurrentVersion\Uninstall", 'Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall' | ForEach-Object { Remove-OneDriveKeys "$user\$_" }
    Remove-RegValue "$user\Environment" 'OneDrive'
    'IconStreams', 'PastIconsStream' | ForEach-Object {
        Remove-RegValue "$user\Software\Classes\Local Settings\$CurrentVersion\TrayNotify" $_
    }
}

# New users
reg.exe load HKU\ApexDefault "$env:SystemDrive\Users\Default\NTUSER.DAT" 2>&1 | Out-Null
if ($LASTEXITCODE -eq 0) {
    Hide-Sidebar 'HKEY_USERS\ApexDefault'
    [GC]::Collect()
    [GC]::WaitForPendingFinalizers()
    reg.exe unload HKU\ApexDefault 2>&1 | Out-Null
}

# Uninstalls Microsoft Update Health Tools and clears what it leaves behind.
. "$PSScriptRoot\ApexCommon.ps1"

Get-ChildItem "Registry::$HKLM\$CurrentVersion\Uninstall" |
    Where-Object { $_.PSChildName -like '{*}' -and $_.GetValue('DisplayName') -like '*Update Health Tools*' } |
    ForEach-Object {
        Write-Log "removing $($_.GetValue('DisplayName'))"
        Start-Process msiexec.exe "/x $($_.PSChildName) /qn /norestart" -Wait
    }

"$HKLM\$CurrentVersion\UpdateHealthTools", "$HKLM\$CurrentVersion\rempl", "$HKLM\SOFTWARE\Microsoft\CloudManagedUpdate" |
    ForEach-Object { Remove-RegKey $_ }
Remove-Item -LiteralPath "$env:ProgramFiles\Microsoft Update Health Tools" -Recurse -Force

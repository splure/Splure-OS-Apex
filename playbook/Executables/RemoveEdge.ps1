# Uninstalls Microsoft Edge with its own installer, one part per run. WebView2 and the updater that
# keeps it patched stay installed: Windows and many apps depend on them.
param([Parameter(Mandatory)][ValidateSet('SpoofRegion', 'Browser', 'RestoreRegion')][string]$Action)
. "$PSScriptRoot\ApexCommon.ps1"

$updater = "$HKLM\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate"
$programs = "$HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"
$geo = 'HKEY_USERS\.DEFAULT\Control Panel\International\Geo'
$savedRegion = 'Apex_SavedNation'

function Set-Region([string]$Id) {
    # reg.exe, because Windows protects this key from most programs.
    reg.exe add "$HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Control Panel\DeviceRegion" /v DeviceRegion /t REG_DWORD /d $Id /f | Out-Null
    Set-Reg $geo 'Nation' $Id String
}

function Uninstall-EdgePart([string]$AppId, [string]$Entry) {
    Remove-RegValue "$programs\$Entry" 'NoRemove'
    $state = "$updater\ClientState\$AppId"
    Remove-RegValue $state 'experiment_control_labels'
    $setup = Get-Reg $state 'UninstallString'
    $options = Get-Reg $state 'UninstallArguments'
    if (-not $setup -or -not $options -or -not (Test-Path -LiteralPath $setup)) { return Write-Log "$Entry isn't installed" }

    # The installer only allows removal when the old Edge app's file exists.
    $legacy = "$env:SystemRoot\SystemApps\Microsoft.MicrosoftEdge_8wekyb3d8bbwe"
    [void][IO.Directory]::CreateDirectory($legacy)
    [IO.File]::WriteAllBytes("$legacy\MicrosoftEdge.exe", [byte[]]@())

    # It also refuses while the "windir" variable is set, so start it without that one.
    $start = New-Object Diagnostics.ProcessStartInfo $setup, "$options --force-uninstall --delete-profile"
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.EnvironmentVariables.Remove('windir')
    $run = [Diagnostics.Process]::Start($start)
    $run.WaitForExit()
    Write-Log "$Entry uninstaller ended with $($run.ExitCode)"
}

switch ($Action) {
    'SpoofRegion' {
        $current = Get-Reg $geo 'Nation'
        if ($null -ne $current) { Set-Reg $geo $savedRegion $current String }
        Set-Region 244
    }
    'RestoreRegion' {
        $saved = Get-Reg $geo $savedRegion
        Set-Region $(if ($saved) { $saved } else { 244 })
        Remove-RegValue $geo $savedRegion
    }
    'Browser' {
        Set-Reg "$HKLM\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdateDev" 'AllowUninstall' 1
        Uninstall-EdgePart '{56EB18F8-B008-4CBD-B6D2-8C97FE7E9062}' 'Microsoft Edge'
        "$env:ProgramData\Microsoft\Windows\Start Menu\Programs", "$env:PUBLIC\Desktop", "$env:USERPROFILE\Desktop" |
            ForEach-Object { Remove-Item -LiteralPath "$_\Microsoft Edge.lnk" -Force }
    }
}

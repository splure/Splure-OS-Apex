# Helpers shared by the Splure OS Apex scripts. Dot-source it: . "$PSScriptRoot\ApexCommon.ps1"
# The scripts run as TrustedInstaller, where HKCU belongs to SYSTEM, so per-user settings go
# through Get-UserHive instead.
$ErrorActionPreference = 'SilentlyContinue'
$WarningPreference = 'SilentlyContinue'
$ProgressPreference = 'SilentlyContinue'

$HKLM = 'HKEY_LOCAL_MACHINE'
$CurrentVersion = 'Software\Microsoft\Windows\CurrentVersion'

function Write-Log([string]$Text) {
    $folder = "$env:ProgramData\SplureOSApex"
    [void][IO.Directory]::CreateDirectory($folder)
    $source = if ($MyInvocation.ScriptName) { Split-Path $MyInvocation.ScriptName -Leaf } else { 'setup' }
    Add-Content -LiteralPath "$folder\scripts.log" -Value "$(Get-Date -Format s) [$source] $Text" -Encoding UTF8
}

# Writes one value and creates the key when needed. An empty name is the key's default value.
function Set-Reg([string]$Key, [string]$Name, $Value, [string]$Kind = 'DWord') {
    try { [Microsoft.Win32.Registry]::SetValue($Key, $Name, $Value, [Microsoft.Win32.RegistryValueKind]$Kind) }
    catch { Write-Log "could not set $Key\$Name" }
}

function Get-Reg([string]$Key, [string]$Name) { [Microsoft.Win32.Registry]::GetValue($Key, $Name, $null) }

function Remove-RegKey([string]$Key) { Remove-Item -LiteralPath "Registry::$Key" -Recurse -Force }

function Remove-RegValue([string]$Key, [string]$Name) { Remove-ItemProperty -LiteralPath "Registry::$Key" -Name $Name -Force }

# Registry roots of the people signed in on this PC.
function Get-UserHive {
    [Microsoft.Win32.Registry]::Users.GetSubKeyNames() | Where-Object { $_ -match '^S-1-5-21-[\d-]+$' } | ForEach-Object { "HKEY_USERS\$_" }
}

function Get-WindowsBuild { [Environment]::OSVersion.Version.Build }

# 'Desktop', 'Laptop' or 'Unknown'. SMBIOS chassis types up to 7 are towers and desktops.
function Get-PcKind([switch]$CheckBattery) {
    $types = @(Get-CimInstance Win32_SystemEnclosure | ForEach-Object { $_.ChassisTypes } | Where-Object { $_ })
    if (-not $types) { return 'Unknown' }
    # Power platform role 2 is "mobile", for laptops that report an odd case type.
    $mobile = $CheckBattery -and ((Get-CimInstance Win32_Battery) -or (Get-CimInstance Win32_ComputerSystem).PCSystemType -eq 2)
    if ($mobile -or ($types | Where-Object { $_ -gt 7 })) { 'Laptop' } else { 'Desktop' }
}

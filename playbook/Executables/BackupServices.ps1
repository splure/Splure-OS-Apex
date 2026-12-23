# Saves every service's startup type to a .reg file that can be opened to restore it.
# With -Once an existing backup is kept as it is, and the file is hidden and read-only.
param([Parameter(Mandatory)][string]$File, [switch]$Once)
. "$PSScriptRoot\ApexCommon.ps1"
if (-not $Once -or -not (Test-Path -LiteralPath $File)) {
    [void][IO.Directory]::CreateDirectory((Split-Path $File))
    $services = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey('SYSTEM\CurrentControlSet\Services')
    $lines = foreach ($name in $services.GetSubKeyNames()) {
        $start = Get-Reg "$($services.Name)\$name" 'Start'
        if ($start -in 0..4) { "[$($services.Name)\$name]", "`"Start`"=dword:0000000$start", '' }
    }
    [IO.File]::WriteAllLines($File, [string[]](@('Windows Registry Editor Version 5.00', '') + $lines))
}
if ($Once) { [IO.File]::SetAttributes($File, 'ReadOnly, Hidden') }

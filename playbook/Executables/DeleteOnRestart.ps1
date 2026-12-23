# Deletes files and folders during the next restart, for ones that are in use or protected now.
param([Parameter(Mandatory)][string[]]$Path)
. "$PSScriptRoot\ApexCommon.ps1"
$api = Add-Type -Name FileApi -Namespace Apex -PassThru -MemberDefinition @'
[DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
public static extern bool MoveFileEx(string from, string to, int flags);
'@
$atRestart = 4
$count = 0
foreach ($item in Get-Item $Path -Force) {
    $all = @($item.FullName)
    if ($item.PSIsContainer) { $all += @(Get-ChildItem -LiteralPath $item.FullName -Recurse -Force | ForEach-Object { $_.FullName }) }
    # A folder has to be empty before Windows can delete it, so queue its contents first.
    [array]::Reverse($all)
    foreach ($entry in $all) { if ($api::MoveFileEx("\\?\$entry", [NullString]::Value, $atRestart)) { $count++ } }
}
Write-Log "$count items queued"

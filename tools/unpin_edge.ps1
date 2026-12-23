$ErrorActionPreference = 'SilentlyContinue'
$edge = 'Microsoft Edge( \(\d+\))?\.lnk|Microsoft\.MicrosoftEdge|\\Edge\\Application\\msedge\.exe'
function Test-EdgeBytes([byte[]]$b) {
  $odd = if ($b.Length -gt 1) { [Text.Encoding]::Unicode.GetString($b, 1, $b.Length - 1) } else { '' }
  ([Text.Encoding]::GetEncoding(28591).GetString($b) -match $edge) -or ([Text.Encoding]::Unicode.GetString($b) -match $edge) -or ($odd -match $edge)
}
# Taskband values are a run of [marker byte 0 (Favorites only)] [length] [data] entries; Favorites ends with 0xFF.
# Returns the entries, or nothing when the value doesn't look exactly like that.
function Read-Pins([byte[]]$b, [bool]$marked) {
  $list = New-Object System.Collections.ArrayList
  $end = if ($marked) { $b.Length - 1 } else { $b.Length }
  if ($marked -and ($b.Length -lt 1 -or $b[$end] -ne 255)) { return }
  $i = 0
  while ($i -lt $end) {
    $head = if ($marked) { 5 } else { 4 }
    if ($i + $head -gt $end -or ($marked -and $b[$i] -ne 0)) { return }
    $n = [BitConverter]::ToInt32($b, $i + $head - 4)
    if ($n -le 0 -or $n -gt $end - $i - $head) { return }
    $e = New-Object byte[] ($head + $n)
    [Array]::Copy($b, $i, $e, 0, $e.Length)
    [void]$list.Add($e)
    $i += $e.Length
  }
  , $list
}
function Join-Pins($pins, [bool]$marked) {
  $m = New-Object IO.MemoryStream
  foreach ($e in $pins) { $m.Write($e, 0, $e.Length) }
  if ($marked) { $m.WriteByte(255) }
  , $m.ToArray()
}
function Remove-EdgePins([byte[]]$fav, [byte[]]$res) {
  $pins = Read-Pins $fav $true
  if ($null -eq $pins) { return }
  $keep = @(0..($pins.Count - 1) | Where-Object { $pins.Count -and -not (Test-EdgeBytes $pins[$_]) })
  if ($keep.Count -eq $pins.Count) { return }
  $links = if ($res) { Read-Pins $res $false }
  $newRes = $null
  if ($links -and $links.Count -eq $pins.Count) { $newRes = Join-Pins @($keep | ForEach-Object { , $links[$_] }) $false }
  @{ Fav = (Join-Pins @($keep | ForEach-Object { , $pins[$_] }) $true); Res = $newRes }
}
$shell = New-Object -ComObject WScript.Shell
function Remove-EdgeLinks([string]$dir, [bool]$deep) {
  if (-not $dir -or -not (Test-Path -LiteralPath $dir)) { return }
  Get-ChildItem -LiteralPath $dir -Filter '*.lnk' -Force -Recurse:$deep | ForEach-Object {
    $target = if ($shell) { $shell.CreateShortcut($_.FullName).TargetPath }
    if ($_.Name -match '^Microsoft Edge( \(\d+\))?\.lnk$' -or $target -like '*\Edge\Application\msedge.exe') { Remove-Item -LiteralPath $_.FullName -Force }
  }
}
Remove-EdgeLinks "$env:PUBLIC\Desktop" $false
Remove-EdgeLinks "$env:ProgramData\Microsoft\Windows\Start Menu\Programs" $true
$profiles = @("$env:SystemDrive\Users\Default")
$profiles += Get-ChildItem 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList' | Where-Object { $_.PSChildName -match '^S-1-(5-21|12-1)-' } | ForEach-Object { $_.GetValue('ProfileImagePath') }
foreach ($p in $profiles) {
  if (-not $p) { continue }
  Remove-EdgeLinks "$p\Desktop" $false
  Remove-EdgeLinks "$p\AppData\Roaming\Microsoft\Internet Explorer\Quick Launch" $true
  Remove-EdgeLinks "$p\AppData\Roaming\Microsoft\Windows\Start Menu\Programs" $true
}
foreach ($h in Get-ChildItem 'Registry::HKEY_USERS' | Where-Object { $_.PSChildName -match '^S-1-(5-21|12-1)-[\d-]+$' }) {
  $base = "Registry::HKEY_USERS\$($h.PSChildName)\Software\Microsoft\Windows\CurrentVersion\Explorer"
  Remove-EdgeLinks (Get-ItemProperty "$base\Shell Folders").Desktop $false
  $band = Get-ItemProperty "$base\Taskband"
  if (-not $band.Favorites) { continue }
  $new = Remove-EdgePins $band.Favorites $band.FavoritesResolve
  if (-not $new) { continue }
  Set-ItemProperty "$base\Taskband" -Name Favorites -Value ([byte[]]$new.Fav) -Type Binary
  if ($null -ne $new.Res) { Set-ItemProperty "$base\Taskband" -Name FavoritesResolve -Value ([byte[]]$new.Res) -Type Binary }
  else { Remove-ItemProperty "$base\Taskband" -Name FavoritesResolve }
}
exit 0

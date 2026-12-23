# Right-click Start menu: Windows PowerShell and Command Prompt instead of Windows Terminal.
. "$PSScriptRoot\ApexCommon.ps1"
$shell = New-Object -ComObject WScript.Shell
$entries = [ordered]@{
    '01'  = 'Windows PowerShell', 'System32\WindowsPowerShell\v1.0\powershell.exe'
    '02'  = 'Command Prompt', 'System32\cmd.exe'
}
foreach ($group in Get-Item "$env:SystemDrive\Users\*\AppData\Local\Microsoft\Windows\WinX\Group3" -Force) {
    Remove-Item "$($group.FullName)\*Terminal*" -Force
    foreach ($number in $entries.Keys) {
        $title, $program = $entries[$number]
        foreach ($asAdmin in $false, $true) {
            $file = "$($group.FullName)\$number$(if ($asAdmin) { 'b' }) - $title.lnk"
            $link = $shell.CreateShortcut($file)
            $link.TargetPath = "$env:SystemRoot\$program"
            $link.Save()
            if ($asAdmin) {
                # "Run as administrator" is bit 13 of the LinkFlags field, which starts at byte 20.
                $stream = [IO.File]::Open($file, 'Open', 'ReadWrite')
                $stream.Position = 21
                $flags = $stream.ReadByte() -bor 0x20
                $stream.Position = 21
                $stream.WriteByte($flags)
                $stream.Close()
            }
        }
    }
}

param(
    [string]$Color = '0 0 0'
)

$rgb = $Color -split '\s+' | ForEach-Object { [int]$_ }
if ($rgb.Count -ne 3) { $rgb = @(0, 0, 0); $Color = '0 0 0' }

Get-ChildItem -Path 'Registry::HKU' | Where-Object { $_.PSChildName -match '^S-1-5-21-[\d-]+$' -or $_.PSChildName -eq '.DEFAULT' } | ForEach-Object {
    $h = $_.Name
    [Microsoft.Win32.Registry]::SetValue("$h\Control Panel\Desktop", 'WallPaper', '', [Microsoft.Win32.RegistryValueKind]::String)
    [Microsoft.Win32.Registry]::SetValue("$h\Control Panel\Colors", 'Background', $Color, [Microsoft.Win32.RegistryValueKind]::String)
    [Microsoft.Win32.Registry]::SetValue("$h\Software\Microsoft\Windows\CurrentVersion\Explorer\Wallpapers", 'BackgroundType', 1, [Microsoft.Win32.RegistryValueKind]::DWord)
}

if (-not ([System.Management.Automation.PSTypeName]'SplureLite.Wallpaper').Type) {
    Add-Type @"
using System;
using System.Runtime.InteropServices;
namespace SplureLite {
    public static class Wallpaper {
        [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        static extern bool SystemParametersInfo(uint uiAction, uint uiParam, string pvParam, uint fWinIni);
        [DllImport("user32.dll", SetLastError = true)]
        static extern bool SetSysColors(int cElements, int[] lpaElements, int[] lpaRgbValues);
        public static void Apply(int r, int g, int b) {
            SetSysColors(1, new int[] { 1 }, new int[] { r | (g << 8) | (b << 16) }); // COLOR_DESKTOP
            SystemParametersInfo(0x0014, 0, "", 0x01 | 0x02);                         // SPI_SETDESKWALLPAPER = none
        }
    }
}
"@
}
[SplureLite.Wallpaper]::Apply($rgb[0], $rgb[1], $rgb[2])

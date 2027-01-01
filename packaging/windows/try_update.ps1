# Installs a published version the way a player would, presses "Install" in its update dialog and checks what runs after
param([string]$From, [string]$To)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Mouse {
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, UIntPtr e);
}
'@
New-Item -ItemType Directory -Force trial, old, new | Out-Null
$env:FREYA_RENDERER = 'software'
$at = 'https://github.com/KealXD/smth-idk/releases/download'
Invoke-WebRequest "$at/v$From/Brthrhd-Reincarnated-Windows-Setup.exe" -OutFile old\setup.exe
Invoke-WebRequest "$at/v$From/Brthrhd-Reincarnated-Windows-Portable.zip" -OutFile old\portable.zip
Invoke-WebRequest "$at/v$To/Brthrhd-Reincarnated-Windows-Portable.zip" -OutFile new\portable.zip
Expand-Archive new\portable.zip new
$wanted = (Get-FileHash new\Brthrhd-Reincarnated\brthrhd-reincarnated.exe).Hash

function Get-Screen {
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $image = New-Object System.Drawing.Bitmap $b.Width, $b.Height
    [System.Drawing.Graphics]::FromImage($image).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
    $image
}

# the right end of the lowest purple button in a part of the screen
function Find-Button($image, $left, $top, $right, $bottom) {
    $xs = @(); $ys = @()
    for ($y = [int]($image.Height * $top); $y -lt $image.Height * $bottom; $y += 3) {
        for ($x = [int]($image.Width * $left); $x -lt $image.Width * $right; $x += 3) {
            $c = $image.GetPixel($x, $y)
            if ([Math]::Abs($c.R - 139) -lt 6 -and [Math]::Abs($c.G - 92) -lt 6 -and [Math]::Abs($c.B - 246) -lt 6) { $xs += $x; $ys += $y }
        }
    }
    if ($xs.Count -lt 40) { return $null }
    , @([int](($xs | Measure-Object -Maximum).Maximum - 16), [int](($ys | Measure-Object -Maximum).Maximum - 12))
}

function Push-Button($button) {
    [Mouse]::SetCursorPos($button[0], $button[1]) | Out-Null; Start-Sleep -Milliseconds 400
    [Mouse]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 80
    [Mouse]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 300
    [Mouse]::SetCursorPos(8, 300) | Out-Null   # a button under the mouse has another colour
}

function Test-Update($name, $exe, $pages) {
    Write-Host "--- $name"
    $p = Start-Process -FilePath $exe -PassThru
    Start-Sleep 6
    # a fresh installed copy first asks where its data goes
    for ($page = 1; $page -le $pages; $page++) {
        $next = Find-Button (Get-Screen) 0.7 0.8 1 0.93
        if (-not $next) { throw "${name}: no Next on page $page" }
        Push-Button $next; Start-Sleep 2
        (Get-Screen).Save("$PWD\trial\$name-0-page-$page.png")
    }
    $button = $null
    foreach ($i in 1..30) {
        Start-Sleep 2
        $shot = Get-Screen
        # everything outside the dialog is dimmed, Next too
        $button = if (-not (Find-Button $shot 0.7 0.8 1 0.93)) { Find-Button $shot 0.3 0.3 0.8 0.75 }
        if ($button) { break }
    }
    $shot.Save("$PWD\trial\$name-1-offer.png")
    if (-not $button) { throw "${name}: no update was offered" }
    Write-Host "offered after $(2 * $i) s, pressing $button"
    Push-Button $button
    foreach ($i in 1..60) {
        Start-Sleep 2
        if ($i % 4 -eq 1 -and $i -lt 30) { (Get-Screen).Save("$PWD\trial\$name-2-after-$(2 * $i)s.png") }
        $now = Get-Process brthrhd-reincarnated -ErrorAction SilentlyContinue | Where-Object Id -ne $p.Id
        if ($now -and (Get-FileHash $exe).Hash -eq $wanted) { break }
    }
    Start-Sleep 15
    (Get-Screen).Save("$PWD\trial\$name-3-end.png")
    $now = Get-Process brthrhd-reincarnated -ErrorAction SilentlyContinue
    Write-Host "running: $(($now | ForEach-Object { "$($_.Id) '$($_.MainWindowTitle)' $($_.Path)" }) -join '; ') (was $($p.Id))"
    Get-ChildItem (Split-Path $exe) | ForEach-Object { Write-Host "  $($_.Name)" }
    Get-Process *setup*, *Brthrhd* -ErrorAction SilentlyContinue | ForEach-Object { Write-Host "  process $($_.Name)" }
    $ok = (Get-FileHash $exe).Hash -eq $wanted
    $now | Stop-Process -Force
    if (-not $ok) { throw "${name}: the program is still the old one" }
    if (@($now).Count -ne 1 -or $now.Id -eq $p.Id) { throw "${name}: the new version didn't start" }
    Write-Host "${name}: updated and started again"
}

$failed = @()
try {
    Start-Process -FilePath (Resolve-Path old\setup.exe) -ArgumentList '/S' -Wait
    $there = Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*' | Where-Object DisplayName -like 'Brthrhd*'
    Write-Host "installed: $($there.DisplayVersion)"
    Test-Update 'installed' "$($there.InstallLocation.Trim('"'))\brthrhd-reincarnated.exe" 2
    $there = Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*' | Where-Object DisplayName -like 'Brthrhd*'
    Write-Host "installed: $($there.DisplayVersion)"
} catch { Write-Host $_; $failed += "$_" }
Copy-Item -Recurse "$env:APPDATA\KealXD\Brthrhd-Reincarnated\logs" trial\installed-logs -ErrorAction SilentlyContinue
Get-Process brthrhd* -ErrorAction SilentlyContinue | Stop-Process -Force
try {
    Expand-Archive old\portable.zip portable
    Test-Update 'portable' "$PWD\portable\Brthrhd-Reincarnated\brthrhd-reincarnated.exe" 0
} catch { Write-Host $_; $failed += "$_" }
Copy-Item -Recurse "portable\Brthrhd-Reincarnated\data\logs" trial\portable-logs -ErrorAction SilentlyContinue
if ($failed) { throw ($failed -join "`n") }

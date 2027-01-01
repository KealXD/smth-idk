# Installs and starts both Windows packages, the way a player would, and fails if that doesn't work. Screenshots and
# logs go to "trial".
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
New-Item -ItemType Directory -Force trial | Out-Null
$env:FREYA_RENDERER = 'software'   # no graphics card here

function Save-Screen($name) {
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $image = New-Object System.Drawing.Bitmap $b.Width, $b.Height
    [System.Drawing.Graphics]::FromImage($image).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
    $image.Save("$PWD\trial\$name.png")
}

function Test-Launcher($name, $exe, $data) {
    $p = Start-Process -FilePath $exe -PassThru
    Start-Sleep 25
    Save-Screen $name
    $p.Refresh()
    if ($p.HasExited) { throw "${name}: the launcher closed by itself (exit code $($p.ExitCode))" }
    $window = $p.MainWindowTitle
    Write-Host "${name}: runs, window '$window'"
    Stop-Process -Id $p.Id -Force
    Start-Sleep 2
    if (-not (Test-Path $data)) { throw "${name}: no data in $data" }
    Get-ChildItem $data | ForEach-Object { Write-Host "  $($_.Name)" }
    Copy-Item -Recurse "$data\logs" "trial\$name-logs" -ErrorAction SilentlyContinue
    if (-not $window) { throw "${name}: no window" }
}

Start-Process -FilePath (Resolve-Path out\Brthrhd-Reincarnated-Windows-Setup.exe) -ArgumentList '/S' -Wait
$there = (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*' |
    Where-Object DisplayName -like 'Brthrhd*')
$there | Format-List DisplayName, DisplayVersion, Publisher, InstallLocation, UninstallString | Out-String | Write-Host
$folder = $there.InstallLocation.Trim('"')
Get-ChildItem -Recurse $folder | ForEach-Object { Write-Host "  $($_.FullName)" }
foreach ($dll in Get-ChildItem target\crt\*.dll) {
    if (-not (Test-Path "$folder\$($dll.Name)")) { throw "$($dll.Name) isn't beside the program" }
}
Test-Launcher 'installed' "$folder\brthrhd-reincarnated.exe" "$env:APPDATA\KealXD\Brthrhd-Reincarnated"
Write-Host (Get-ItemProperty 'HKCU:\Software\Classes\brthrhd\shell\open\command' -ErrorAction SilentlyContinue).'(default)'

Expand-Archive out\Brthrhd-Reincarnated-Windows-Portable.zip portable
Test-Launcher 'portable' "$PWD\portable\Brthrhd-Reincarnated\brthrhd-reincarnated.exe" "$PWD\portable\Brthrhd-Reincarnated\data"

Start-Process -FilePath "$folder\uninstall.exe" -ArgumentList '/S' -Wait
Start-Sleep 5
if (Test-Path "$folder\brthrhd-reincarnated.exe") { throw "the uninstaller left the program behind" }
Write-Host 'Everything worked.'

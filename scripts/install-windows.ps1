# Copy txtPromto into your user folder and add Desktop and Start menu shortcuts.
# Run from the unzipped folder:
#   powershell -ExecutionPolicy Bypass -File install.ps1
$ErrorActionPreference = 'Stop'
$app = Join-Path $env:LOCALAPPDATA 'Programs\txtPromto'
New-Item -ItemType Directory -Force $app | Out-Null
foreach ($name in 'txtPromto.exe', 'pdfium.dll', 'pdfium-LICENSE') {
    Copy-Item (Join-Path $PSScriptRoot $name) $app -Force
}
$exe = Join-Path $app 'txtPromto.exe'
$shell = New-Object -ComObject WScript.Shell
foreach ($place in 'Desktop', 'Programs') {
    $link = $shell.CreateShortcut((Join-Path ([Environment]::GetFolderPath($place)) 'txtPromto.lnk'))
    $link.TargetPath = $exe
    $link.WorkingDirectory = $app
    $link.Save()
}
Write-Host 'Installed. Open txtPromto from the desktop or the Start menu.'

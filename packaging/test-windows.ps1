# Install the app as a person would, let it update itself, and remove it.
# For a build machine: it replaces a txtPromto that is already installed.
param([string]$Shots = 'shots')
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)
New-Item -ItemType Directory -Force $Shots | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing

$app = "$env:LOCALAPPDATA\Programs\txtPromto"
$exe = "$app\txtPromto.exe"
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\txtPromto'
$setup = 'dist\txtPromto-Setup-x64.exe'
$links = "$([Environment]::GetFolderPath('Desktop'))\txtPromto.lnk", "$([Environment]::GetFolderPath('Programs'))\txtPromto.lnk"

function Shot($name) {
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $image = New-Object System.Drawing.Bitmap $b.Width, $b.Height
    [System.Drawing.Graphics]::FromImage($image).CopyFromScreen(0, 0, 0, 0, $b.Size)
    $image.Save((Join-Path (Resolve-Path $Shots) "$name.png"))
}
function Check($what, [scriptblock]$ok, $seconds = 60) {
    for ($i = 0; $i -lt $seconds * 2; $i++) {
        if (& $ok) { Write-Host "ok    $what"; return }
        Start-Sleep -Milliseconds 500
    }
    Shot 'failed'
    throw "FAILED $what"
}
function Version { (Get-ItemProperty $key -ErrorAction SilentlyContinue).DisplayVersion }
function Window { Get-Process txtPromto -ErrorAction SilentlyContinue | Where-Object MainWindowTitle -like '*txtPromto*' }

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"')[0].Matches.Groups[1].Value

# A release to update to: the same program, called 9.0.0.
$site = Join-Path $env:TEMP 'txtpromto-releases'
Remove-Item -Recurse -Force $site -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$site\latest\download", "$site\download\v9.0.0" | Out-Null
& "$PSScriptRoot\windows.ps1" -Version 9.0.0 -Out 'target\next\txtPromto-Setup-x64.exe'
$next = 'target\next\txtPromto-Setup-x64.exe'
Copy-Item $next "$site\download\v9.0.0\"
@{ version = '9.0.0'; files = @{ 'txtPromto-Setup-x64.exe' = @{
    size = (Get-Item $next).Length; sha256 = (Get-FileHash $next).Hash.ToLower() } } } |
    ConvertTo-Json -Depth 4 | Set-Content -Encoding ascii "$site\latest\download\latest.json"
$server = Start-Process python -ArgumentList '-m', 'http.server', '8765', '--bind', '127.0.0.1', '--directory', $site -PassThru -WindowStyle Hidden
$env:TXTPROMTO_RELEASES = 'http://127.0.0.1:8765'

# The app follows the releases here, also when it is a development build.
New-Item -ItemType Directory -Force "$env:LOCALAPPDATA\txtpromto" | Out-Null
Set-Content -Encoding ascii "$env:LOCALAPPDATA\txtpromto\settings.json" '{"development_builds": false}'

try {
    # Two clicks on the downloaded file, and nothing else.
    Start-Process $setup
    Check 'the installer opens the app without a question' { Window }
    Check 'it is in the list of installed apps' { (Version) -eq $version }
    Check 'it has shortcuts' { -not ($links | Where-Object { -not (Test-Path $_) }) }
    Start-Sleep 3
    Shot 'installed'

    Check 'the app downloads the new version' { Test-Path "$env:LOCALAPPDATA\txtpromto\updates\9.0.0-txtPromto-Setup-x64.exe" }
    Start-Sleep 3
    Shot 'update-ready'
    Remove-Item $links[0]
    (Window).CloseMainWindow() | Out-Null
    Check 'closing the app installs it' { (Version) -eq '9.0.0' }
    Check 'and does not open it again' { -not (Get-Process txtPromto, *Setup* -ErrorAction SilentlyContinue) }
    Check 'a removed shortcut stays removed' { -not (Test-Path $links[0]) }

    # As "Restart to Update" does it: the installer waits for the app to go.
    $env:TXTPROMTO_RELEASES = 'http://127.0.0.1:1'
    Start-Process $exe
    Check 'the new version opens' { Window }
    $old = (Window).Id
    $setting = Start-Process $setup -ArgumentList '/S', '/UPDATE', '/RESTART' -PassThru
    Start-Sleep 3
    if ($setting.HasExited -or -not (Get-Process -Id $old)) { throw 'FAILED the installer did not wait' }
    (Window).CloseMainWindow() | Out-Null
    Check 'an update opens the app again' { (Window) -and (Window).Id -ne $old -and (Version) -eq $version }

    # A person running the installer over an open app.
    $old = (Window).Id
    Start-Process $setup
    Check 'the installer closes an open app and opens the new one' { (Window) -and (Window).Id -ne $old }

    (Window).CloseMainWindow() | Out-Null
    Check 'it closes' { -not (Get-Process txtPromto -ErrorAction SilentlyContinue) }
    Start-Process "$app\Uninstall.exe" -ArgumentList '/S'
    Check 'uninstalling leaves no program behind' {
        -not (Test-Path $app) -and -not (Test-Path $key) -and -not (Test-Path $links[1])
    }
} finally {
    Stop-Process $server -ErrorAction SilentlyContinue
}

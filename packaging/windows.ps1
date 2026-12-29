# Make the Windows installer in dist/ from a finished build.
# Run "cargo build --release" first. Needs NSIS.
param(
    [string]$Version = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"')[0].Matches.Groups[1].Value,
    [string]$Out = 'dist\txtPromto-Setup-x64.exe'
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
New-Item -ItemType Directory -Force (Join-Path $root (Split-Path $Out)) | Out-Null
$nsis = (Get-Command makensis -ErrorAction SilentlyContinue).Source
if (-not $nsis) { $nsis = "${env:ProgramFiles(x86)}\NSIS\makensis.exe" }
& $nsis /V2 /WX "/DVERSION=$Version" "/DEXE=$root\target\release\txtpromto.exe" "/DOUT=$root\$Out" "$PSScriptRoot\windows.nsi"
if ($LASTEXITCODE) { exit $LASTEXITCODE }
Get-Item (Join-Path $root $Out)

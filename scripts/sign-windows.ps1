# Authenticode-signs one file for the Windows bundles. Tauri calls it for the app, its sidecars
# and the installers (bundle.windows.signCommand, set by release.yml only when the
# WINDOWS_CERTIFICATE secret exists).
#
#   WINDOWS_PFX_PATH              the code-signing certificate (.pfx), written by release.yml
#   WINDOWS_CERTIFICATE_PASSWORD  its password
param([Parameter(Mandatory = $true)][string]$File)
$ErrorActionPreference = 'Stop'

$signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" |
    Sort-Object FullName -Descending | Select-Object -First 1
if (-not $signtool) { throw 'signtool.exe not found (Windows SDK)' }

& $signtool.FullName sign /f $env:WINDOWS_PFX_PATH /p $env:WINDOWS_CERTIFICATE_PASSWORD `
    /fd sha256 /tr http://timestamp.digicert.com /td sha256 /d "Prism Relay" $File
if ($LASTEXITCODE -ne 0) { throw "signtool failed with exit code $LASTEXITCODE" }

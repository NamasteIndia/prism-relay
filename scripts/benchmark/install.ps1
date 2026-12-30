# Installs the download managers the benchmark compares, from where their makers publish them.
# Run it on a throwaway machine (benchmark.yml does): ./install.ps1 -Out C:\managers
param([Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = "Stop"
New-Item $Out -ItemType Directory -Force | Out-Null
$setups = New-Item (Join-Path $Out "setups") -ItemType Directory -Force

function Get-Release([string]$Repo, [string]$Pattern, [string]$Except = "^$") {
  $to = Join-Path $setups ($Repo -replace "/", "-")
  gh release download --repo $Repo --pattern $Pattern --dir $to --clobber
  if ($LASTEXITCODE) { gh release view --repo $Repo --json tagName,assets --jq '.tagName, .assets[].name'; throw "no $Pattern in $Repo" }
  $tag = gh release view --repo $Repo --json tagName --jq .tagName
  $file = @(Get-ChildItem $to | Where-Object Name -notmatch $Except)[0]
  if (-not $file) { gh release view --repo $Repo --json assets --jq ".assets[].name" | Write-Host; throw "no installer for x64" }
  Write-Host "$Repo $tag $($file.Name) $((Get-FileHash $file.FullName).Hash)"
  $file.FullName
}
function Install-Setup([string]$File, [string[]]$Arguments) {
  $p = Start-Process $File -ArgumentList $Arguments -PassThru
  if (-not $p.WaitForExit(180000)) { Write-Host "::warning::$File did not finish"; }
}
function Try-Step([string]$Name, [scriptblock]$Do) {
  Write-Host "--- $Name"
  try { & $Do } catch { Write-Host "::error::$Name was not installed: $_"; $script:missing = $true }
}

Try-Step "Prism Relay" { Install-Setup (Get-Release "NamasteIndia/prism-download-manager" "*_x64-setup.exe") "/S" }
Try-Step "Motrix" { Install-Setup (Get-Release "agalwood/Motrix" "Motrix-Setup-*.exe" "arm64|ia32") "/S" }
Try-Step "AB Download Manager" { Expand-Archive (Get-Release "amir1376/ab-download-manager" "*windows_x64.zip") (Join-Path $Out "abdm") -Force }
Try-Step "Gopeed" { Expand-Archive (Get-Release "GopeedLab/gopeed" "gopeed-web-*-windows-amd64.zip") (Join-Path $Out "gopeed") -Force }
Try-Step "aria2" { Expand-Archive (Get-Release "aria2/aria2" "*win-64bit*.zip") (Join-Path $Out "aria2") -Force }
Try-Step "Free Download Manager" {
  $file = Join-Path $setups "fdm_x64_setup.exe"
  Invoke-WebRequest "https://files2.freedownloadmanager.org/6/latest/fdm_x64_setup.exe" -OutFile $file
  $signature = Get-AuthenticodeSignature $file
  Write-Host "$($signature.Status) $($signature.SignerCertificate.Subject)"
  if ($signature.Status -ne "Valid" -or $signature.SignerCertificate.Subject -notmatch "Softdeluxe") { throw "the installer is not signed by its maker" }
  Install-Setup $file @("/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-")
}
Try-Step "Internet Download Manager" {
  $file = Join-Path $setups "idman.exe"
  Invoke-WebRequest "https://mirror2.internetdownloadmanager.com/idman643build21.exe" -OutFile $file
  $signature = Get-AuthenticodeSignature $file
  Write-Host "$($signature.Status) $($signature.SignerCertificate.Subject)"
  if ($signature.Status -ne "Valid" -or $signature.SignerCertificate.Subject -notmatch "Tonec") { throw "the installer is not signed by its maker" }
  Install-Setup $file "/skipdlgs"
}
exit [int][bool]$missing

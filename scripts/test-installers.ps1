# Installs an earlier release, updates it with the installers just built and uninstalls it again,
# for the setup.exe and the MSI: the update must replace the old copy (one entry in Apps & features,
# the same folder) and leave only "Prism Relay" shortcuts. Run it on a throwaway machine, as
# administrator: it installs and removes the app.
#   ./scripts/test-installers.ps1 -Old <dir with the old release's installers> -New <bundle dir>
param([Parameter(Mandatory)][string]$Old, [Parameter(Mandatory)][string]$New)
$ErrorActionPreference = "Stop"
$failures = 0

function Check([string]$What, [bool]$Ok) {
  if ($Ok) { Write-Host "  ok    $What" } else { Write-Host "::error::$What"; $script:failures++ }
}
function Run([string]$Exe, [string[]]$Arguments) {
  $p = Start-Process $Exe -ArgumentList $Arguments -Wait -PassThru
  if ($p.ExitCode -notin 0, 3010) { throw "$Exe $Arguments ended with $($p.ExitCode)" }
}
function Find-Installer([string]$Dir, [string]$Pattern) {
  $found = @(Get-ChildItem $Dir -Recurse -File -Filter $Pattern)
  if ($found.Count -ne 1) { throw "expected one $Pattern in $Dir, found $($found.Count)" }
  $found[0].FullName
}
function Get-Entries {
  @(Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*", "HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*" -ErrorAction SilentlyContinue |
    Where-Object { $_.PSObject.Properties["DisplayName"] -and $_.DisplayName -in "Prism", "Prism Relay" })
}
function Get-Shortcuts {
  $places = "Desktop", "CommonDesktopDirectory", "Programs", "CommonPrograms" | ForEach-Object { [Environment]::GetFolderPath($_) }
  @(Get-ChildItem $places -Recurse -File -Filter "*Prism*.lnk" -ErrorAction SilentlyContinue | ForEach-Object Name | Sort-Object -Unique)
}
function Get-ShortcutTargets {
  $shell = New-Object -ComObject WScript.Shell
  $places = "Desktop", "CommonDesktopDirectory", "Programs", "CommonPrograms" | ForEach-Object { [Environment]::GetFolderPath($_) }
  Get-ChildItem $places -Recurse -File -Filter "Prism Relay.lnk" -ErrorAction SilentlyContinue |
    ForEach-Object { $shell.CreateShortcut($_.FullName).TargetPath } | Sort-Object -Unique
}
function Get-ShortcutAppIds {
  $shell = New-Object -ComObject Shell.Application
  "Programs", "CommonPrograms" | ForEach-Object { [Environment]::GetFolderPath($_) } |
    ForEach-Object { Get-ChildItem $_ -Recurse -File -Filter "Prism Relay.lnk" -ErrorAction SilentlyContinue } |
    ForEach-Object { $shell.Namespace($_.DirectoryName).ParseName($_.Name).ExtendedProperty("System.AppUserModel.ID") } |
    Sort-Object -Unique
}
function Check-Installed([string]$Folder, [string]$Version) {
  $entries = Get-Entries
  Check "one entry in Apps & features ($(($entries | ForEach-Object { "$($_.DisplayName) $($_.DisplayVersion)" }) -join ', '))" ($entries.Count -eq 1)
  Check "it is Prism Relay $Version by Prism Relay" ($entries.Count -eq 1 -and $entries[0].DisplayName -eq "Prism Relay" -and $entries[0].DisplayVersion -eq $Version -and $entries[0].Publisher -eq "Prism Relay")
  $exe = Join-Path $Folder "prism-relay.exe"
  Check "the app is still in $Folder, as prism-relay.exe" (Test-Path $exe)
  Check "the old prism.exe is gone" (-not (Test-Path (Join-Path $Folder "prism.exe")))
  Check "no second copy next to it" (-not (Test-Path (Join-Path (Split-Path $Folder) "Prism Relay")))
  $shortcuts = Get-Shortcuts
  Check "only Prism Relay shortcuts ($($shortcuts -join ', '))" ($shortcuts -contains "Prism Relay.lnk" -and -not ($shortcuts | Where-Object { $_ -notlike "*Prism Relay.lnk" }))
  $targets = @(Get-ShortcutTargets)
  Check "they start prism-relay.exe ($($targets -join ', '))" ($targets.Count -gt 0 -and -not ($targets | Where-Object { $_ -ne $exe }))
  # Read from the shortcuts themselves: Get-StartApps answers from a cache. Windows shows
  # notifications only for an app ID that a Start menu shortcut has.
  $ids = @(Get-ShortcutAppIds)
  Check "their app ID is $identifier ($($ids -join ', '))" ($ids.Count -eq 1 -and $ids[0] -eq $identifier)
  $magnet = (Get-ItemProperty "HKCU:\Software\Classes\magnet\shell\open\command")."(default)"
  Check "magnet links open prism-relay.exe ($magnet)" ($magnet -like "*$exe*")
  $link = (Get-ItemProperty "HKCU:\Software\Classes\prism-relay\shell\open\command")."(default)"
  Check "prism-relay links open prism-relay.exe ($link)" ($link -like "*$exe*")
}
function Check-Removed([string]$Folder) {
  Check "nothing left in Apps & features" ((Get-Entries).Count -eq 0)
  Check "no shortcuts left ($((Get-Shortcuts) -join ', '))" ((Get-Shortcuts).Count -eq 0)
  Check "prism-relay links are unregistered" (-not (Test-Path "HKCU:\Software\Classes\prism-relay"))
  Check "the app is gone from $Folder" (-not (Test-Path (Join-Path $Folder "prism-relay.exe")))
}

$root = Split-Path -Parent $PSScriptRoot
$conf = Get-Content (Join-Path $root "app\src-tauri\tauri.conf.json") -Raw | ConvertFrom-Json
$version = $conf.version
$identifier = $conf.identifier

Write-Host "setup.exe"
$folder = Join-Path $env:LOCALAPPDATA "Prism"
Run (Find-Installer $Old "*_x64-setup.exe") "/S"
Check "the old version is installed" ((Get-Entries).Count -eq 1)
Run (Find-Installer $New "Prism-Relay_*_x64-setup.exe") "/S", "/UPDATE"
Check-Installed $folder $version
Run (Join-Path $folder "uninstall.exe") "/S", "_?=$folder"
Check-Removed $folder

Write-Host "MSI"
# The setup.exe's uninstaller leaves its folder in the registry, and the MSI would install there.
Remove-Item "HKCU:\Software\Prism\Prism" -Recurse -ErrorAction SilentlyContinue
$folder = Join-Path $env:ProgramFiles "Prism"
Run msiexec.exe "/i", "`"$(Find-Installer $Old '*.msi')`"", "/qn"
Check "the old version is installed" ((Get-Entries).Count -eq 1)
$msi = Find-Installer $New "Prism-Relay_*.msi"
Run msiexec.exe "/i", "`"$msi`"", "/qn"
Check-Installed $folder $version
Run msiexec.exe "/x", "`"$msi`"", "/qn"
Check-Removed $folder

if ($failures) { throw "$failures checks failed" }

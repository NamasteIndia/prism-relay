# Installs Prism Relay and measures the memory and processor time it takes: with its window open,
# minimized and in the tray, idle and downloading. Run it on a throwaway machine (usage.yml does).
#   ./scripts/measure-usage.ps1 -Setup <Prism-Relay_*_x64-setup.exe> -Out <dir>
# Memory is each process's private working set, as Task Manager shows it. Processor time is in
# percent of one core. The runner has no graphics card, so drawing costs processor time there that
# a graphics card takes over elsewhere: compare the rows with each other, not with your computer.
param([Parameter(Mandatory)][string]$Setup, [Parameter(Mandatory)][string]$Out, [int]$Seconds = 2)
$ErrorActionPreference = "Stop"
New-Item $Out -ItemType Directory -Force | Out-Null
$data = Join-Path ([IO.Path]::GetTempPath()) "prism-usage"
$env:PRISM_DATA_DIR = $data
$rows = [Collections.Generic.List[object]]::new()

Start-Process $Setup -ArgumentList "/S" -Wait
$folder = Join-Path $env:LOCALAPPDATA "Prism"
$exe = Join-Path $folder "prism-relay.exe"
$cli = (Get-ChildItem $folder -Recurse -Filter "prism-native-host*.exe")[0].FullName
$server = Start-Process node -ArgumentList (Join-Path $PSScriptRoot "usage-server.mjs") -PassThru -WindowStyle Hidden

Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Win { [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int how); [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h); [DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint action, uint a, IntPtr value, uint how); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h); }
"@

# "Animation effects" in Windows' settings: Windows Server has them off, most computers on.
function Set-Animations([bool]$On) {
  if (-not [Win]::SystemParametersInfo(0x1043, 0, [IntPtr][int]$On, 3)) { throw "could not switch Windows' animations" }
}

function Get-Tree([int]$Root) {
  $all = Get-CimInstance Win32_Process
  $found = @($all | Where-Object ProcessId -eq $Root)
  for ($i = 0; $i -lt $found.Count; $i++) {
    $found += @($all | Where-Object { $_.ParentProcessId -eq $found[$i].ProcessId -and $_.ProcessId -ne $_.ParentProcessId })
  }
  $found
}
function Get-Kind($P) {
  if ($P.Name -eq "prism-relay.exe") { return "app" }
  if ($P.CommandLine -match "--type=([a-z-]+)") { return "web " + $Matches[1] }
  if ($P.Name -eq "msedgewebview2.exe") { return "web browser" }
  $P.Name
}
function Measure-App([string]$What) {
  $tree = Get-Tree $script:app.Id
  $before = @{}
  foreach ($p in $tree) { $before[$p.ProcessId] = (Get-Process -Id $p.ProcessId -ErrorAction SilentlyContinue).TotalProcessorTime.TotalSeconds }
  $clock = [Diagnostics.Stopwatch]::StartNew()
  Start-Sleep $Seconds
  $took = $clock.Elapsed.TotalSeconds
  $private = @{}
  Get-CimInstance Win32_PerfRawData_PerfProc_Process | ForEach-Object { $private[[uint32]$_.IDProcess] = $_.WorkingSetPrivate }
  $parts = foreach ($p in $tree) {
    $now = Get-Process -Id $p.ProcessId -ErrorAction SilentlyContinue
    if ($now) {
      [pscustomobject]@{ Kind = Get-Kind $p; MB = $private[$p.ProcessId] / 1MB; Cpu = 100 * ($now.TotalProcessorTime.TotalSeconds - $before[$p.ProcessId]) / $took; Threads = $now.Threads.Count; Handles = $now.HandleCount }
    }
  }
  $detail = ($parts | Group-Object Kind | ForEach-Object { "{0} {1:n0} MB {2:n1} %" -f $_.Name, ($_.Group | Measure-Object MB -Sum).Sum, ($_.Group | Measure-Object Cpu -Sum).Sum }) -join "; "
  $row = [pscustomobject]@{
    What = $What; MB = [math]::Round(($parts | Measure-Object MB -Sum).Sum); Cpu = [math]::Round(($parts | Measure-Object Cpu -Sum).Sum, 1)
    Threads = ($parts | Where-Object Kind -eq "app").Threads; Handles = ($parts | Where-Object Kind -eq "app").Handles; Detail = $detail
  }
  $rows.Add($row)
  Write-Host ("{0,-46} {1,5} MB {2,6} %   {3}" -f $row.What, $row.MB, $row.Cpu, $row.Detail)
}
function Save-Screen([string]$Name) {
  Add-Type -AssemblyName System.Windows.Forms, System.Drawing
  $area = [Windows.Forms.SystemInformation]::VirtualScreen
  $bmp = [Drawing.Bitmap]::new($area.Width, $area.Height)
  [Drawing.Graphics]::FromImage($bmp).CopyFromScreen($area.Location, [Drawing.Point]::Empty, $area.Size)
  $bmp.Save((Join-Path $Out "$Name.png"))
  $small = [Drawing.Bitmap]::new($bmp, 800, [int](800 * $area.Height / $area.Width)); $m = [IO.MemoryStream]::new(); $small.Save($m, [Drawing.Imaging.ImageFormat]::Jpeg)
  $b = [Convert]::ToBase64String($m.ToArray()); for ($i = 0; $i -lt $b.Length; $i += 4000) { Write-Host "IMG $Name $($b.Substring($i, [math]::Min(4000, $b.Length - $i)))" }
}
function Start-App([string[]]$Arguments = @("--show")) {
  $script:app = Start-Process $exe -ArgumentList $Arguments -PassThru
  Start-Sleep 12
}
function Stop-App {
  Get-Tree $script:app.Id | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
  Start-Sleep 2
}
function Set-Settings([hashtable]$Appearance = @{}) {
  $settings = @{
    automation = @{ enabled = $true }; onboardingDone = $true; lastSeenVersion = "999.0.0"
    general = @{ checkUpdates = $false; showProgressWindow = $false; showCompletionDialog = $false; notifications = $false; language = "en" }
    video = @{ autoUpdate = $false }; appearance = $Appearance
  } | ConvertTo-Json -Depth 5 -Compress
  $file = Join-Path $data "usage-settings.json"
  Set-Content $file $settings -NoNewline
  python -c "import sqlite3,sys; c=sqlite3.connect(sys.argv[1]); c.execute('INSERT OR REPLACE INTO settings(key,value) VALUES(?,?)',('settings',open(sys.argv[2],encoding='utf-8-sig').read())); c.commit()" (Join-Path $data "prism.db") $file
  if ($LASTEXITCODE) { throw "could not write the settings" }
}
function Invoke-Cli { & $cli @args; if ($LASTEXITCODE) { throw "prism-native-host $args ended with $LASTEXITCODE" } }
function Start-Downloads([string]$Rate) {
  Invoke-Cli limit $Rate | Out-Null
  1..3 | ForEach-Object { Invoke-Cli add "http://127.0.0.1:8099/file$_-$(Get-Random).bin?size=8000000000" --folder (Join-Path $data "files") | Out-Null }
  Start-Sleep 6
}
function Stop-Downloads { Invoke-Cli pause --all | Out-Null; Start-Sleep 3 }

try {
  Set-Animations $true
  # Creates the database.
  Start-App; Stop-App
  Set-Settings
  Start-App
  Measure-App "Window open, idle"
  Save-Screen "idle"
  Start-Downloads "20M"
  Measure-App "Window open, 3 downloads at 20 MB/s"
  Save-Screen "downloading"
  $other = Start-Process notepad -PassThru
  Start-Sleep 4
  [Win]::SetForegroundWindow((Get-Process -Id $other.Id).MainWindowHandle) | Out-Null
  Measure-App "Another window in use, 3 downloads at 20 MB/s"
  Stop-Process -Id $other.Id -Force -ErrorAction SilentlyContinue
  $window = (Get-Process -Id $app.Id).MainWindowHandle
  [Win]::ShowWindow($window, 6) | Out-Null
  Start-Sleep 3
  if (-not [Win]::IsIconic($window)) { Write-Host "::warning::the window is not minimized" }
  Measure-App "Minimized, 3 downloads at 20 MB/s"
  Invoke-Cli limit off | Out-Null
  $from = (Invoke-Cli list --json --status active | ConvertFrom-Json).downloads | Measure-Object downloaded -Sum
  Measure-App "Minimized, 3 downloads at full speed"
  $to = (Invoke-Cli list --json --status active | ConvertFrom-Json).downloads | Measure-Object downloaded -Sum
  Write-Host ("  that was {0:n0} MB/s" -f (($to.Sum - $from.Sum) / 1MB / $Seconds))
  Stop-Downloads
  Measure-App "Minimized, idle after downloads"
  [Win]::ShowWindow($window, 9) | Out-Null
  Start-Sleep 3
  Save-Screen "restored"
  Start-Downloads "20M"; Save-Screen "restored-busy"; return
  Stop-App
  Remove-Item (Join-Path $data "files") -Recurse -Force -ErrorAction SilentlyContinue

  Start-App "--background"
  Start-Sleep 65
  Measure-App "In the tray, idle"
  Start-Downloads "20M"
  Measure-App "In the tray, 3 downloads at 20 MB/s"
  Stop-Downloads
  Stop-App

  Set-Animations $false
  Set-Settings @{ motion = "reduced" }
  Start-App
  Measure-App "Window open, idle, Reduce motion"
  Start-Downloads "20M"
  Measure-App "Window open, downloads, Reduce motion"
  Stop-Downloads
  Stop-App
  Set-Animations $true
  Set-Settings @{ reduceTransparency = $true }
  Start-App
  Measure-App "Window open, idle, Reduce transparency"
  Stop-App
} finally {
  Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue
  $rows | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $Out "usage.json")
  $table = @("| Situation | Memory | Processor (of one core) | Threads | Handles | Parts |", "|---|---|---|---|---|---|") +
    ($rows | ForEach-Object { "| $($_.What) | $($_.MB) MB | $($_.Cpu) % | $($_.Threads) | $($_.Handles) | $($_.Detail) |" })
  $table | Set-Content (Join-Path $Out "usage.md")
  if ($env:GITHUB_STEP_SUMMARY) { $table | Add-Content $env:GITHUB_STEP_SUMMARY }
  Copy-Item (Join-Path $data "logs") $Out -Recurse -ErrorAction SilentlyContinue
}

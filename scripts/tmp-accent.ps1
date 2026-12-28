$ErrorActionPreference = "Stop"
New-Item accent -ItemType Directory -Force | Out-Null
$out = (Resolve-Path accent).Path
$env:PRISM_DATA_DIR = Join-Path ([IO.Path]::GetTempPath()) "prism-accent"
Set-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer" -Name EnableAutoTray -Value 0 -Type DWord
$exe = (Get-ChildItem target -Recurse -Filter prism-relay.exe | Where-Object FullName -notmatch "deps")[0].FullName
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class W { [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, IntPtr l); }
"@
function Emit($name, $image) {
  $m = [IO.MemoryStream]::new(); $image.Save($m, [Drawing.Imaging.ImageFormat]::Png)
  $t = [Convert]::ToBase64String($m.ToArray())
  for ($i = 0; $i -lt $t.Length; $i += 4000) { Write-Host "IMG|$name|$($t.Substring($i, [Math]::Min(4000, $t.Length - $i)))" }
}
function Shot($n) {
  $a = [Windows.Forms.SystemInformation]::VirtualScreen
  $b = [Drawing.Bitmap]::new($a.Width, $a.Height)
  [Drawing.Graphics]::FromImage($b).CopyFromScreen($a.Location, [Drawing.Point]::Empty, $a.Size)
  Emit "$n-bar" ($b.Clone([Drawing.Rectangle]::new(0, $a.Height - 64, $a.Width, 64), $b.PixelFormat))
  Emit "$n-all" ([Drawing.Bitmap]::new($b, [int]($a.Width / 2), [int]($a.Height / 2)))
  $h = (Get-Process prism-relay | Where-Object MainWindowHandle -ne 0)[0].MainWindowHandle
  foreach ($k in 0, 1) {
    $i = [W]::SendMessage($h, 0x7F, [IntPtr]$k, [IntPtr]::Zero)
    Write-Host "$n icon $k handle $i"
    if ($i -ne [IntPtr]::Zero) { Emit "$n-icon$k" ([Drawing.Icon]::FromHandle($i).ToBitmap()) }
  }
}
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$ae = [System.Windows.Automation.AutomationElement]
function Handle { (Get-Process prism-relay | Where-Object MainWindowHandle -ne 0)[0].MainWindowHandle }
function Press($name) {
  $c = [System.Windows.Automation.AndCondition]::new(
    [System.Windows.Automation.PropertyCondition]::new($ae::NameProperty, $name),
    [System.Windows.Automation.PropertyCondition]::new($ae::ControlTypeProperty, [System.Windows.Automation.ControlType]::Button))
  for ($i = 0; $i -lt 10; $i++) {
    $e = $ae::FromHandle((Handle)).FindFirst([System.Windows.Automation.TreeScope]::Descendants, $c)
    if ($e) { break }
    Start-Sleep 1
  }
  if (-not $e) { Write-Host "result: no button $name"; return }
  $p = $null
  if ($e.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$p)) { $p.Toggle() } else { $e.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke() }
  Write-Host "result: pressed $name"
}
Start-Process $exe -ArgumentList "--show"; Start-Sleep 7
Get-ChildItem "HKCU:\Control Panel\NotifyIconSettings" -ErrorAction SilentlyContinue | ForEach-Object { Set-ItemProperty $_.PSPath -Name IsPromoted -Value 1 -Type DWord }
Get-Process prism-relay | Stop-Process -Force; Start-Sleep 2
$json = '{"onboardingDone":true,"lastSeenVersion":"999.0.0","general":{"checkUpdates":false,"language":"en"},"video":{"autoUpdate":false}}'
python -c "import sqlite3,sys; c=sqlite3.connect(sys.argv[1]); c.execute('INSERT OR REPLACE INTO settings(key,value) VALUES(?,?)',('settings',sys.argv[2])); c.commit()" (Join-Path $env:PRISM_DATA_DIR "prism.db") $json.Replace('"', '\"')
if ($LASTEXITCODE) { python -c "import sqlite3,sys; print('result: db', sqlite3.connect(sys.argv[1]).execute('select key from settings').fetchall())" (Join-Path $env:PRISM_DATA_DIR "prism.db") }
Start-Process $exe -ArgumentList "--show"; Start-Sleep 9
Press "Settings"; Press "Appearance"
Shot "0-default"
Press "Emerald"; Start-Sleep 2; Shot "1-emerald"
Press "Amber"; Start-Sleep 2; Shot "2-amber"
Set-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize" -Name SystemUsesLightTheme -Value 0 -Type DWord
Press "Rose"; Start-Sleep 3; Shot "3-rose-dark"
Press "Prism Relay"; Start-Sleep 2; Shot "4-back-to-default"
Press "Cyan"; Start-Sleep 2
Get-Process prism-relay | Stop-Process -Force; Start-Sleep 2
Start-Process $exe -ArgumentList "--show"; Start-Sleep 9
Shot "5-restarted-cyan"
Get-ChildItem (Join-Path $env:PRISM_DATA_DIR logs) -ErrorAction SilentlyContinue | Get-Content | Select-String "WARN|ERROR|panic" | Select-Object -Last 20
exit 0

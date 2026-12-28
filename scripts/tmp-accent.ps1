$ErrorActionPreference = "Stop"
New-Item accent -ItemType Directory -Force | Out-Null
$out = (Resolve-Path accent).Path
$env:PRISM_DATA_DIR = Join-Path ([IO.Path]::GetTempPath()) "prism-accent"
Set-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer" -Name EnableAutoTray -Value 0 -Type DWord
$exe = (Get-ChildItem target -Recurse -Filter prism-relay.exe | Where-Object FullName -notmatch "deps")[0].FullName
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class W { [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y); [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, IntPtr e); [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, IntPtr l); }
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
  $c = [System.Windows.Automation.PropertyCondition]::new($ae::NameProperty, $name)
  $kinds = "ControlType.Button", "ControlType.TabItem", "ControlType.ListItem", "ControlType.Hyperlink", "ControlType.RadioButton"
  for ($i = 0; $i -lt 10; $i++) {
    $e = $ae::FromHandle((Handle)).FindAll([System.Windows.Automation.TreeScope]::Descendants, $c) | Where-Object { $_.Current.ControlType.ProgrammaticName -in $kinds } | Select-Object -First 1
    if ($e) { break }
    Start-Sleep 1
  }
  if (-not $e) { Write-Host "result: no button $name"
    $all = $ae::FromHandle((Handle)).FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    Write-Host "result: has $(($all | ForEach-Object { $_.Current.ControlType.ProgrammaticName.Substring(12) + ':' + $_.Current.Name } | Where-Object { $_ -notmatch ':$' } | Select-Object -First 90) -join ' | ')"
    return }
  $p = $null
  if ($e.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$p)) { $p.Toggle() }
  elseif ($e.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$p)) { $p.Invoke() }
  else { $e.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select() }
  Write-Host "result: pressed $name"
}
Start-Process $exe -ArgumentList "--show"; Start-Sleep 7
Get-ChildItem "HKCU:\Control Panel\NotifyIconSettings" -ErrorAction SilentlyContinue | ForEach-Object { Set-ItemProperty $_.PSPath -Name IsPromoted -Value 1 -Type DWord }
Get-Process prism-relay | Stop-Process -Force; Start-Sleep 2
Start-Process $exe -ArgumentList "--show"; Start-Sleep 9
Get-ChildItem $env:PRISM_DATA_DIR | ForEach-Object { Write-Host "result: file $($_.Name) $($_.Length)" }
# The tray icon waits behind the taskbar's arrow: open it, take that corner at full size, close it.
function Click { [W]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); [W]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero) }
function Tray($n) {
  $a = [Windows.Forms.SystemInformation]::VirtualScreen
  [void][W]::SetCursorPos($a.Width - 282, $a.Height - 25); Start-Sleep -Milliseconds 300; Click; Start-Sleep 2
  $b = [Drawing.Bitmap]::new(420, 320)
  [Drawing.Graphics]::FromImage($b).CopyFromScreen([Drawing.Point]::new($a.Width - 420, $a.Height - 320), [Drawing.Point]::Empty, $b.Size)
  Emit "$n-tray" $b
  Click; Start-Sleep 1
}
Press "Skip"; Start-Sleep 2; Press "Skip"; Start-Sleep 2; Press "Settings"; Start-Sleep 2; Press "Appearance"; Start-Sleep 1
Tray "0-default"
Press "Emerald"; Start-Sleep 2; Tray "1-emerald"
Press "Amber"; Start-Sleep 2; Tray "2-amber"
Set-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize" -Name SystemUsesLightTheme -Value 0 -Type DWord
Start-Sleep 2; Tray "3-amber-dark"
Press "Prism Relay"; Start-Sleep 2; Tray "4-default-dark"
Press "Cyan"; Start-Sleep 2
Get-Process prism-relay | Stop-Process -Force; Start-Sleep 2
Start-Process $exe -ArgumentList "--show"; Start-Sleep 9
Tray "5-restarted-cyan"; Shot "5-restarted-cyan"
exit 0

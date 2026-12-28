$ErrorActionPreference = "Stop"
New-Item accent -ItemType Directory -Force | Out-Null
$out = (Resolve-Path accent).Path
$env:PRISM_DATA_DIR = Join-Path ([IO.Path]::GetTempPath()) "prism-accent"
$policy = "HKCU:\Software\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments"
New-Item $policy -Force | Out-Null
Set-ItemProperty $policy -Name "prism-relay.exe" -Value "--remote-debugging-port=9222"
Set-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer" -Name EnableAutoTray -Value 0 -Type DWord
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"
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
Start-Process $exe -ArgumentList "--show"
Start-Sleep 15
Get-ChildItem "HKCU:\Control Panel\NotifyIconSettings" -ErrorAction SilentlyContinue | ForEach-Object { Set-ItemProperty $_.PSPath -Name IsPromoted -Value 1 -Type DWord }
Start-Sleep 3
Shot "0-start"
$js = @'
const [,, patch] = process.argv;
const pages = await (await fetch("http://127.0.0.1:9222/json")).json();
const ws = new WebSocket(pages.find((p) => p.type === "page").webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
ws.send(JSON.stringify({ id: 1, method: "Runtime.evaluate", params: { awaitPromise: true, returnByValue: true, expression: `window.__TAURI_INTERNALS__.invoke("update_settings", { patch: ${patch} }).then((s) => JSON.stringify(s.appearance))` } }));
console.log(await new Promise((r) => (ws.onmessage = (m) => r(m.data))));
ws.close();
'@
Set-Content "$env:TEMP/set.mjs" $js
$n = 1
foreach ($p in '{onboardingDone:true,lastSeenVersion:"999.0.0",appearance:{accent:"emerald"}}', '{appearance:{accent:"amber"}}', '{appearance:{accent:"custom",customAccent:"#e01b84",systemTitleBar:true}}', '{appearance:{accent:"prism"}}', '{appearance:{accent:"rose"}}') {
  node "$env:TEMP/set.mjs" $p; Start-Sleep 4; Shot "$n-live"; $n++
}
Get-Process prism-relay | Stop-Process -Force; Start-Sleep 3
Start-Process $exe -ArgumentList "--show"; Start-Sleep 15
Shot "6-restarted-rose"
Get-ChildItem (Join-Path $env:PRISM_DATA_DIR logs) -ErrorAction SilentlyContinue | Get-Content | Select-String "WARN|ERROR|panic|taskbar" | Select-Object -Last 20
exit 0

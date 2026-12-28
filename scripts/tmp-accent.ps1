$ErrorActionPreference = "Stop"
New-Item accent -ItemType Directory -Force | Out-Null
$out = (Resolve-Path accent).Path
$env:PRISM_DATA_DIR = Join-Path ([IO.Path]::GetTempPath()) "prism-accent"
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"
$exe = (Get-ChildItem target -Recurse -Filter prism-relay.exe | Where-Object FullName -notmatch "deps")[0].FullName
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class W { [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, IntPtr l); }
"@
function Shot($n) {
  $a = [Windows.Forms.SystemInformation]::VirtualScreen
  $b = [Drawing.Bitmap]::new($a.Width, $a.Height)
  [Drawing.Graphics]::FromImage($b).CopyFromScreen($a.Location, [Drawing.Point]::Empty, $a.Size)
  $b.Save("$out/$n.png")
  $h = (Get-Process prism-relay | Where-Object MainWindowHandle -ne 0)[0].MainWindowHandle
  foreach ($k in 0, 1) {
    $i = [W]::SendMessage($h, 0x7F, [IntPtr]$k, [IntPtr]::Zero)
    Write-Host "$n icon $k handle $i"
    if ($i -ne [IntPtr]::Zero) { [Drawing.Icon]::FromHandle($i).ToBitmap().Save("$out/$n-icon$k.png") }
  }
}
Start-Process $exe -ArgumentList "--show"
Start-Sleep 25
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
Copy-Item (Join-Path $env:PRISM_DATA_DIR logs) $out -Recurse -ErrorAction SilentlyContinue

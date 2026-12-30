New-Item probe -ItemType Directory -Force | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
function Shot($n) { $a=[Windows.Forms.SystemInformation]::VirtualScreen; $b=[Drawing.Bitmap]::new($a.Width,$a.Height); [Drawing.Graphics]::FromImage($b).CopyFromScreen($a.Location,[Drawing.Point]::Empty,$a.Size); $b.Save("$PWD\probe\$n.png") }
Get-CimInstance Win32_Processor | % { "$($_.Name) cores $($_.NumberOfLogicalProcessors)" }
Get-PSDrive -PSProvider FileSystem | ft
Get-ChildItem C:\managers -Recurse -Depth 2 | % FullName
Get-ChildItem "C:\Program Files","C:\Program Files (x86)","$env:LOCALAPPDATA\Programs","$env:LOCALAPPDATA\Softdeluxe" -ErrorAction 0 | ? Name -match "Motrix|Download|IDM|Soft" | % FullName
Get-ChildItem "C:\Program Files\Softdeluxe" -Recurse -Depth 1 -Filter *.exe -ErrorAction 0 | % { "$($_.FullName) $($_.VersionInfo.ProductVersion)" }
"--- IDM"; reg query HKCU\Software\DownloadManager
$server = Start-Process node -ArgumentList "scripts/usage-server.mjs" -PassThru -WindowStyle Hidden
$d = "C:\bench"; New-Item $d -ItemType Directory -Force | Out-Null
$url = "http://127.0.0.1:8099/x.bin?size=100000000"
$idm = "C:\Program Files (x86)\Internet Download Manager\IDMan.exe"
if (Test-Path $idm) { Start-Process $idm; Start-Sleep 12; Shot idm1; Start-Process $idm -ArgumentList "/d",$url,"/p",$d,"/f","idm.bin","/n"; Start-Sleep 12; Shot idm2; gci $d; reg query HKCU\Software\DownloadManager }
Get-Process IDMan -ErrorAction 0 | Stop-Process -Force
$fdm = (Get-ChildItem "C:\Program Files\Softdeluxe" -Recurse -Filter fdm.exe -ErrorAction 0 | select -First 1).FullName
"fdm: $fdm"
if ($fdm) {
  python -c "import re,sys,pathlib;`nfor f in pathlib.Path(sys.argv[1]).parent.glob('*.[ed][xl][el]'):`n  b=f.read_bytes()`n  s=set(re.findall(rb'--[a-z][a-z_-]{3,30}',b))|set(m.replace(b'\0',b'') for m in re.findall(rb'(?:-\0){2}(?:[a-z_-]\0){3,30}',b))`n  if f.name.lower().startswith(('fdm','vms','down')) and s: print(f.name,sorted(s)[:80])" $fdm
  Start-Process $fdm; Start-Sleep 20; Shot fdm1; Start-Process $fdm -ArgumentList $url; Start-Sleep 10; Shot fdm2
  Get-ChildItem "$env:LOCALAPPDATA\Softdeluxe" -Recurse -Depth 4 | % FullName | select -First 40
}
Get-Process fdm -ErrorAction 0 | Stop-Process -Force
$m = (Get-ChildItem "C:\Program Files\Motrix","$env:LOCALAPPDATA\Programs\Motrix" -Filter Motrix.exe -ErrorAction 0 | select -First 1).FullName
"motrix: $m"
if ($m) { Start-Process $m; Start-Sleep 20; Shot motrix; Get-ChildItem $env:APPDATA,$env:LOCALAPPDATA -Filter "*motrix*" | % { Get-ChildItem $_.FullName -Recurse -Depth 1 | ? Length -lt 30000 | % { "== $($_.FullName)"; if ($_.Extension -match "json|conf|toml") { Get-Content $_.FullName } } }; netstat -ano | Select-String LISTENING; try { irm http://127.0.0.1:16800/jsonrpc -Method Post -Body '{"jsonrpc":"2.0","id":"1","method":"aria2.getGlobalOption","params":[]}' | ConvertTo-Json -Depth 5 } catch { "$_" } }
Get-Process Motrix,aria2c -ErrorAction 0 | Stop-Process -Force
$a = (Get-ChildItem C:\managers\abdm -Recurse -Filter ABDownloadManager.exe | select -First 1).FullName
"abdm: $a"
if ($a) { Start-Process $a; Start-Sleep 25; Shot abdm; Get-ChildItem "$HOME\.abdm" -Recurse -File -ErrorAction 0 | ? Length -lt 20000 | % { "== $($_.FullName)"; if ($_.Extension -match "json|properties") { Get-Content $_.FullName } }; try { irm http://127.0.0.1:15151/queues } catch { "$_" } }
Get-Process ABDownloadManager -ErrorAction 0 | Stop-Process -Force
$g = (Get-ChildItem C:\managers\gopeed -Recurse -Filter *.exe | select -First 1).FullName
"gopeed: $g"
if ($g) { $p = Start-Process $g -ArgumentList "-A","127.0.0.1","-P","9999","-d","C:\managers\gopeed-data" -PassThru -RedirectStandardOutput probe\g.txt -RedirectStandardError probe\g2.txt; Start-Sleep 5; try { irm http://127.0.0.1:9999/api/v1/config | ConvertTo-Json -Depth 8; irm http://127.0.0.1:9999/api/v1/tasks -Method Post -ContentType application/json -Body (@{req=@{url=$url};opts=@{name="g.bin";path=$d}}|ConvertTo-Json) | ConvertTo-Json; Start-Sleep 3; irm http://127.0.0.1:9999/api/v1/tasks | ConvertTo-Json -Depth 9 } catch { "$_" }; Get-Content probe\g*.txt }
gci $d
exit 0

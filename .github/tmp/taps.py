import re,subprocess,sys,time,threading,http.server,pathlib
import xml.etree.ElementTree as ET
APP="io.github.namasteindia.prismrelay"; MAIN=f"{APP}/.MainActivity"
def sh(c): return subprocess.run(["adb","shell",c],capture_output=True,timeout=120).stdout.decode(errors="replace").strip()
said=[]
PAGE=b'''<!doctype html><meta name=viewport content="width=device-width"><title>T</title><body style="font:20px sans-serif;padding:16px"><h1>Files</h1><p id=ran>checking</p><p><a href="/file.zip">Members file</a></p><p style="height:200px">text</p>
<script>for(const t of ["touchstart","touchmove","touchend","touchcancel","pointerdown","pointerup","pointercancel","mousedown","click","contextmenu","focus","blur","resize"])(t=="focus"||t=="blur"||t=="resize"?window:document).addEventListener(t,e=>{const p=e.changedTouches?.[0]??e;navigator.sendBeacon("/log?"+t+"_"+Math.round(p.clientX)+"_"+Math.round(p.clientY)+"_"+(e.target?.tagName)+"_"+Math.round(performance.now()))},true);
const r=document.querySelector("a").getBoundingClientRect();navigator.sendBeacon("/log?link_"+r.x+"_"+r.y+"_dpr"+devicePixelRatio+"_inner"+innerWidth+"x"+innerHeight)</script>'''
class H(http.server.BaseHTTPRequestHandler):
    def do(self):
        said.append(f"{time.time()%1000:.2f} {self.path}")
        self.send_response(200); self.send_header("content-type","text/html" if self.path.startswith("/page") else "application/octet-stream")
        b=PAGE if self.path.startswith("/page") else b"\x00\x01"*5000
        self.send_header("content-length",str(len(b))); self.end_headers(); self.wfile.write(b)
    do_GET=do_POST=do
    def log_message(self,*a): pass
threading.Thread(target=http.server.ThreadingHTTPServer(("127.0.0.1",9001),H).serve_forever,daemon=True).start()
def screen():
    for _ in range(8):
        o=sh("uiautomator dump /sdcard/u.xml >/dev/null 2>&1 && cat /sdcard/u.xml")
        if o.startswith("<?xml"): return list(ET.fromstring(o).iter("node"))
        time.sleep(.5)
def find(t,s=30):
    e=time.time()+s
    while time.time()<e:
        for n in screen() or []:
            if any(re.fullmatch(t,n.get(a) or "",re.S) for a in("text","content-desc")): return list(map(int,re.findall(r"\d+",n.get("bounds"))))
    print("MISSING",t,[n.get("text") for n in screen() if n.get("text")]); return None
def mid(b): return (b[0]+b[2])//2,(b[1]+b[3])//2
def tap(b): x,y=mid(b); sh(f"input tap {x} {y}"); time.sleep(1)
def show(w): time.sleep(3); print("##",w,flush=True); [print("   ",l) for l in said]; said.clear(); print("   texts:",[n.get("text") for n in screen() if n.get("text")][:14],flush=True)
subprocess.run(["adb","reverse","tcp:9001","tcp:9001"]); subprocess.run(["adb","install","app.apk"])
sh(f"pm grant {APP} android.permission.POST_NOTIFICATIONS; am start -W -n {MAIN}")
for _ in range(9):
    b=find("Start",2)
    if b: tap(b); break
    b=find("Skip.*|Later|Next",5); b and tap(b)
tap(find("Browser"))
def go(u):
    tap(find("address|Search or enter an address")); sh("input keyevent 123 "+" ".join(["67"]*60)); sh(f"input text '{u}'"); sh("input keyevent 66"); time.sleep(6)
go("http://127.0.0.1:9001/page")
show("loaded")
l=find("Members file"); print("link",l)
sh("logcat -c")
x,y=mid(l)
for what,c in (("text below",f"input tap {x} {y+300}"),("first tap on the link",f"input tap {x} {y}"),("second tap",f"input tap {x} {y}"),("90 ms",f"input swipe {x} {y} {x} {y} 90"),("touchscreen",f"input touchscreen tap {x} {y}")):
    sh(c); show(what)
    b=find("Download",1)
    if b: sh("input keyevent 4"); time.sleep(1); print("   SHEET CAME")
o=sh("logcat -d -v time")
print("\n".join(l[:400] for l in o.splitlines() if re.search("Gecko|Prism|AndroidRuntime: |E/Android",l) and "LibLoad" not in l and "IdleService" not in l)[-14000:])

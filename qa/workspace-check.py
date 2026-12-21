"""Exercise the native v0.0.5 workspace controls on an interactive Windows desktop."""

import argparse
import ctypes as C
from ctypes import wintypes as W
from pathlib import Path
import os, sys, tempfile, time, threading
import psutil
from PIL import ImageGrab

root = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--exe", type=Path, default=root / "target/release/coeur_browser.exe")
parser.add_argument("--out", type=Path, default=root / "target/workspace-check")
args = parser.parse_args()
args.out.mkdir(parents=True, exist_ok=True)
sys.path.insert(0, str(root / "benchmarks"))
from compare import Fixture, FixtureServer, ProcessTree, user

user.SetProcessDpiAwarenessContext(C.c_void_p(-4))
user.GetWindowRect.argtypes = [W.HWND, C.POINTER(W.RECT)]
user.SetForegroundWindow.argtypes = [W.HWND]
user.GetForegroundWindow.restype = W.HWND
user.GetDpiForWindow.argtypes = [W.HWND]
user.keybd_event.argtypes = [C.c_ubyte, C.c_ubyte, W.DWORD, C.c_size_t]

def wait(check, timeout=12):
    stop = time.monotonic() + timeout
    while time.monotonic() < stop:
        value = check()
        if value:
            return value
        time.sleep(.10)
    raise RuntimeError("Visual check condition timed out")

def activate(hwnd):
    foreground = user.GetForegroundWindow()
    if foreground == hwnd:
        return
    thread = C.windll.kernel32.GetCurrentThreadId()
    fg_thread = user.GetWindowThreadProcessId(foreground, None)
    if fg_thread and fg_thread != thread:
        user.AttachThreadInput(thread, fg_thread, True)
    try:
        user.ShowWindow(hwnd, 9)
        user.BringWindowToTop(hwnd)
        user.SetForegroundWindow(hwnd)
    finally:
        if fg_thread and fg_thread != thread:
            user.AttachThreadInput(thread, fg_thread, False)

def press(hwnd, *keys):
    activate(hwnd)
    wait(lambda: user.GetForegroundWindow() == hwnd, 2)
    for k in keys:
        user.keybd_event(k, 0, 1 if k in (0x25,0x27) else 0, 0)
    for k in reversed(keys):
        user.keybd_event(k, 0, 3 if k in (0x25,0x27) else 2, 0)
    time.sleep(.3)

def capture(hwnd, name):
    time.sleep(.4)
    path = args.out / f"{name}.png"
    activate(hwnd)
    wait(lambda: user.GetForegroundWindow() == hwnd, 2)
    rect = W.RECT()
    assert user.GetWindowRect(hwnd, C.byref(rect))
    image = ImageGrab.grab(bbox=(rect.left+9, rect.top, rect.right-9, rect.bottom-9), all_screens=True).convert("RGB")
    assert len(image.getcolors(256) or ()) != 1

    image.save(path, optimize=True)
    print(f"{name}: {image.size} dpi={user.GetDpiForWindow(hwnd)}", flush=True)
    return image

import json
import subprocess

fixture = """<!doctype html><meta charset=utf-8><title>Carnet de conception</title>
<style>
  :root {background:#1c1b21;color:#eee8ef;font:17px Georgia}
  body{margin:0} header{border-bottom:1px solid #37343e;padding:23px 56px;color:#a6b6d8;font:600 16px system-ui}
  article{max-width:850px;padding:45px 56px} h1{max-width:690px;font-size:52px;line-height:1.04;margin:16px 0}
  .intro{color:#c6becb;line-height:1.55;font-size:21px;max-width:660px}
  p{line-height:1.65} aside{float:right;width:38%;height:160px;margin:12px 0 0 30px;background:linear-gradient(135deg,#313953,#263b67 50%,#78576b);border-radius:8px}
</style>
<header>Carnet de conception</header>
<article><small>Notes de terrain</small><h1></h1>
<p class=intro>Les espaces séparent les sujets. Les onglets gardent leur place pendant que vous passez de l’un à l’autre.</p>
<aside aria-hidden=true></aside><p>Ce document local vérifie que le contenu web reste en place pendant la navigation entre espaces. Les pages sont rendues par Chromium tandis que la barre et les commandes utilisent des contrôles natifs.</p>
</article><script>
const id = Number(new URLSearchParams(location.search).get("tab"));
document.title = ["", "Repères pour une lecture verticale", "Notes de typographie", "Le jardin en hiver", "Liste de travail"][id];
document.querySelector("h1").textContent = document.title;
requestAnimationFrame(()=>requestAnimationFrame(()=>fetch("/ready?tab="+id,{method:"POST",body:"1"})));
</script>""".encode()
exe = args.exe.resolve(strict=True)
with FixtureServer(("127.0.0.1", 0), Fixture) as server, tempfile.TemporaryDirectory(prefix="coeur-browser-workspaces-") as raw_profile:
    server.fixture = fixture
    server.expected = {"1","2","3","4"}
    server.ready = set()
    server.probe = None
    server.ready_lock = threading.Lock()
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        profile = Path(raw_profile).resolve()
        urls = {i:f"http://127.0.0.1:{server.server_port}/workload?tab={i}" for i in range(1,5)}
        initial = {
            "theme":"dark", "active":1, "next_id":5, "workspaces":[
                {"id":0,"name":"Personnel","selected":1},{"id":1,"name":"Travail","selected":4},
                {"id":2,"name":"Lecture","selected":0}],
            "tabs":[{"id":i,"url":urls[i],"title":title,"workspace":int(i==4)}
                    for i,title in enumerate(["Repères pour une lecture verticale","Notes de typographie","Le jardin en hiver","Liste de travail"],1)],
        }
        env = os.environ | {"COEUR_BROWSER_PROFILE":str(profile),"COEUR_BROWSER_URL":urls[1]}
        for key in ("COEUR_BROWSER_BENCH","COEUR_BROWSER_TAB_SMOKE","COEUR_BROWSER_MANAGED"):
            env.pop(key,None)
        mode = "$p=Join-Path $env:COEUR_BROWSER_PROFILE 'tabs.dat';"
        seed = mode + "$j=[Console]::In.ReadToEnd();$b=[Text.Encoding]::UTF8.GetBytes($j);[IO.File]::WriteAllBytes($p,[Security.Cryptography.ProtectedData]::Protect($b,$null,'CurrentUser'))"
        read = mode + "[Console]::Write([Text.Encoding]::UTF8.GetString([Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes($p),$null,'CurrentUser')))"
        subprocess.run(["pwsh","-NoProfile","-Command",seed],env=env,input=json.dumps(initial).encode(),check=True)
        for restart in (False, True):
            with server.ready_lock:
                server.ready.clear()
            tree = ProcessTree(psutil.Popen([str(exe)],cwd=exe.parent,env=env),exe,profile)
            try:
                hwnd=wait(lambda:next((h for h,_,_ in tree.windows()),None))
                activate(hwnd)
                try:
                    wait(lambda:"1" in server.ready)
                except RuntimeError:
                    capture(hwnd, "startup-timeout")
                    raise
                if restart:
                    assert server.ready=={"1"}
                    capture(hwnd,"restored")
                    print("Lazy startup selected workspace=Personnel, one document loaded",flush=True)
                    continue
                capture(hwnd,"dark")
                press(hwnd,0x11,0x10,0x27)
                wait(lambda:"4" in server.ready)
                press(hwnd,0x11,ord("W"))
                with server.ready_lock: server.ready.discard("4")
                press(hwnd,0x11,0x10,ord("T"))
                wait(lambda:"4" in server.ready)
                press(hwnd,0x11,ord("D"))
                press(hwnd,0x11,0x10,ord("B"))
                capture(hwnd,"compact")
                press(hwnd,0x11,0x10,ord("B"))
                press(hwnd,0x11,0x10,0x25)
                press(hwnd,0x11,ord("K"))
                capture(hwnd,"palette")
                press(hwnd,0x1b)
            finally:
                tree.close()
                try:
                    wait(lambda:not tree.discover())
                finally:
                    assert not tree.kill_remaining()
            if not restart:
                state=json.loads(subprocess.check_output(["pwsh","-NoProfile","-Command",read],env=env))
                assert state["active"]==1 and not state["compact"] and state["theme"]=="dark"
                assert state["workspaces"][1]["selected"]==4 and state["tabs"][-1]["workspace"]==1
                assert state["favorites"][0]["url"]==urls[4] and any(e["url"]==urls[4] for e in state["history"])
                print("Workspace shortcuts, close/reopen, favorite, history, compact mode and protected snapshot passed",flush=True)
    finally:
        server.shutdown()

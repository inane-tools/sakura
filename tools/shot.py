"""Screenshots of Cherry in given states (Windows): one window per state, a few at a time.

    python tools/shot.py out/ home="page=home;theme=dark" album="page=album:a1"

SAKURA_WAIT is the seconds before the picture, SAKURA_FRAMES takes a burst, SAKURA_EXE picks the program.
"""
import ctypes as C, os, subprocess, sys, time
from ctypes import wintypes as W
from concurrent.futures import ThreadPoolExecutor
from PIL import Image

u, g = C.windll.user32, C.windll.gdi32
u.SetProcessDpiAwarenessContext(C.c_void_p(-4))
for f, res in ((u.GetWindowDC, W.HDC), (g.CreateCompatibleDC, W.HDC), (g.CreateCompatibleBitmap, W.HBITMAP), (g.SelectObject, W.HGDIOBJ)):
    f.restype = res
g.CreateCompatibleDC.argtypes = [W.HDC]; g.CreateCompatibleBitmap.argtypes = [W.HDC, C.c_int, C.c_int]
g.SelectObject.argtypes = [W.HDC, W.HGDIOBJ]; g.DeleteObject.argtypes = [W.HGDIOBJ]; g.DeleteDC.argtypes = [W.HDC]
u.PrintWindow.argtypes = [W.HWND, W.HDC, W.UINT]; u.ReleaseDC.argtypes = [W.HWND, W.HDC]
g.GetDIBits.argtypes = [W.HDC, W.HBITMAP, W.UINT, W.UINT, C.c_void_p, C.c_void_p, W.UINT]
PROC = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)

def window_of(pid):
    found = []
    def each(h, _):
        p = W.DWORD(); u.GetWindowThreadProcessId(h, C.byref(p))
        if p.value == pid and u.IsWindowVisible(h): found.append(h)
        return True
    u.EnumWindows(PROC(each), 0)
    return found[0] if found else None

def grab(h):
    r = W.RECT(); u.GetClientRect(h, C.byref(r)); w, t = r.right, r.bottom
    dc = u.GetWindowDC(h); mem = g.CreateCompatibleDC(dc); bmp = g.CreateCompatibleBitmap(dc, w, t)
    g.SelectObject(mem, bmp); u.PrintWindow(h, mem, 3)  # client area, with GPU content
    head = (C.c_uint32 * 10)(40, w, (-t) & 0xFFFFFFFF, 1 | 32 << 16, 0, 0, 0, 0, 0, 0)
    buf = C.create_string_buffer(w * t * 4); g.GetDIBits(mem, bmp, 0, t, buf, head, 0)
    g.DeleteObject(bmp); g.DeleteDC(mem); u.ReleaseDC(h, dc)
    return Image.frombuffer("RGB", (w, t), buf, "raw", "BGRX", 0, 1)

def shot(job):
    name, show = job.split("=", 1)
    exe = os.path.abspath(os.environ.get("SAKURA_EXE", "target/debug/cherry.exe"))
    p = subprocess.Popen([exe], env={**os.environ, "SAKURA_SHOW": show, **({"SAKURA_DATA": os.path.join(out, "data-" + name)} if "live=" in show else {})}, stderr=subprocess.PIPE, text=True)
    try:
        end, h = time.time() + 15, None
        while not h and time.time() < end and p.poll() is None:
            time.sleep(0.1); h = window_of(p.pid)
        if not h: return f"{name}: no window {p.stderr.read()[-1500:] if p.poll() is not None else ''}"
        time.sleep(float(os.environ.get("SAKURA_WAIT", 2.2)))
        if p.poll() is not None: return f"{name}: crashed {p.stderr.read()[-1500:]}"
        frames = int(os.environ.get("SAKURA_FRAMES", 1))  # several, as fast as they come, show movement
        shots = [(time.time(), grab(h)) for _ in range(frames)]
        im = shots[0][1]
        for i, (_, s) in enumerate(shots): s.save(os.path.join(out, name + (f"-{i:02}" if frames > 1 else "") + ".png"))
        if frames > 1: print(name, "at ms", [round((a - shots[0][0]) * 1000) for a, _ in shots])
        p.kill(); said = p.stderr.read()
        return f"{name}: {im.size}" + ("\n" + said[-3000:] if said else "")
    finally:
        if p.poll() is None: p.kill()

out = sys.argv[1]; os.makedirs(out, exist_ok=True)
with ThreadPoolExecutor(4) as pool:
    for line in pool.map(shot, sys.argv[2:]): print(line)

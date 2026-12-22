"""What a frame costs in heavy states, with the made-up library: `python tools/bench.py [state ...]`.

Build with `cargo build --release --features made-up` first (without it, covers are missing). SAKURA_EXE picks another program, to compare two builds.
Runs one state at a time, so they don't disturb each other; leave the computer alone meanwhile.
"""
import os, subprocess, sys, threading

STATES = {
    "home": "page=home",
    "playlist": "page=playlist:p1;many=5000",
    "playlist-deep": "page=playlist:p1;many=5000;scroll=100000",
    "queue-deep": "many=5000;tab=queue;scroll=queue-list/100000",
    "big-queue": "many=5000;expanded=queue;scroll=big-queue/100000",
    "library": "page=library",
    "lyrics": "tab=lyrics;words=1;play=1;pos=20",
    "big-lyrics": "expanded=lyrics;words=1;play=1;pos=20",
    "big-art": "expanded=art;play=1",
    "settings": "page=settings",
    "pages": "page=home;many=2000",  # the first frame after going somewhere, and after going back
}
exe = os.path.abspath(os.environ.get("SAKURA_EXE", "target/release/sakura.exe"))
for name in sys.argv[1:] or STATES:
    show = f"size=1600x1000;theme=dark;{STATES[name]};2s:{'hop' if name == 'pages' else 'bench'}={name}"
    p = subprocess.Popen([exe], env={**os.environ, "SAKURA_SHOW": show}, stdout=subprocess.PIPE, text=True)
    late = threading.Timer(25, p.kill)
    late.start()
    try:
        print(p.stdout.readline().strip() or f"{name}: no answer", flush=True)
    finally:
        late.cancel()
        p.kill()

"""Checks that the sign-in window does not let a site tie the session to its own browser.

    python tools/bound_session.py [cherry.exe]

Such a session dies in the app after a while, as only that browser can renew it. A stand-in for Google
and YouTube on this computer offers it, to the debug build's unseen sign-in window and to Edge, which
should accept: that shows the offer is a good one. No account is involved and nothing goes online.
Needs Windows, a TPM, Edge and openssl.
"""
import base64, hashlib, http.server, os, shutil, ssl, subprocess, sys, tempfile, threading, time
from pathlib import Path

EXE = Path(sys.argv[1] if len(sys.argv) > 1 else "target/debug/cherry.exe").resolve()
EDGE = Path(os.environ["ProgramFiles(x86)"], "Microsoft/Edge/Application/msedge.exe")
OFFER = '(ES256 RS256);path="/register";challenge="made-up"'
WAIT = 15


def certificate(folder):
    env = {**os.environ, "MSYS_NO_PATHCONV": "1"}
    names = "subjectAltName=DNS:accounts.google.com,DNS:www.youtube.com"
    make = ["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", "k.pem", "-out", "c.pem", "-days", "2", "-subj", "/CN=stand-in", "-addext", names]
    subprocess.run(make, cwd=folder, check=True, capture_output=True, env=env)
    pem = subprocess.run(["openssl", "x509", "-in", "c.pem", "-pubkey", "-noout"], cwd=folder, check=True, capture_output=True, text=True).stdout
    key = base64.b64decode("".join(pem.split("-----")[2].split()))
    return base64.b64encode(hashlib.sha256(key).digest()).decode()


def stand_in(folder, asked):
    class Handler(http.server.BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def answer(self):
            self.rfile.read(int(self.headers.get("content-length") or 0))
            path = self.path.split("?")[0]
            asked.append(path)
            self.send_response(302 if path == "/ServiceLogin" else 200)
            if path == "/ServiceLogin":
                self.send_header("Location", "https://www.youtube.com/")
                self.send_header("Set-Cookie", "bound=1; Max-Age=600; Path=/; Secure; HttpOnly")
                self.send_header("Secure-Session-Registration", OFFER)
            self.send_header("Content-Length", "0")
            self.end_headers()

        do_GET = do_POST = answer

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    server.handle_error = lambda *_: None
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(folder / "c.pem", folder / "k.pem")
    server.socket = context.wrap_socket(server.socket, server_side=True)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server.server_port


def main():
    folder = Path(tempfile.mkdtemp(prefix="sakura-bound-"))
    key = certificate(folder)
    window, edge = [], []

    def switches(asked):
        port = stand_in(folder, asked)
        hosts = f"MAP accounts.google.com 127.0.0.1:{port}, MAP www.youtube.com 127.0.0.1:{port}, MAP * ~NOTFOUND"
        # Browsers ignore the offer on a connection with a certificate error, so this one counts as good.
        return [f"--host-resolver-rules={hosts}", f"--ignore-certificate-errors-spki-list={key}"]

    data = folder / "sakura"
    data.mkdir()
    extra = " ".join(f'{n}="{v}"' for n, v in (s.split("=", 1) for s in switches(window)))
    env = {**os.environ, "SAKURA_DATA": str(data), "SAKURA_CACHE": str(data / "cache"), "SAKURA_FAKE_SIGN_IN": "page", "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS": extra}
    headless = [EDGE, "--headless=new", f"--user-data-dir={folder / 'edge'}", "--no-first-run", *switches(edge), "https://accounts.google.com/ServiceLogin"]
    quiet = {"stdout": subprocess.DEVNULL, "stderr": subprocess.DEVNULL}
    running = [subprocess.Popen([EXE, "--sign-in", "--log"], env=env, **quiet), subprocess.Popen(headless, **quiet)]
    time.sleep(WAIT)
    for p in running:
        subprocess.run(["taskkill", "/F", "/T", "/PID", str(p.pid)], capture_output=True)
    log = (data / "sign-in.log").read_text()
    print("Edge asked for:  ", *edge)
    print("Cherry asked for:", *window)
    print(log)
    time.sleep(1)
    shutil.rmtree(folder, ignore_errors=True)
    if "/register" not in edge or "/" not in window:
        sys.exit("The check itself did not work: Edge should have accepted, and the window should have got the page.")
    if "/register" in window:
        sys.exit("FAILED: the sign-in window ties the session to itself.")
    print("Good: the sign-in window leaves the session free." + ("" if "offers to tie" in log else " But the offer was not noted."))


main()

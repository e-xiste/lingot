#!/usr/bin/env python3
"""Chrome headless piloté par le protocole DevTools (bibliothèque standard seule).
Usage : navigateur.py <base> <dossier des captures> [nojs]"""
import base64
import json
import os
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request

BASE, OUT = sys.argv[1], sys.argv[2]
NOJS = len(sys.argv) > 3 and sys.argv[3] == "nojs"
os.makedirs(OUT, exist_ok=True)
prof = tempfile.mkdtemp()
chrome = subprocess.Popen(["/usr/bin/google-chrome", "--headless=new", "--remote-debugging-port=9333", f"--user-data-dir={prof}",
                           "--window-size=1200,900", "--no-first-run", "about:blank"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
try:
    for _ in range(50):
        try:
            tabs = json.load(urllib.request.urlopen("http://127.0.0.1:9333/json"))
            ws_url = [t for t in tabs if t["type"] == "page"][0]["webSocketDebuggerUrl"]
            break
        except Exception:
            time.sleep(0.2)
    host, path = ws_url[5:].split("/", 1)
    h, p = host.split(":")
    sock = socket.create_connection((h, int(p)))
    key = base64.b64encode(os.urandom(16)).decode()
    sock.send(f"GET /{path} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n".encode())
    buf = b""
    while b"\r\n\r\n" not in buf:
        buf += sock.recv(4096)
    rest = buf.split(b"\r\n\r\n", 1)[1]
    seq = [0]

    def recv_exact(n):
        nonlocal_rest = state["rest"]
        while len(nonlocal_rest) < n:
            nonlocal_rest += sock.recv(1 << 16)
        state["rest"] = nonlocal_rest[n:]
        return nonlocal_rest[:n]

    state = {"rest": rest}

    def recv_frame():
        b1, b2 = recv_exact(2)
        n = b2 & 0x7F
        if n == 126:
            n = int.from_bytes(recv_exact(2), "big")
        elif n == 127:
            n = int.from_bytes(recv_exact(8), "big")
        return recv_exact(n)

    def send(method, **params):
        seq[0] += 1
        data = json.dumps({"id": seq[0], "method": method, "params": params}).encode()
        mask = os.urandom(4)
        hdr = bytes([0x81])
        n = len(data)
        hdr += bytes([0x80 | n]) if n < 126 else (bytes([0x80 | 126]) + n.to_bytes(2, "big") if n < 65536 else bytes([0x80 | 127]) + n.to_bytes(8, "big"))
        sock.send(hdr + mask + bytes(c ^ mask[i % 4] for i, c in enumerate(data)))
        while True:
            msg = json.loads(recv_frame())
            if msg.get("id") == seq[0]:
                return msg.get("result", msg)

    def js(expr):
        return send("Runtime.evaluate", expression=expr, returnByValue=True).get("result", {}).get("value")

    def go(url):
        send("Page.navigate", url=BASE + url if url.startswith("/") else url)
        wait()

    def wait():
        time.sleep(0.15)
        for _ in range(100):
            if js("document.readyState") == "complete":
                return
            time.sleep(0.05)

    def shot(name):
        data = send("Page.captureScreenshot", format="png", captureBeyondViewport=False)["data"]
        open(f"{OUT}/{name}.png", "wb").write(base64.b64decode(data))

    def fill_submit(fields, button):
        # remplit par des événements clavier réels, puis clique (sans JavaScript de page)
        for tid, val in fields.items():
            js(f"document.querySelector('[data-testid=\"{tid}\"]').focus()")
            js(f"document.querySelector('[data-testid=\"{tid}\"]').select && document.querySelector('[data-testid=\"{tid}\"]').select()")
            send("Input.insertText", text=val)
        box = js(f"(()=>{{const r=document.querySelector('[data-testid=\"{button}\"]').getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]}})()")
        js(f"document.querySelector('[data-testid=\"{button}\"]').scrollIntoView()")
        box = js(f"(()=>{{const r=document.querySelector('[data-testid=\"{button}\"]').getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]}})()")
        for t in ("mousePressed", "mouseReleased"):
            send("Input.dispatchMouseEvent", type=t, x=box[0], y=box[1], button="left", clickCount=1)
        time.sleep(0.3)
        wait()

    send("Page.enable")
    send("Runtime.enable")
    if NOJS:
        send("Emulation.setScriptExecutionDisabled", value=True)
    res = []

    def check(cond, label):
        res.append((bool(cond), label))
        print("ok  " if cond else "FAIL", label)

    go("/login")
    fill_submit({"login-email": "ana@example.test", "login-password": "motdepasse1"}, "login-submit")
    check(js("location.pathname") == "/", "connexion au clic")
    shot("accueil")
    fill_submit({"notebook-name": "Carnet du navigateur"}, "notebook-submit")
    check(js("location.pathname").startswith("/notebooks/"), "création de carnet au clic")
    fill_submit({"new-note-title": "Note du navigateur", "new-note-body": "ligne 1\nligne 2 <b>x</b>"}, "new-note-submit")
    check(js("location.pathname").startswith("/notes/"), "création de note au clic")
    check(js("document.querySelector('[data-testid=note-body]').innerText") == "ligne 1\nligne 2 <b>x</b>", "texte affiché avec ses sauts de ligne")
    fill_submit({"keyword-input": "Été"}, "keyword-submit")
    check(js("[...document.querySelectorAll('[data-testid=keyword]')].map(e=>e.dataset.word).join()") == "été", "mot-clé au clic")
    fill_submit({"edit-title": "Titre modifié"}, "edit-submit")
    check(js("document.querySelector('[data-testid=note-version]').dataset.version") == "2", "modification au clic")
    shot("note")
    fill_submit({"edit-title": ""}, "edit-submit")
    check(js("!!document.querySelector('[data-testid=form-error]')"), "titre vide : form-error au clic")
    shot("note-erreur")
    go("/notebooks/1")
    shot("carnet")
    go("/notebooks/1/members")
    shot("membres")
    go("/search?q=jardin")
    shot("recherche")
    go("/reminders")
    shot("rappels")
    js("document.querySelector('[data-testid=logout]').click()") if not NOJS else None
    if NOJS:
        box = js("(()=>{const r=document.querySelector('[data-testid=logout]').getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()")
        for t in ("mousePressed", "mouseReleased"):
            send("Input.dispatchMouseEvent", type=t, x=box[0], y=box[1], button="left", clickCount=1)
    time.sleep(0.4)
    wait()
    check(js("location.pathname") == "/login", "déconnexion au clic")
    print(f"{sum(1 for c, _ in res if c)}/{len(res)} ({'sans' if NOJS else 'avec'} JavaScript)")
finally:
    chrome.terminate()
    chrome.wait(timeout=10)

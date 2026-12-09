#!/usr/bin/env python3
"""Mise à jour sans coupure sous charge : compte les requêtes perdues.

Écrit une petite application dans un dossier temporaire, la sert avec
`lingot serve`, envoie un flot continu de requêtes (écritures et lectures sur
des connexions neuves, lectures sur des connexions gardées ouvertes), puis
déclenche `--updates` mises à jour successives par SIGUSR2. Chaque
mise à jour relance le même binaire (`<binaire> serve app --takeover`), qui
prend la main. À la fin : requêtes servies, requêtes en échec (objectif :
zéro), fenêtre d'attente de chaque passation (« new connections waited N
ms »), et contrôle que chaque écriture acquittée est dans la base.

    python3 scripts/upgrade-under-load.py target/release/lingot --port 8104
    python3 scripts/upgrade-under-load.py target/release/lingot --rows 1000000

Une connexion gardée ouverte que le serveur ferme au repos est rouverte et
sa requête renvoyée, comme le fait un navigateur pour un GET (RFC 9112,
9.3.1) ; ce n'est pas compté comme une erreur, mais c'est compté à part.
"""

import argparse
import http.client
import os
import re
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time

TOKEN = "upgrade-script-token"

SOURCE = """
table notes (id id primary key, n int not null);

action note(n int) as
begin
  insert into notes (n) values (:n);
end;
policy note: operator;
expose action note as post "/_t/note";

action noted(lo int, hi int) as
begin
  let c = select count(*) from notes x where x.n >= :lo and x.n < :hi;
  return :c as c;
end;
policy noted: operator;
expose action noted as post "/_t/noted";

page "/login" () render "login.html";
"""


def write_app(root, port):
    app = os.path.join(root, "app")
    os.makedirs(os.path.join(app, "templates"))
    with open(os.path.join(app, "lingot.toml"), "w") as f:
        f.write(
            f'name = "upgrade"\n[server]\nport = {port}\n[auth]\nlogin_page = "/login"\n'
            f'[data]\npath = "data/upgrade.redb"\n'
            f'[operator]\ntoken_env = "UPGRADE_TOKEN"\nheader = "X-Token"\n'
        )
    with open(os.path.join(app, "app.lingot"), "w") as f:
        f.write(SOURCE)
    with open(os.path.join(app, "templates", "login.html"), "w") as f:
        f.write("<p>login</p>")


def seed(binary, root, rows):
    """Remplit la base par `lingot import` (n négatifs, hors des fils)."""
    csv = os.path.join(root, "seed")
    os.makedirs(csv)
    with open(os.path.join(csv, "notes.csv"), "w") as f:
        f.write("id,n\n")
        for i in range(rows):
            f.write(f"{i + 1},{-1 - i}\n")
    subprocess.run([binary, "import", "app", "--dir", csv], cwd=root, check=True, stdout=subprocess.DEVNULL)


class Tally:
    def __init__(self):
        self.lock = threading.Lock()
        self.ok = 0
        self.failed = 0
        self.retried = 0
        self.errors = []

    def good(self):
        with self.lock:
            self.ok += 1

    def bad(self, what):
        with self.lock:
            self.failed += 1
            if len(self.errors) < 20:
                self.errors.append(what)


def post(port, path, body):
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=30)
    try:
        c.request("POST", path, body, {"Content-Type": "application/json", "X-Token": TOKEN, "Connection": "close"})
        r = c.getresponse()
        return r.status, r.read()
    finally:
        c.close()


def writer(port, t, stop, tally, acked):
    n = 0
    while not stop.is_set():
        try:
            status, body = post(port, "/_t/note", '{"n":%d}' % (t * 1_000_000 + n))
            if status == 200:
                n += 1
                tally.good()
            else:
                tally.bad(f"write: {status} {body[:80]!r}")
        except Exception as e:  # noqa: BLE001
            tally.bad(f"write: {e!r}")
    acked[t] = n


def reader(port, stop, tally):
    while not stop.is_set():
        c = http.client.HTTPConnection("127.0.0.1", port, timeout=30)
        try:
            c.request("GET", "/login", headers={"Connection": "close"})
            r = c.getresponse()
            r.read()
            tally.good() if r.status == 200 else tally.bad(f"read: {r.status}")
        except Exception as e:  # noqa: BLE001
            tally.bad(f"read: {e!r}")
        finally:
            c.close()


def kept(port, stop, tally):
    c = None
    while not stop.is_set():
        reused = c is not None
        if c is None:
            c = http.client.HTTPConnection("127.0.0.1", port, timeout=30)
        try:
            c.request("GET", "/login")
            r = c.getresponse()
            r.read()
            tally.good() if r.status == 200 else tally.bad(f"kept: {r.status}")
            if r.will_close:
                c.close()
                c = None
        except (http.client.RemoteDisconnected, ConnectionResetError, BrokenPipeError) as e:
            c.close()
            c = None
            if reused:
                # Connexion au repos fermée par le serveur : renvoyée.
                with tally.lock:
                    tally.retried += 1
            else:
                tally.bad(f"kept: {e!r}")
        except Exception as e:  # noqa: BLE001
            c.close()
            c = None
            tally.bad(f"kept: {e!r}")


def wait_line(log, pattern, since, limit=60):
    """Attend `pattern` dans le journal après la position `since`."""
    end = time.time() + limit
    while time.time() < end:
        with open(log) as f:
            f.seek(since)
            m = re.search(pattern, f.read())
        if m:
            return m
        time.sleep(0.01)
    sys.exit(f"never saw {pattern!r}:\n{open(log).read()}")


def alive(pid):
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("binary")
    ap.add_argument("--port", type=int, default=8104)
    ap.add_argument("--updates", type=int, default=5)
    ap.add_argument("--writers", type=int, default=4)
    ap.add_argument("--readers", type=int, default=4)
    ap.add_argument("--kept", type=int, default=2)
    ap.add_argument("--rows", type=int, default=0, help="rows imported before serving")
    ap.add_argument("--interval", type=float, default=1.0, help="seconds between two updates")
    args = ap.parse_args()
    binary = os.path.abspath(args.binary)
    root = tempfile.mkdtemp(prefix="lingot-upgrade-")
    write_app(root, args.port)
    if args.rows:
        seed(binary, root, args.rows)
    log = os.path.join(root, "serve.log")
    env = dict(os.environ, UPGRADE_TOKEN=TOKEN, LINGOT_LOG="off")
    with open(log, "w") as out:
        proc = subprocess.Popen([binary, "serve", "app"], cwd=root, env=env, stdout=subprocess.DEVNULL, stderr=out)
    pid = proc.pid
    wait_line(log, r"lingot: serving", 0)
    size = os.path.getsize(os.path.join(root, "data", "upgrade.redb"))
    stop, tally, acked = threading.Event(), Tally(), {}
    threads = [threading.Thread(target=writer, args=(args.port, t, stop, tally, acked)) for t in range(args.writers)]
    threads += [threading.Thread(target=reader, args=(args.port, stop, tally)) for _ in range(args.readers)]
    threads += [threading.Thread(target=kept, args=(args.port, stop, tally)) for _ in range(args.kept)]
    for t in threads:
        t.start()
    windows = []
    try:
        time.sleep(args.interval)
        for _ in range(args.updates):
            since = os.path.getsize(log)
            os.kill(pid, signal.SIGUSR2)
            m = wait_line(log, r"lingot: handed over to process (\d+)", since)
            new = int(m.group(1))
            w = wait_line(log, r"new connections waited (\d+) ms", since)
            windows.append(int(w.group(1)))
            while alive(pid):
                if pid == proc.pid:
                    proc.poll()
                time.sleep(0.005)
            pid = new
            time.sleep(args.interval)
    finally:
        stop.set()
        for t in threads:
            t.join()
    stored = []
    for t, n in sorted(acked.items()):
        status, body = post(args.port, "/_t/noted", '{"lo":%d,"hi":%d}' % (t * 1_000_000, t * 1_000_000 + n))
        stored.append(int(re.search(rb'"c":(\d+)', body).group(1)))
    os.kill(pid, signal.SIGTERM)
    while alive(pid):
        time.sleep(0.01)
    lost = sum(acked.values()) - sum(stored)
    print(f"data file: {size} bytes, {args.rows} rows imported")
    print(f"updates: {len(windows)}; new connections waited (ms): {windows}; max {max(windows) if windows else 0} ms")
    print(f"requests answered: {tally.ok}; failed: {tally.failed}; idle kept-alive connections reopened: {tally.retried}")
    print(f"acknowledged writes: {sum(acked.values())}; missing from the data file: {lost}")
    for e in tally.errors:
        print("  ", e)
    repaired = "not closed cleanly" in open(log).read()
    print(f"data file repaired at a start: {repaired}")
    shutil.rmtree(root, ignore_errors=True)
    sys.exit(1 if tally.failed or lost or repaired else 0)


if __name__ == "__main__":
    main()

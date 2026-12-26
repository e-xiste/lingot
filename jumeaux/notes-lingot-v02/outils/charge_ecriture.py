#!/usr/bin/env python3
"""Écritures sous charge : charge_ecriture.py <base> <secondes> <connexions> <jeton> <premier id> <dernier id>
Chaque connexion modifie ses propres notes (PUT /api/notes/{id}, version suivie)."""
import asyncio
import json
import sys
import time
from urllib.parse import urlsplit

base, secs, conns, tok, lo, hi = sys.argv[1], float(sys.argv[2]), int(sys.argv[3]), sys.argv[4], int(sys.argv[5]), int(sys.argv[6])
u = urlsplit(base)
lat, codes = [], {}


async def call(r, w, method, path, body=None):
    data = json.dumps(body).encode() if body is not None else b""
    req = (f"{method} {path} HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {tok}\r\n"
           + (f"Content-Type: application/json\r\nContent-Length: {len(data)}\r\n" if body is not None else "") + "\r\n").encode() + data
    w.write(req)
    await w.drain()
    head = await r.readuntil(b"\r\n\r\n")
    status = int(head.split(b" ", 2)[1])
    n = 0
    for line in head.split(b"\r\n"):
        if line.lower().startswith(b"content-length:"):
            n = int(line.split(b":")[1])
    return status, await r.readexactly(n)


async def worker(i):
    r, w = await asyncio.open_connection(u.hostname, u.port)
    ids = list(range(lo + i, hi + 1, conns))
    versions = {}
    end = time.perf_counter() + secs
    k = 0
    while time.perf_counter() < end:
        nid = ids[k % len(ids)]
        k += 1
        if nid not in versions:
            st, b = await call(r, w, "GET", f"/api/notes/{nid}")
            versions[nid] = json.loads(b)["version"]
        t = time.perf_counter()
        st, b = await call(r, w, "PUT", f"/api/notes/{nid}", {"title": f"Titre {k}", "body": f"Texte modifié {k} " * 20, "version": versions[nid]})
        lat.append(time.perf_counter() - t)
        codes[st] = codes.get(st, 0) + 1
        if st == 200:
            versions[nid] = json.loads(b)["version"]
    w.close()


async def main():
    t = time.perf_counter()
    await asyncio.gather(*(worker(i) for i in range(conns)))
    return time.perf_counter() - t


el = asyncio.run(main())
lat.sort()
pc = lambda q: lat[min(len(lat) - 1, int(q * len(lat)))] * 1000
print(f"{len(lat)} PUT en {el:.1f} s : {len(lat) / el:.0f} écritures/s ; p50 {pc(.5):.2f} ms, p90 {pc(.9):.2f} ms, p99 {pc(.99):.2f} ms, max {lat[-1] * 1000:.1f} ms ; statuts {codes}")

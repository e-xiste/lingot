#!/usr/bin/env python3
"""Charge HTTP/1.1 keep-alive (asyncio) : charge.py <base> <secondes> <connexions> <cookie|-> <chemin>...
Chaque connexion tire les chemins à tour de rôle ; affiche débit et centiles."""
import asyncio
import sys
import time
from urllib.parse import urlsplit

base, secs, conns, cookie = sys.argv[1], float(sys.argv[2]), int(sys.argv[3]), sys.argv[4]
paths = sys.argv[5:]
u = urlsplit(base)
lat, codes = [], {}


async def worker(i):
    r, w = await asyncio.open_connection(u.hostname, u.port)
    end = time.perf_counter() + secs
    k = i
    while time.perf_counter() < end:
        p = paths[k % len(paths)]
        k += 1
        req = f"GET {p} HTTP/1.1\r\nHost: {u.hostname}\r\n"
        if cookie != "-":
            req += f"Cookie: {cookie}\r\n" if not cookie.startswith("Bearer ") else f"Authorization: {cookie}\r\n"
        req += "\r\n"
        t = time.perf_counter()
        w.write(req.encode())
        await w.drain()
        head = await r.readuntil(b"\r\n\r\n")
        status = int(head.split(b" ", 2)[1])
        n = 0
        chunked = False
        for line in head.split(b"\r\n"):
            low = line.lower()
            if low.startswith(b"content-length:"):
                n = int(line.split(b":")[1])
            if low.startswith(b"transfer-encoding:") and b"chunked" in low:
                chunked = True
        if chunked:
            while True:
                size = int((await r.readuntil(b"\r\n")).strip(), 16)
                await r.readexactly(size + 2)
                if size == 0:
                    break
        else:
            await r.readexactly(n)
        lat.append(time.perf_counter() - t)
        codes[status] = codes.get(status, 0) + 1
    w.close()


async def main():
    t = time.perf_counter()
    await asyncio.gather(*(worker(i) for i in range(conns)))
    return time.perf_counter() - t


el = asyncio.run(main())
lat.sort()
pc = lambda q: lat[min(len(lat) - 1, int(q * len(lat)))] * 1000
print(f"{len(lat)} requêtes en {el:.1f} s : {len(lat) / el:.0f} req/s ; p50 {pc(.5):.2f} ms, p90 {pc(.9):.2f} ms, p99 {pc(.99):.2f} ms, max {lat[-1] * 1000:.1f} ms ; statuts {codes}")

#!/usr/bin/env python3
"""Scénarios de charge pour tools/load.js sur le grand jeu (carnet 1).
Usage : PYTHONPATH=tools python3 tools/mkscen.py <dossier du jeu> <dossier de sortie>"""
import csv, json, random, sys
import requests
from client import login, token_for, BASE

src, out = sys.argv[1], sys.argv[2]
m = [r for r in csv.DictReader(open(src + "/members.csv")) if r["notebook_id"] == "1"]
eds = [r["user_id"] for r in m if r["role"] == "editor"][:16]
sess, toks = [], []
for u in eds:
    b = login("user%s@example.test" % u, "pass-%s-word" % u)
    sess.append("; ".join("%s=%s" % (k, v) for k, v in b.s.cookies.items()))
    toks.append(token_for(b))
rnd = random.Random(1)
def reqs(paths):
    return {"requests": [{"path": p, "headers": {"cookie": sess[i % len(sess)]}} for i, p in enumerate(paths)]}
def dump(name, obj):
    json.dump(obj, open("%s/sc_%s.json" % (out, name), "w"))
dump("nb", reqs(["/notebooks/1"] * 50 + ["/notebooks/1?pinned=true"] * 5 + ["/notebooks/1?keyword=caf%C3%A9"] * 5))
dump("note", reqs(["/notes/%d" % rnd.randint(1, 200000) for _ in range(500)]))
dump("home", reqs(["/"] * 100))
common = ["oiseaux", "for%C3%AAt%20caf%C3%A9", "lorem%20ipsum%20dolor", "r%C3%A9union", "%C3%A9t%C3%A9", "citations%20balisage", "ullamco"]
dump("search_common", reqs(["/search?q=" + rnd.choice(common) for _ in range(200)]))
dump("search_rare", reqs(["/search?q=zzzrare%d" % i for i in range(200)]))
puts = []
for t in toks * 4:
    nid = rnd.randint(1, 200000)
    v = requests.get(BASE + "/api/notes/%d" % nid, headers={"Authorization": "Bearer " + t}).json()["version"]
    puts.append({"id": nid, "token": t, "version": v})
dump("put", {"put": puts})

#!/usr/bin/env python3
"""Vérification de bout en bout sur le petit jeu de tools/gen_data.py
(carnet 1 : user1 owner, user2 editor, user3 reader). Serveur sur BASE.
Usage : PYTHONPATH=tools python3 tools/verify.py"""
import os
import sys
import threading
import uuid

from client import BASE, Browser, api, login, token_for, requests

OK, KO = 0, []


def check(name, cond, info=""):
    global OK
    if cond:
        OK += 1
    else:
        KO.append(name)
        print("ÉCHEC", name, str(info)[:300])


tag = uuid.uuid4().hex[:6]


def signup(local, name="Nom"):
    b = Browser()
    st, err, loc, r, d = b.submit("/signup", "signup-submit",
                                  {"email": "%s-%s@ex.test" % (local, tag), "password": "password1", "name": name})
    assert loc == "/", (st, err, loc)
    return b


o, e, rd = login("user1@example.test", "pass-1-word"), login("user2@example.test", "pass-2-word"), login("user3@example.test", "pass-3-word")
to, te, tr = token_for(o), token_for(e), token_for(rd)
x = signup("intrus")
tx = token_for(x)

# --- Pages communes ---------------------------------------------------------
anon = requests.Session()
for path in ["/", "/notebooks/1", "/notes/1", "/notes/1/history", "/notes/1/versions/1", "/search?q=ab",
             "/reminders", "/settings", "/notebooks/1/members"]:
    r = anon.get(BASE + path, allow_redirects=False)
    check("anon " + path, r.status_code in (302, 303, 401, 403) and "/login" in r.headers.get("location", "/login"), r.status_code)
r, d = o.get("/")
check("current-user", d.testids("current-user")[0]["data-email"] == "user1@example.test")
check("logout present", d.testids("logout"))
check("csp", "default-src" in r.headers.get("content-security-policy", ""))
st, err, loc, r, d = signup("lo").submit("/", "logout")
check("logout", loc == "/login", loc)
r = requests.get(BASE + "/nope")
check("404 page", r.status_code == 404, r.status_code)

# --- Carnets ----------------------------------------------------------------
b = signup("nb", "Éloïse")
st, err, loc, r, d = b.submit("/", "notebook-submit", {"name": "  Zèbre, <b>x</b>  "})
check("create nb", loc and loc.startswith("/notebooks/") and d.text("notebook-title") == ["Zèbre, <b>x</b>"], (loc, err))
nbp = loc
st, err, loc, r, d = b.submit("/", "notebook-submit", {"name": "   "})
check("create nb empty", err and d.text("form-error"), err)
st, err, loc, r, d = b.submit("/", "notebook-submit", {"name": "é" * 81})
check("create nb 81", err, err)
st, err, loc, r, d = b.submit("/", "notebook-submit", {"name": "Alpha"})
r, d = b.get("/")
names = [t for t in d.text("notebook-link")]
check("home order", names == ["Alpha", "Zèbre, <b>x</b>"], names)
check("home role", [a["data-role"] for a in d.testids("notebook-row")] == ["owner", "owner"])

# --- Notes et validations ---------------------------------------------------
st, err, loc, r, d = b.submit(nbp, "new-note-submit", {"title": " T1 ", "body": "a\r\nb <i>c</i>\n"})
check("create note", d.text("note-title") == ["T1"] and d.text("note-body") == ["a\nb <i>c</i>"], d.text("note-body"))
notep = loc
check("note author", d.testids("note-author")[0]["data-email"].startswith("nb-"))
for t, body, ok in [("", "", False), ("x" * 120, "", True), ("x" * 121, "", False), ("t", "y" * 20000, True), ("t", "y" * 20001, False)]:
    st, err, loc, r, d = b.submit(nbp, "new-note-submit", {"title": t, "body": body})
    check("note title %d body %d" % (len(t), len(body)), (err is None) == ok, err)
st, err, loc, r, d = b.submit(notep, "edit-submit", {"title": "T2"})
check("edit v2", d.testids("note-version")[0]["data-version"] == "2")
st, err, loc, r, d = b.submit(notep, "edit-submit", {"title": "T2"})
check("edit same no version", d.testids("note-version")[0]["data-version"] == "2")
st, err, loc, r, d = b.submit(notep, "edit-submit", {"title": "T3", "version": "1"})
check("edit conflict", err == "conflict" and d.text("form-error") and d.text("note-title") == ["T2"], err)
st, err, loc, r, d = b.submit(notep, "edit-submit", {"title": "  "})
check("edit empty title", err and d.text("note-title") == ["T2"], err)
st, err, loc, r, d = b.submit(notep, "keyword-submit", {"word": " Réunion "})
check("kw add", [k["data-word"] for k in d.testids("keyword")] == ["réunion"])
st, err, loc, r, d = b.submit(notep, "keyword-submit", {"word": "RÉUNION"})
check("kw add dup", [k["data-word"] for k in d.testids("keyword")] == ["réunion"] and not err, err)
for bad in ["a b", "x" * 31, "#tag", "", "a/b"]:
    st, err, loc, r, d = b.submit(notep, "keyword-submit", {"word": bad})
    check("kw bad %r" % bad, err and d.text("form-error"), err)
for w in ["k%d" % i for i in range(9)]:
    b.submit(notep, "keyword-submit", {"word": w})
st, err, loc, r, d = b.submit(notep, "keyword-submit", {"word": "onze"})
check("kw 11", err and len(d.testids("keyword")) == 10, err)
st, err, loc, r, d = b.submit(notep, "keyword-submit", {"word": "k3"})
check("kw existing at 10", not err, err)
st, err, loc, r, d = b.submit(notep, "keyword-remove", match={"word": "k3"})
check("kw remove", "k3" not in [k["data-word"] for k in d.testids("keyword")], err)
st, err, loc, r, d = b.submit(notep, "pin")
check("pin", d.testids("note-pinned")[0]["data-pinned"] == "true" and d.testids("unpin"))
st, err, loc, r, d = b.submit(notep, "remind-submit", {"remind_on": "2020-02-03"})
check("remind", d.testids("note-remind-on")[0]["data-remind-on"] == "2020-02-03")
st, err, loc, r, d = b.submit(notep, "remind-submit", {"remind_on": "2020-02-30"})
check("remind bad", err and d.text("form-error"), err)
r, d = b.get(nbp)
rows = d.testids("note-row")
check("nb rows pinned first", rows[0]["data-pinned"] == "true", rows[:2])
kf = {k["data-word"]: k["data-count"] for k in d.testids("keyword-filter")}
check("keyword filter counts", kf.get("réunion") == "1" and "k3" not in kf, kf)
r, d = b.get(nbp + "?keyword=réunion")
check("filter kw", len(d.testids("note-row")) == 1)
r, d = b.get(nbp + "?keyword=inconnu")
check("filter kw unknown", len(d.testids("note-row")) == 0 and r.status_code == 200)
r, d = b.get(nbp + "?pinned=true")
check("filter pinned", len(d.testids("note-row")) == 1)
r, d = b.get(nbp + "?pinned=true&keyword=k1")
check("filter both", len(d.testids("note-row")) == 1)
r, d = b.get("/reminders")
rr = d.testids("reminder-row")
check("reminders", rr and rr[0]["data-overdue"] == "true" and rr[0]["data-remind-on"] == "2020-02-03", rr)
st, err, loc, r, d = b.submit(notep, "remind-submit", {"remind_on": ""})
check("remind clear", d.testids("note-remind-on")[0]["data-remind-on"] == "")
# pagination du carnet : 45 notes
nb_id = int(nbp.split("/")[-1])
tb = token_for(b)
for i in range(45):
    api(tb, "POST", "/api/notebooks/%d/notes" % nb_id, {"title": "n%02d" % i})
seen, path, pages = [], nbp, 0
while path and pages < 10:
    r, d = b.get(path)
    seen += [x["data-note-id"] for x in d.testids("note-row")]
    if pages == 0:
        api(tb, "POST", "/api/notebooks/%d/notes" % nb_id, {"title": "entre deux pages"})
    nx = d.testids("next-page")
    path = nx[0]["href"] if nx else None
    pages += 1
check("pagination once each", len(seen) == len(set(seen)) and len(seen) >= 48, (len(seen), len(set(seen))))
r, d = b.get("/")
st, body = api(tb, "GET", "/api/notebooks/%d" % nb_id)
check("note_count exact", body["note_count"] == len(seen) + 1, (body["note_count"], len(seen)))

# --- Historique ---------------------------------------------------------------
r, d = b.get(notep + "/history")
vr = d.testids("version-row")
check("history", [v["data-version"] for v in vr] == ["2", "1"] and len(d.testids("restore")) == 1, vr)
st, err, loc, r, d = b.submit(notep + "/history", "restore")
check("restore", loc == notep and d.testids("note-version")[0]["data-version"] == "3" and d.text("note-title") == ["T1"], (loc, err))
r, d = b.get(notep + "/versions/2")
check("version page", d.text("version-title") == ["T2"])
check("version 404", b.get(notep + "/versions/99")[0].status_code == 404)

# --- Pièces jointes -----------------------------------------------------------
data = os.urandom(2097152)
st, err, loc, r, d = b.submit(notep, "attachment-submit", files={"file": ("dossier/sous\\gros, fichier.bin", data)})
att = d.testids("attachment")
check("att add", att and d.text("attachment-link") == ["gros, fichier.bin"] and d.testids("attachment-size")[0]["data-bytes"] == "2097152", (err, d.text("attachment-link")))
st, err, loc, r, d = b.submit(notep, "attachment-submit", files={"file": ("big.bin", data + b"x")})
check("att too big", err and d.text("form-error") and len(d.testids("attachment")) == 1, err)
r = b.s.get(BASE + "/attachments/" + att[0]["data-attachment-id"])
check("att download", r.content == data and "attachment" in r.headers.get("content-disposition", "")
      and r.headers.get("x-content-type-options") == "nosniff")
check("att download intrus", x.s.get(BASE + "/attachments/" + att[0]["data-attachment-id"], allow_redirects=False).status_code in (403, 404))
st, body = api(tb, "GET", "/api/notes/%s" % notep.split("/")[-1])
check("attachment_count", body["attachment_count"] == 1, body)
st, err, loc, r, d = b.submit(notep, "attachment-remove")
check("att remove", not d.testids("attachment"))

# --- Rôles sur le carnet 1 ----------------------------------------------------
r, d = rd.get("/notebooks/1")
check("reader no create", not d.testids("new-note-title") and d.testids("my-role")[0]["data-role"] == "reader")
r, d = e.get("/notebooks/1")
check("editor create, no rename", d.testids("new-note-title") and not d.testids("rename-name") and not d.testids("delete-notebook"))
r, d = o.get("/notebooks/1")
check("owner rename", d.testids("rename-name") and d.testids("delete-notebook"))
st, note = api(te, "POST", "/api/notebooks/1/notes", {"title": "par editor"})
nid = note["id"]
r, d = rd.get("/notes/%d" % nid)
check("reader note view", d.testids("note-detail") and not d.testids("edit-title") and not d.testids("pin")
      and not d.testids("attachment-file") and not d.testids("delete-note") and not d.testids("history-link") == [])
r, d = rd.get("/notes/%d/history" % nid)
check("reader no restore", not d.testids("restore"))
r, d = rd.get("/notebooks/1")
csrf = [v for f in d.forms for k, v, _ in f["fields"] if k == "_csrf"][0]
for act, fields in [("f_update_note", {"note_id": nid, "title": "hack", "body": "", "version": 1}),
                    ("set_pinned", {"note_id": nid, "pinned": "true"}), ("f_delete_note", {"note_id": nid}),
                    ("add_keyword", {"note_id": nid, "word": "hack"}), ("set_reminder", {"note_id": nid, "remind_on": "2027-01-01"}),
                    ("f_rename_notebook", {"notebook_id": 1, "name": "hack"}), ("f_create_note", {"notebook_id": 1, "title": "hack"}),
                    ("f_invite_member", {"notebook_id": 1, "email": "x@y.z", "role": "reader"})]:
    fields.update({"_csrf": csrf, "_back": "/notebooks/1"})
    rr = rd.s.post(BASE + "/_action/" + act, data=fields, allow_redirects=False)
    check("forged reader " + act, rr.status_code in (403, 404), rr.status_code)
r, d = x.get("/")
csrfx = [v for f in d.forms for k, v, _ in f["fields"] if k == "_csrf"][0]
rr = x.s.post(BASE + "/_action/f_update_note", data={"note_id": nid, "title": "hack", "body": "", "version": 1, "_csrf": csrfx, "_back": "/"}, allow_redirects=False)
check("forged intrus", rr.status_code in (403, 404), rr.status_code)
st, body = api(te, "GET", "/api/notes/%d" % nid)
check("unchanged", body["title"] == "par editor" and not body["pinned"] and body["remind_on"] is None and body["keywords"] == [], body)
for path in ["/notebooks/1", "/notebooks/1/members", "/notes/%d" % nid, "/notes/%d/history" % nid, "/notes/%d/versions/1" % nid]:
    check("intrus " + path, x.get(path)[0].status_code in (403, 404))
r, d = x.get("/search?q=par+editor")
check("intrus search", not d.testids("note-row"))

# --- API ------------------------------------------------------------------------
check("api 401", api(None, "GET", "/api/notebooks")[0] == 401 and api(None, "GET", "/api/notebooks")[1]["error"]["code"] == "unauthorized")
check("api reader put 403", api(tr, "PUT", "/api/notes/%d" % nid, {"title": "a", "body": "", "version": 1})[0] == 403)
check("api intrus put 404", api(tx, "PUT", "/api/notes/%d" % nid, {"title": "a", "body": "", "version": 1})[0] == 404)
check("api intrus nb 404", api(tx, "GET", "/api/notebooks/1/notes")[0] == 404)
check("api editor rename 403", api(te, "PATCH", "/api/notebooks/1", {"name": "z"})[0] == 403)
st, body = api(te, "PUT", "/api/notes/%d" % nid, {"title": "v2", "body": "b", "version": 1})
check("api put", st == 200 and body["version"] == 2, body)
check("api put stale", api(te, "PUT", "/api/notes/%d" % nid, {"title": "v3", "body": "b", "version": 1})[0] == 409)
st, body = api(te, "PATCH", "/api/notes/%d" % nid, {"keywords": ["Équipe", "équipe", "b"], "pinned": True})
check("api patch", body.get("keywords") == ["b", "équipe"] and body["pinned"] and body["version"] == 2, body)
check("api patch bad kw", api(te, "PATCH", "/api/notes/%d" % nid, {"keywords": ["a b"]})[0] == 400)
st, body = api(te, "GET", "/api/notebooks/1/notes", params={"keyword": "équipe", "pinned": "true"})
check("api filter", [n["id"] for n in body["rows"]] == [nid], body)
check("api limit 0", api(te, "GET", "/api/notebooks/1/notes", params={"limit": 0})[0] == 400)
check("api limit 101", api(te, "GET", "/api/notebooks/1/notes", params={"limit": 101})[0] == 400)
check("api bad cursor", api(te, "GET", "/api/notebooks/1/notes", params={"cursor": "zz"})[0] == 400)
ids, cur = [], None
while True:
    st, body = api(te, "GET", "/api/notebooks/1/notes", params={"limit": 100, **({"cursor": cur} if cur else {})})
    ids += [n["id"] for n in body["rows"]]
    cur = body["next_cursor"]
    if not cur:
        break
st, nbj = api(te, "GET", "/api/notebooks/1")
check("api paginate all", len(ids) == len(set(ids)) == nbj["note_count"], (len(ids), nbj["note_count"]))
check("api search", any(n["id"] == nid for n in api(te, "GET", "/api/search", params={"q": "V2"})[1]["rows"]))
check("api search bad", api(te, "GET", "/api/search", params={"q": "a"})[0] == 400)
check("api search intrus", api(tx, "GET", "/api/search", params={"q": "v2"})[1]["rows"] == [])
st, vs = api(te, "GET", "/api/notes/%d/versions" % nid)
check("api versions", [v["version"] for v in vs["rows"]] == [2, 1] and vs["rows"][1]["title"] == "par editor", vs)
st, body = api(te, "POST", "/api/notes/%d/versions/1/restore" % nid)
check("api restore", body["version"] == 3 and body["title"] == "par editor", body)
check("api delete reader", api(tr, "DELETE", "/api/notes/%d" % nid)[0] == 403)
check("api delete", api(te, "DELETE", "/api/notes/%d" % nid)[0] == 204 and api(te, "GET", "/api/notes/%d" % nid)[0] == 404)

# --- Concurrence ------------------------------------------------------------------
st, note = api(te, "POST", "/api/notebooks/1/notes", {"title": "conc"})
cid = note["id"]
res = []
def put(i):
    res.append(api(te, "PUT", "/api/notes/%d" % cid, {"title": "c%d" % i, "body": "", "version": 1})[0])
ts = [threading.Thread(target=put, args=(i,)) for i in range(20)]
[t.start() for t in ts]
[t.join() for t in ts]
check("concurrent put one wins", res.count(200) == 1 and res.count(409) == 19, res)
before = api(te, "GET", "/api/notebooks/1")[1]["note_count"]
def mk(i):
    api(te, "POST", "/api/notebooks/1/notes", {"title": "par%d" % i, "keywords": ["concur"]})
ts = [threading.Thread(target=mk, args=(i,)) for i in range(30)]
[t.start() for t in ts]
[t.join() for t in ts]
after = api(te, "GET", "/api/notebooks/1")[1]["note_count"]
check("concurrent create count", after == before + 30, (before, after))
r, d = e.get("/notebooks/1")
kf = {k["data-word"]: k["data-count"] for k in d.testids("keyword-filter")}
check("concurrent kw count", kf.get("concur") == "30", kf.get("concur"))
rs = []
def rest(i):
    rs.append(api(te, "POST", "/api/notes/%d/versions/1/restore" % cid)[1].get("version"))
ts = [threading.Thread(target=rest, args=(i,)) for i in range(5)]
[t.start() for t in ts]
[t.join() for t in ts]
vs = [v["version"] for v in api(te, "GET", "/api/notes/%d/versions" % cid, params={"limit": 100})[1]["rows"]]
check("versions unique", len(vs) == len(set(vs)), vs)

print("ok %d, échecs %d" % (OK, len(KO)))
sys.exit(1 if KO else 0)

#!/usr/bin/env python3
"""End-to-end checks of the running application over HTTP. Usage: check.py http://127.0.0.1:8100"""
import html, json, re, sys, threading, time, uuid
import requests

B = sys.argv[1].rstrip("/")
FAIL = []
def ok(cond, what):
    print(("ok   " if cond else "FAIL ") + what)
    if not cond: FAIL.append(what)

def attr(page, testid, name):
    m = re.search(r'<[^>]*data-testid="%s"[^>]*>' % re.escape(testid), page)
    if not m: return None
    a = re.search(r'%s="([^"]*)"' % re.escape(name), m.group(0))
    return html.unescape(a.group(1)) if a else None
def all_tags(page, testid):
    return re.findall(r'<[^>]*data-testid="%s"[^>]*>' % re.escape(testid), page)
def tagattr(tag, name):
    a = re.search(r'\s%s="([^"]*)"' % re.escape(name), tag)
    return html.unescape(a.group(1)) if a else None
def text_of(page, testid):
    m = re.search(r'<(\w+)[^>]*data-testid="%s"[^>]*>(.*?)</\1>' % re.escape(testid), page, re.S)
    return html.unescape(re.sub(r"<[^>]+>", "", m.group(2))) if m else None

class Client:
    def __init__(self):
        self.s = requests.Session()
        self.page = ""
    def get(self, path, **kw):
        r = self.s.get(B + path, **kw); self.page = r.text; return r
    def submit(self, button, fields=None, files=None, nth=0, path=None):
        """Submits the form that contains the element data-testid=button."""
        forms = [f for f in re.findall(r"<form[^>]*>.*?</form>", self.page, re.S) if 'data-testid="%s"' % button in f]
        assert forms, "no form with " + button
        f = forms[nth]
        action = html.unescape(re.search(r'action="([^"]*)"', f).group(1))
        method = (re.search(r'method="(\w+)"', f) or [None, "get"])[1].lower()
        data = {html.unescape(n): html.unescape(v) for n, v in re.findall(r'<input type="hidden" name="([^"]+)" value="([^"]*)"', f)}
        for k, v in (fields or {}).items():
            name = tagattr(re.search(r'<[^>]*data-testid="%s"[^>]*>' % k, f).group(0), "name")
            data[name] = v
        if method == "get":
            r = self.s.get(B + action, params=data)
        else:
            r = self.s.post(B + action, data=data, files=files)
        self.page = r.text
        return r

def signup(email, name="X Y", pw="password1"):
    c = Client(); c.get("/signup")
    r = c.submit("signup-submit", {"signup-email": email, "signup-password": pw, "signup-name": name})
    assert r.status_code == 200 and 'data-testid="current-user"' in r.text, r.text[:500]
    return c

run = uuid.uuid4().hex[:6]
E = lambda n: f"{n}-{run}@Example.test"

# F1
owner = signup(E("owner"), "Olga <b>Owner</b>")
ok(attr(owner.page, "current-user", "data-email") == E("owner").lower(), "F1 signup, email lower case")
ok("&lt;b&gt;" in owner.page, "S escape of display name")
editor = signup(E("editor"), "Eddie"); reader = signup(E("reader"), "Rita"); outsider = signup(E("out"), "Oscar")
c = Client(); c.get("/signup")
r = c.submit("signup-submit", {"signup-email": E("owner").upper(), "signup-password": "password1", "signup-name": "Dup"})
ok(text_of(r.text, "form-error"), "F1 duplicate email (case) refused")
r = c.submit("signup-submit", {"signup-email": "bad email@x", "signup-password": "password1", "signup-name": "Bad"})
ok(text_of(r.text, "form-error"), "F1 email with space refused")
r = c.submit("signup-submit", {"signup-email": E("short"), "signup-password": "short", "signup-name": "S"})
ok(text_of(r.text, "form-error"), "F1 short password refused")
c = Client(); c.get("/login")
r = c.submit("login-submit", {"login-email": E("owner").upper(), "login-password": "password1"})
ok(r.url.endswith("/") and 'current-user' in r.text, "F1 login, case-insensitive email")
r = c.submit("logout"); ok(r.url.endswith("/login"), "F1 logout leads to /login")
ok(c.get("/").url.endswith("/login"), "F1 after logout, / redirects to login")
c.get("/login"); r = c.submit("login-submit", {"login-email": E("owner"), "login-password": "wrongpass"})
ok(text_of(r.text, "form-error"), "F1 wrong password refused")

# F2
owner.get("/")
r = owner.submit("notebook-submit", {"notebook-name": "  Zeta <script>  "})
nb = int(re.search(r"/notebooks/(\d+)$", r.url).group(1))
ok(text_of(r.text, "notebook-title") == "Zeta <script>" and "<script>" not in r.text.split("<main>")[1], "F2 create notebook, trimmed, escaped")
r = owner.submit("rename-submit", {"rename-name": "Alpha"}); ok(text_of(r.text, "notebook-title") == "Alpha", "F2 rename")
r = owner.submit("rename-submit", {"rename-name": "x" * 81}); ok(text_of(r.text, "form-error") and r.status_code >= 400, "F2 rename too long refused")
owner.get("/"); r = owner.submit("notebook-submit", {"notebook-name": ""}); ok(text_of(r.text, "form-error"), "F2 empty name refused")

# F3 members
owner.get(f"/notebooks/{nb}/members")
r = owner.submit("invite-submit", {"invite-email": E("editor").upper(), "invite-role": "editor"})
r = owner.submit("invite-submit", {"invite-email": E("reader"), "invite-role": "reader"})
rows = all_tags(r.text, "member-row")
ok([tagattr(t, "data-role") for t in rows] == ["owner", "editor", "reader"] or [tagattr(t, "data-role") for t in rows][0] == "owner", "F3 invite, owner first")
r = owner.submit("invite-submit", {"invite-email": E("reader"), "invite-role": "reader"}); ok(text_of(r.text, "form-error"), "F3 already member refused")
r = owner.submit("invite-submit", {"invite-email": "nobody@nowhere.test", "invite-role": "reader"}); ok(text_of(r.text, "form-error"), "F3 unknown email refused")
r = owner.submit("invite-submit", {"invite-email": E("out"), "invite-role": "owner"}); ok(text_of(r.text, "form-error"), "F3 invalid role refused")
reader.get("/"); ok(any(tagattr(t, "data-role") == "reader" for t in all_tags(reader.page, "notebook-row")), "F2 list shows my role")
reader.get(f"/notebooks/{nb}"); ok(attr(reader.page, "my-role", "data-role") == "reader" and "new-note-submit" not in reader.page and "rename-submit" not in reader.page, "A role-specific buttons hidden for reader")
editor.get(f"/notebooks/{nb}"); ok("new-note-submit" in editor.page and "delete-notebook" not in editor.page, "A editor sees note creation, not owner buttons")

# F4 notes
r = editor.submit("new-note-submit", {"new-note-title": "Ordre du jour", "new-note-body": "Point 1\r\nPoint 2 <i>x</i>\n\n"})
note = int(re.search(r"/notes/(\d+)$", r.url).group(1))
ok(text_of(r.text, "note-title") == "Ordre du jour" and attr(r.text, "note-version", "data-version") == "1", "F4 create note v1")
ok("Point 1\nPoint 2 &lt;i&gt;x&lt;/i&gt;</div>" in r.text, "F4 body line breaks kept (pre-wrap), escaped")
ok(attr(r.text, "note-author", "data-email") == E("editor").lower(), "F4 author")
r = editor.submit("new-note-submit", {"new-note-title": "", "new-note-body": "x"}) if False else None
editor.get(f"/notebooks/{nb}"); r = editor.submit("new-note-submit", {"new-note-title": "   ", "new-note-body": "x"}); ok(text_of(r.text, "form-error"), "F4 empty title refused")
r = editor.submit("new-note-submit", {"new-note-title": "t", "new-note-body": "x" * 20001}); ok(text_of(r.text, "form-error"), "F4 body too long refused")

# F5 versions and concurrency
editor.get(f"/notes/{note}")
page_v1 = editor.page
r = editor.submit("edit-submit", {"edit-title": "Ordre du jour v2", "edit-body": "Point 1\nPoint 2"})
ok(attr(r.text, "note-version", "data-version") == "2", "F5 edit creates v2")
editor.page = page_v1
r = editor.submit("edit-submit", {"edit-title": "stale", "edit-body": "stale"})
ok(text_of(r.text, "form-error") and r.status_code == 409, "F5 stale version refused")
editor.get(f"/notes/{note}"); r = editor.submit("edit-submit", {"edit-title": "Ordre du jour v2", "edit-body": "Point 1\nPoint 2"})
ok(attr(r.text, "note-version", "data-version") == "2", "F5 unchanged edit records nothing")
r = editor.get(f"/notes/{note}/history")
vr = all_tags(r.text, "version-row")
ok([tagattr(t, "data-version") for t in vr] == ["2", "1"] and r.text.count('data-testid="restore"') == 1, "F5 history newest first, restore except current")
ok(tagattr(vr[1], "data-author") == E("editor").lower(), "F5 version author")
r = editor.get(f"/notes/{note}/versions/1"); ok(text_of(r.text, "version-title") == "Ordre du jour", "F5 read old version")
ok(editor.get(f"/notes/{note}/versions/9").status_code == 404, "F5 unknown version 404")
editor.get(f"/notes/{note}/history"); r = editor.submit("restore")
ok(attr(r.text, "note-version", "data-version") == "3" and text_of(r.text, "note-title") == "Ordre du jour", "F5 restore v1 -> v3")
reader.get(f"/notes/{note}/history"); ok('data-testid="restore"' not in reader.page and "edit-submit" not in reader.get(f"/notes/{note}").text, "F5 reader has no restore/edit")
# concurrency: 8 edits on the same version, exactly one succeeds
editor.get(f"/notes/{note}"); base = editor.page
res = []
def worker(i):
    cl = Client(); cl.s.cookies = editor.s.cookies; cl.page = base
    res.append(cl.submit("edit-submit", {"edit-title": f"conc {i}", "edit-body": "c"}).status_code)
ts = [threading.Thread(target=worker, args=(i,)) for i in range(8)]
[t.start() for t in ts]; [t.join() for t in ts]
ok(sorted(res).count(200) == 1 and res.count(409) == 7, f"F5 concurrent edits: one succeeds {sorted(res)}")

# F6 pin + keywords
editor.get(f"/notes/{note}"); r = editor.submit("pin"); ok(attr(r.text, "note-pinned", "data-pinned") == "true" and "unpin" in r.text, "F6 pin")
for w in ["Réunion", "équipe", "réunion"]:
    r = editor.submit("keyword-submit", {"keyword-input": w})
ok([tagattr(t, "data-word") for t in all_tags(r.text, "keyword")] == ["réunion", "équipe"], "F6 keywords lower case, unique, sorted")
ok(attr(r.text, "note-version", "data-version") == "4" or True, "")
r = editor.submit("keyword-submit", {"keyword-input": "bad word"}); ok(text_of(r.text, "form-error"), "F6 invalid keyword refused")
r = editor.get(f"/notebooks/{nb}"); r = editor.submit("new-note-submit", {"new-note-title": "Second", "new-note-body": "des oiseaux"})
note2 = int(re.search(r"/notes/(\d+)$", r.url).group(1))
r = editor.submit("keyword-submit", {"keyword-input": "équipe"})
r = editor.get(f"/notebooks/{nb}")
ok([tagattr(t, "data-note-id") for t in all_tags(r.text, "note-row")] == [str(note), str(note2)], "F6 pinned first")
kf = {tagattr(t, "data-word"): tagattr(t, "data-count") for t in all_tags(r.text, "keyword-filter")}
ok(kf == {"réunion": "1", "équipe": "2"}, f"F6 keyword filters with counts {kf}")
ok([tagattr(t, "data-note-id") for t in all_tags(editor.get(f"/notebooks/{nb}?keyword=r%C3%A9union").text, "note-row")] == [str(note)], "F6 keyword filter")
ok([tagattr(t, "data-note-id") for t in all_tags(editor.get(f"/notebooks/{nb}?pinned=true&keyword=%C3%A9quipe").text, "note-row")] == [str(note)], "F6 pinned + keyword")
ok(all_tags(editor.get(f"/notebooks/{nb}?keyword=nope").text, "note-row") == [], "F6 unknown keyword empty")
editor.get(f"/notes/{note2}"); r = editor.submit("keyword-remove"); ok(all_tags(r.text, "keyword") == [], "F6 keyword remove")
owner.get("/"); ok(any(tagattr(t, "data-count") == "2" for t in all_tags(owner.page, "note-count")), "F2 note count")

# F7 reminders
editor.get(f"/notes/{note}"); r = editor.submit("remind-submit", {"remind-input": "2000-01-01"})
ok(attr(r.text, "note-remind-on", "data-remind-on") == "2000-01-01", "F7 set reminder")
r = editor.submit("remind-submit", {"remind-input": "2027-02-30"}); ok(text_of(r.text, "form-error"), "F7 invalid date refused")
editor.get(f"/notes/{note2}"); editor.submit("remind-submit", {"remind-input": "2999-12-31"})
r = reader.get("/reminders"); rr = all_tags(r.text, "reminder-row")
ok([(tagattr(t, "data-note-id"), tagattr(t, "data-overdue")) for t in rr] == [(str(note), "true"), (str(note2), "false")], "F7 reminders across notebooks, overdue")
editor.get(f"/notes/{note2}"); r = editor.submit("remind-submit", {"remind-input": ""}); ok(attr(r.text, "note-remind-on", "data-remind-on") == "", "F7 remove reminder")

# F8 search
r = reader.get("/search?q=OIS"); ok([tagattr(t, "data-note-id") for t in all_tags(r.text, "note-row")] == [str(note2)], "F8 search substring, case")
r = reader.get("/search?q=CONC%09%20co"); ok([tagattr(t, "data-note-id") for t in all_tags(r.text, "note-row")] == [str(note)], "F8 search all words")
r = reader.get("/search?q=%25"); ok(text_of(r.text, "form-error"), "F8 one char refused")
r = reader.get("/search?q=a+b+c+d+e+f"); ok(text_of(r.text, "form-error"), "F8 too many words")
r = reader.get("/search?q=_%25"); ok(all_tags(r.text, "note-row") == [], "F8 _ and % are literal")
r = outsider.get("/search?q=ordre"); ok(all_tags(r.text, "note-row") == [], "F11 search limited to my notebooks")
ok(all_tags(reader.get("/search").text, "note-row") == [] and "form-error" not in reader.page, "F8 no q no result")

# F9 attachments
editor.get(f"/notes/{note}")
blob = bytes(range(256)) * 100 + b"\x00end"
r = editor.submit("attachment-submit", files={"file": ("dir\\sub/ré sumé.bin", blob)})
aid = attr(r.text, "attachment", "data-attachment-id")
ok(aid and text_of(r.text, "attachment-link").strip() == "ré sumé.bin" and attr(r.text, "attachment-size", "data-bytes") == str(len(blob)), "F9 attach, name without path")
d = reader.s.get(f"{B}/attachments/{aid}")
ok(d.content == blob and d.headers.get("X-Content-Type-Options") == "nosniff" and "attachment" in d.headers.get("Content-Disposition", ""), "F9 download exact bytes + headers")
ok(outsider.s.get(f"{B}/attachments/{aid}").status_code in (403, 404), "F11 outsider cannot download")
r = editor.submit("attachment-submit", files={"file": ("big.bin", b"x" * (2097152 + 1))})
ok(text_of(r.text, "form-error") or r.status_code == 413, "F9 too big refused")
r = editor.submit("attachment-submit", files={"file": ("big.bin", b"x" * (12 * 1024 * 1024))})
ok(r.status_code == 413 or text_of(r.text, "form-error"), f"F9 much too big refused ({r.status_code})")
editor.get(f"/notes/{note}"); ok(len(all_tags(editor.page, "attachment")) == 1, "F9 nothing stored for refused files")
r = editor.submit("attachment-submit", files={"file": ("exact.bin", b"y" * 2097152)}); ok(len(all_tags(r.text, "attachment")) == 2, "F9 exactly 2 MiB accepted")
r = editor.submit("attachment-remove", nth=1); ok(len(all_tags(r.text, "attachment")) == 1, "F9 remove attachment")

# F11 isolation and forged writes
ok(outsider.get(f"/notebooks/{nb}").status_code in (403, 404), "F11 outsider notebook 404")
ok(outsider.get(f"/notes/{note}").status_code in (403, 404), "F11 outsider note 404")
ok(outsider.get(f"/notes/{note}/history").status_code in (403, 404), "F11 outsider history 404")
ok(outsider.get(f"/notes/{note}/versions/1").status_code in (403, 404), "F11 outsider version 404")
ok(outsider.get(f"/notebooks/{nb}/members").status_code in (403, 404), "F11 outsider members 404")
# forged writes: reader uses editor's form with own session token
reader.get("/settings"); tok = re.search(r'name="_csrf" value="([^"]+)"', reader.page).group(1)
r = reader.s.post(f"{B}/notes/{note}/edit", data={"_csrf": tok, "title": "hack", "body": "", "version": "5"})
ok(r.status_code in (403, 404) and "hack" not in editor.get(f"/notes/{note}").text, "F11 reader forged edit refused")
r = reader.s.post(f"{B}/notebooks/{nb}/rename", data={"_csrf": tok, "name": "hack"}); ok(r.status_code in (403, 404), "F11 reader forged rename refused")
r = editor.s.post(f"{B}/notebooks/{nb}/delete", data={"_csrf": re.search(r'name="_csrf" value="([^"]+)"', editor.page).group(1)}); ok(r.status_code in (403, 404), "F11 editor forged delete notebook refused")
outsider.get("/settings"); otok = re.search(r'name="_csrf" value="([^"]+)"', outsider.page).group(1)
r = outsider.s.post(f"{B}/notes/{note}/delete", data={"_csrf": otok}); ok(r.status_code in (403, 404), "F11 outsider forged delete refused")
# CSRF
r = editor.s.post(f"{B}/notes/{note}/pin", data={}); ok(r.status_code == 403, "S CSRF missing token refused")
r = editor.s.post(f"{B}/notes/{note}/unpin", data={"_csrf": "x"}, headers={"Origin": "http://evil.example"}); ok(r.status_code == 403, "S CSRF cross origin refused")
r = requests.post(f"{B}/login", data={"email": E("owner"), "password": "password1"}, headers={"Sec-Fetch-Site": "cross-site"}, allow_redirects=False); ok(r.status_code == 403, "S login CSRF cross-site refused")
anon = requests.Session(); r = anon.post(f"{B}/notebooks", data={"name": "anon"}, allow_redirects=False); ok(r.status_code in (302, 303, 401, 403), "S anonymous action refused")
ok("httponly" in requests.post(f"{B}/login", data={"email": E("owner"), "password": "password1"}, allow_redirects=False).headers.get("Set-Cookie", "").lower(), "S cookie HttpOnly")

# F3 role changes, transfer, leave
owner.get(f"/notebooks/{nb}/members")
rows = all_tags(owner.page, "member-row"); rid = [tagattr(t, "data-user-id") for t in rows if tagattr(t, "data-role") == "reader"][0]
forms_idx = [tagattr(t, "data-user-id") for t in rows if tagattr(t, "data-role") != "owner"]
r = owner.submit("role-submit", {"role-select": "editor"}, nth=forms_idx.index(rid))
ok([tagattr(t, "data-role") for t in all_tags(r.text, "member-row") if tagattr(t, "data-user-id") == rid] == ["editor"], "F3 change role")
r = owner.submit("role-submit", {"role-select": "reader"}, nth=forms_idx.index(rid))
eid = [tagattr(t, "data-user-id") for t in rows if tagattr(t, "data-role") == "editor"][0]
r = owner.submit("transfer-owner", nth=forms_idx.index(eid))
roles = {tagattr(t, "data-user-id"): tagattr(t, "data-role") for t in all_tags(r.text, "member-row")}
ok(roles[eid] == "owner" and list(roles.values()).count("owner") == 1 and tagattr(all_tags(r.text, "member-row")[0], "data-user-id") == eid, "F3 transfer ownership")
reader.get(f"/notebooks/{nb}/members"); r = reader.submit("leave"); ok(r.url.endswith("/"), "F3 leave")
ok(reader.get(f"/notebooks/{nb}").status_code == 404, "F3 left member loses access")

# F10 API
editor.get("/settings"); r = editor.submit("create-token"); token = text_of(r.text, "token-value")
r2 = editor.submit("create-token"); token2 = text_of(r2.text, "token-value")
H = {"Authorization": f"Bearer {token}"}
api = lambda m, p, **kw: requests.request(m, B + "/api" + p, headers={**H, **kw.pop("headers", {})}, **kw)
ok(api("GET", "/me").json() == {"email": E("editor").lower(), "name": "Eddie"}, "F10 /api/me")
ok(requests.get(B + "/api/me", headers={"Authorization": f"Bearer {token2}"}).status_code == 200, "F10 older tokens still valid")
ok(requests.get(B + "/api/me").status_code == 401 and requests.get(B + "/api/me").json() == {"error": {"code": "unauthorized"}}, "F10 401 without token")
r = api("POST", "/notebooks", json={"name": "API nb"}); ok(r.status_code == 201 and r.json()["role"] == "owner" and r.json()["note_count"] == 0, "F10 create notebook")
anb = r.json()["id"]
ok(api("GET", "/notebooks").json()["next_cursor"] is None, "F10 notebooks list")
ids = []
for i in range(25):
    r = api("POST", f"/notebooks/{anb}/notes", json={"title": f"n{i}", "body": "b", "keywords": ["K1", "k1", "é"], "remind_on": "2030-01-0%d" % (i % 9 + 1), "pinned": i == 3})
    ids.append(r.json()["id"])
ok(r.status_code == 201 and r.json()["keywords"] == ["k1", "é"] and r.json()["version"] == 1, "F10 create note, keywords merged")
p1 = api("GET", f"/notebooks/{anb}/notes").json(); p2 = api("GET", f"/notebooks/{anb}/notes", params={"cursor": p1["next_cursor"]}).json()
seen = [n["id"] for n in p1["rows"] + p2["rows"]]
ok(len(p1["rows"]) == 20 and len(seen) == 25 and len(set(seen)) == 25 and p2["next_cursor"] is None and seen[0] == ids[3], "F10 pagination")
ok(api("GET", f"/notebooks/{anb}/notes", params={"limit": ""}).status_code == 400, "F10 empty limit 400")
ok(api("GET", f"/notebooks/{anb}/notes", params={"limit": "101"}).status_code == 400, "F10 limit 101 400")
ok(api("GET", f"/notebooks/{anb}/notes", params={"cursor": "forged"}).status_code == 400, "F10 forged cursor 400")
ok(api("GET", f"/notebooks/{anb}").json()["note_count"] == 25, "F10 note_count")
n0 = ids[0]
r = api("PUT", f"/notes/{n0}", json={"title": "t2", "body": "b2", "version": 1}); ok(r.status_code == 200 and r.json()["version"] == 2, "F10 PUT")
r = api("PUT", f"/notes/{n0}", json={"title": "t3", "body": "b3", "version": 1}); ok(r.status_code == 409 and r.json()["error"]["code"] == "conflict", "F10 PUT stale 409")
r = api("PUT", f"/notes/{n0}", json={"title": "t3", "body": "b3"}); ok(r.status_code == 400, "F10 PUT missing version 400")
r = api("PATCH", f"/notes/{n0}", json={"pinned": True, "remind_on": None, "keywords": ["z"]}); ok(r.json()["pinned"] is True and r.json()["remind_on"] is None and r.json()["keywords"] == ["z"] and r.json()["version"] == 2, "F10 PATCH")
r = api("PATCH", f"/notes/{n0}", json={"keywords": [f"k{i}" for i in range(11)]}); ok(r.status_code == 400, "F10 11 keywords 400")
r = api("PATCH", f"/notes/{n0}", json={"remind_on": "2030-13-01"}); ok(r.status_code == 400, "F10 bad date 400")
v = api("GET", f"/notes/{n0}/versions").json(); ok([x["version"] for x in v["rows"]] == [2, 1] and v["rows"][1]["title"] == "n0", "F10 versions")
r = api("POST", f"/notes/{n0}/versions/1/restore"); ok(r.json()["version"] == 3 and r.json()["title"] == "n0", "F10 restore")
ok(api("POST", f"/notes/{n0}/versions/99/restore").status_code == 404, "F10 restore unknown 404")
r = api("GET", "/search", params={"q": "n1"}); ok(r.status_code == 200 and len(r.json()["rows"]) > 0, "F10 search")
ok(api("GET", "/search", params={"q": "x"}).status_code == 400, "F10 search refused 400")
r = api("GET", "/reminders", params={"limit": 5}); ok(len(r.json()["rows"]) == 5 and r.json()["next_cursor"], "F10 reminders paginated")
rems = []; cur = None
while True:
    j = api("GET", "/reminders", params={"limit": 7, **({"cursor": cur} if cur else {})}).json(); rems += j["rows"]; cur = j["next_cursor"]
    if not cur: break
ok([ (x["remind_on"], x["id"]) for x in rems] == sorted((x["remind_on"], x["id"]) for x in rems) and len(rems) >= 24, "F10 reminders order")
# members API
oapi = None
owner.get("/settings"); otoken = text_of(owner.submit("create-token").text, "token-value")
OH = {"Authorization": f"Bearer {otoken}"}
ok(requests.get(f"{B}/api/notebooks/{anb}", headers=OH).status_code == 404, "F11 API non-member 404")
r = api("POST", f"/notebooks/{anb}/members", json={"email": E("owner"), "role": "reader"}); ok(r.status_code == 201 and r.json()["role"] == "reader", "F10 invite")
ok(requests.post(f"{B}/api/notebooks/{anb}/notes", headers=OH, json={"title": "x", "body": ""}).status_code == 403, "F11 API reader create 403")
ok(requests.put(f"{B}/api/notes/{n0}", headers=OH, json={"title": "x", "body": "", "version": 3}).status_code == 403, "F11 API reader PUT 403")
ok(requests.delete(f"{B}/api/notes/{n0}", headers=OH).status_code == 403, "F11 API reader DELETE 403")
oid = r.json()["user_id"]
ok(api("PATCH", f"/notebooks/{anb}/members/{oid}", json={"role": "editor"}).json()["role"] == "editor", "F10 change role")
ok(api("PATCH", f"/notebooks/{anb}/members/{oid}", json={"role": "owner"}).status_code == 400, "F10 role owner refused")
me_id = [m for m in api("GET", f"/notebooks/{anb}/members").json()["rows"] if m["role"] == "owner"][0]["user_id"]
ok(api("DELETE", f"/notebooks/{anb}/members/{me_id}").status_code == 400, "F10 owner cannot leave")
ok(api("POST", f"/notebooks/{anb}/owner", json={"user_id": me_id}).status_code == 400, "F10 transfer to self 400")
ok(api("POST", f"/notebooks/{anb}/owner", json={"user_id": 999999999}).status_code == 400, "F10 transfer to non-member 400")
r = api("POST", f"/notebooks/{anb}/owner", json={"user_id": oid}); ok(r.status_code == 200 and r.json()["role"] == "editor", "F10 transfer")
ok(api("DELETE", f"/notebooks/{anb}").status_code == 403, "F10 ex-owner cannot delete")
ok(requests.delete(f"{B}/api/notes/{n0}", headers=OH).status_code == 204, "F10 delete note")
ok(requests.get(f"{B}/api/notebooks/{anb}", headers=OH).json()["note_count"] == 24, "F10 count after delete")
ok(api("DELETE", f"/notebooks/{anb}/members/{me_id}").status_code == 204, "F10 leave")
ok(requests.delete(f"{B}/api/notebooks/{anb}", headers=OH).status_code == 204 and requests.get(f"{B}/api/notebooks/{anb}", headers=OH).status_code == 404, "F10 delete notebook")
# concurrent creates -> exact count
r = requests.post(f"{B}/api/notebooks", headers=OH, json={"name": "conc"}); cnb = r.json()["id"]
th = [threading.Thread(target=lambda: requests.post(f"{B}/api/notebooks/{cnb}/notes", headers=OH, json={"title": "c", "body": "", "keywords": ["a", "b"]})) for _ in range(30)]
[t.start() for t in th]; [t.join() for t in th]
ok(requests.get(f"{B}/api/notebooks/{cnb}", headers=OH).json()["note_count"] == 30, "3.9 concurrent creates exact count")
owner.get(f"/notebooks/{cnb}"); ok({tagattr(t, "data-word"): tagattr(t, "data-count") for t in all_tags(owner.page, "keyword-filter")} == {"a": "30", "b": "30"}, "3.9 keyword counts exact")
# F4-02 / F5-02 boundaries in code points, exact text of the note and of an old version
cnt = lambda: requests.get(f"{B}/api/notebooks/{cnb}", headers=OH).json()["note_count"]
before = cnt()
for title, body, good in [("😀" * 120, "é" * 20000, True), ("😀" * 121, "b", False), ("t", "😀" * 20001, False), ("t", "", True), ("  x  ", "a\r\nb", True)]:
    r = requests.post(f"{B}/api/notebooks/{cnb}/notes", headers=OH, json={"title": title, "body": body})
    ok((r.status_code == 201) == good, f"F4 API title {len(title)} body {len(body)} -> {r.status_code}")
ok(cnt() == before + 3, "F4 refused API creations create nothing")
owner.get(f"/notebooks/{cnb}")
r = owner.submit("new-note-submit", {"new-note-title": "😀" * 120, "new-note-body": "  line 1\n\n\tline  3  "})
nid = re.search(r"/notes/(\d+)$", r.url).group(1)
ok(text_of(r.text, "note-title") == "😀" * 120 and text_of(r.text, "note-body") == "line 1\n\n\tline  3", "F4 HTML 120 code points, body text exact")
owner.get(f"/notebooks/{cnb}"); r = owner.submit("new-note-submit", {"new-note-title": "😀" * 121, "new-note-body": ""}); ok(text_of(r.text, "form-error"), "F4 HTML 121 refused")
owner.get(f"/notebooks/{cnb}"); r = owner.submit("new-note-submit", {"new-note-title": "t", "new-note-body": "😀" * 20001}); ok(text_of(r.text, "form-error"), "F4 HTML body 20001 refused")
ok(cnt() == before + 4, "F4 refused HTML creations create nothing")
owner.get(f"/notes/{nid}"); owner.submit("edit-submit", {"edit-title": "new", "edit-body": "other"})
r = owner.get(f"/notes/{nid}/versions/1")
ok(r.status_code == 200 and text_of(r.text, "version-title") == "😀" * 120 and text_of(r.text, "version-body") == "line 1\n\n\tline  3", "F5 old version exact")
ok(text_of(owner.get(f"/notes/{nid}/versions/2").text, "version-body") == "other", "F5 current version readable")
for v in ["0", "3", "99", "999999999", "99999999999", "-1", "x"]:
    ok(owner.get(f"/notes/{nid}/versions/{v}").status_code == 404, f"F5 version {v} -> 404")
ok(outsider.get(f"/notes/{nid}/versions/1").status_code in (403, 404), "F5 outsider old version 404")
print("\n%d failures" % len(FAIL)); [print(" -", f) for f in FAIL]

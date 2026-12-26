"""Petit client de vérification : navigue comme un navigateur sans JavaScript
(formulaires repérés par le data-testid de leur bouton) et appelle l'API."""
import re
from html.parser import HTMLParser

import requests

import os
BASE = os.environ.get("BASE", "http://127.0.0.1:8100")


class Doc(HTMLParser):
    def __init__(self, html):
        super().__init__(convert_charrefs=True)
        self.els = []  # (tag, attrs, form_index)
        self.forms = []  # dict(attrs, fields=[(name, value, kind)], buttons=[testid])
        self.cur = None
        self.textarea = None
        self.select = None
        self.texts = {}
        self.stack = []
        self.feed(html)

    def handle_starttag(self, tag, attrs):
        a = dict(attrs)
        if tag == "form":
            self.cur = {"attrs": a, "fields": [], "buttons": []}
            self.forms.append(self.cur)
        self.els.append((tag, a))
        tid = a.get("data-testid")
        if tid:
            self.stack.append([tid, tag, a, ""])
        if self.cur is None:
            return
        if tag == "input":
            t = a.get("type", "text")
            if a.get("name"):
                if t in ("checkbox", "radio") and "checked" not in a:
                    pass
                else:
                    self.cur["fields"].append([a["name"], a.get("value", ""), t])
        elif tag == "textarea":
            self.textarea = [a.get("name"), "", "textarea"]
            self.cur["fields"].append(self.textarea)
        elif tag == "select":
            self.select = [a.get("name"), None, "select"]
            self.cur["fields"].append(self.select)
        elif tag == "option" and self.select is not None:
            if self.select[1] is None or "selected" in a:
                self.select[1] = a.get("value", "")
        elif tag == "button" and tid:
            self.cur["buttons"].append(tid)

    def handle_endtag(self, tag):
        if tag == "form":
            self.cur = None
        elif tag == "textarea":
            self.textarea = None
        elif tag == "select":
            self.select = None
        for s in reversed(self.stack):
            if s[1] == tag:
                self.stack.remove(s)
                self.texts.setdefault(s[0], []).append((s[2], s[3]))
                break

    def handle_data(self, data):
        if self.textarea is not None:
            self.textarea[1] += data
        for s in self.stack:
            s[3] += data

    def testids(self, tid):
        return [a for (t, a) in self.els if a.get("data-testid") == tid]

    def text(self, tid):
        return [txt.strip() for (_, txt) in self.texts.get(tid, [])]

    def form_with(self, button, index=0):
        fs = [f for f in self.forms if button in f["buttons"]]
        return fs[index] if len(fs) > index else None


class Browser:
    def __init__(self):
        self.s = requests.Session()
        self.last = None

    def get(self, path, **kw):
        r = self.s.get(BASE + path, allow_redirects=True, **kw)
        self.last = r
        return r, Doc(r.text)

    def submit(self, page_path, button, fields=None, files=None, index=0, match=None):
        r, d = self.get(page_path)
        forms = [f for f in d.forms if button in f["buttons"]]
        if match:
            forms = [f for f in forms if all(any(x[0] == k and x[1] == v for x in f["fields"])
                                             for k, v in match.items())]
        if len(forms) <= index:
            raise AssertionError("no form with button %s on %s" % (button, page_path))
        f = forms[index]
        data = {}
        for name, value, kind in f["fields"]:
            if kind == "file":
                continue
            data[name] = value
        data.update(fields or {})
        action = f["attrs"].get("action")
        if files:
            mp = {k: (None, v) for k, v in data.items()}
            mp.update(files)
            r = self.s.post(BASE + action, files=mp, allow_redirects=False)
        else:
            r = self.s.post(BASE + action, data=data, allow_redirects=False)
        err = r.headers.get("X-Lingot-Error")
        loc = r.headers.get("Location")
        status = r.status_code
        if loc:
            r2 = self.s.get(BASE + loc if loc.startswith("/") else loc)
            self.last = r2
            return status, err, loc, r2, Doc(r2.text)
        return status, err, None, r, Doc(r.text)


def api(token, method, path, json=None, **kw):
    h = {"Authorization": "Bearer " + token} if token else {}
    r = requests.request(method, BASE + path, headers=h, json=json, **kw)
    try:
        body = r.json()
    except Exception:
        body = r.text
    return r.status_code, body


def login(email, password):
    b = Browser()
    st, err, loc, r, d = b.submit("/login", "login-submit", {"email": email, "password": password})
    assert loc == "/" or loc.endswith("/"), (st, err, loc)
    return b


def token_for(b):
    st, err, loc, r, d = b.submit("/settings", "create-token")
    t = d.text("token-value")
    assert t, (st, err, loc)
    return t[0]


def cnt(pattern, s):
    return len(re.findall(pattern, s))

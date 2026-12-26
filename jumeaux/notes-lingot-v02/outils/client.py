"""Petit client HTTP d'essai : session à cookies, formulaires Lingot, API."""
import http.client
import json
import re
import uuid
from html.parser import HTMLParser
from urllib.parse import urlencode, urlsplit


class Forms(HTMLParser):
    def __init__(self):
        super().__init__()
        self.forms, self.cur = [], None

    def handle_starttag(self, tag, attrs):
        a = dict(attrs)
        if tag == "form":
            self.cur = {"action": a.get("action", ""), "method": a.get("method", "get"), "fields": {}, "testids": []}
            self.forms.append(self.cur)
        elif self.cur is not None and tag in ("input", "button", "select", "textarea"):
            if a.get("data-testid"):
                self.cur["testids"].append(a["data-testid"])
            if tag == "input" and a.get("type") == "hidden":
                self.cur["fields"][a["name"]] = a.get("value", "")

    def handle_endtag(self, tag):
        if tag == "form":
            self.cur = None


class Resp:
    def __init__(self, status, headers, body):
        self.status, self.headers, self.body = status, headers, body
        self.text = body.decode("utf-8", "replace")

    def header(self, k):
        return self.headers.get(k.lower())

    def json(self):
        return json.loads(self.body) if self.body else None

    def testids(self, tid):
        return re.findall(r'<[^>]*data-testid="%s"[^>]*>' % re.escape(tid), self.text)

    def attr(self, tid, name):
        return [re.search(r'%s="([^"]*)"' % name, t).group(1) if re.search(r'%s="([^"]*)"' % name, t) else None
                for t in self.testids(tid)]


class Session:
    def __init__(self, base):
        self.base = base
        u = urlsplit(base)
        self.host, self.port = u.hostname, u.port
        self.cookies = {}
        self.last = None

    def raw(self, method, path, body=None, headers=None):
        h = dict(headers or {})
        if self.cookies:
            h["Cookie"] = "; ".join(f"{k}={v}" for k, v in self.cookies.items())
        c = http.client.HTTPConnection(self.host, self.port, timeout=60)
        c.request(method, path, body=body, headers=h)
        r = c.getresponse()
        data = r.read()
        hd = {}
        for k, v in r.getheaders():
            if k.lower() == "set-cookie":
                name, _, rest = v.partition("=")
                val = rest.split(";")[0]
                if "max-age=0" in v.lower() or val == "":
                    self.cookies.pop(name, None)
                else:
                    self.cookies[name] = val
            hd[k.lower()] = v if k.lower() not in hd else hd[k.lower()] + ", " + v
        c.close()
        return Resp(r.status, hd, data)

    def get(self, path, follow=True):
        r = self.raw("GET", path)
        n = 0
        while follow and r.status in (301, 302, 303, 307) and n < 5:
            path = r.header("location")
            r = self.raw("GET", path)
            n += 1
        self.last = (path, r)
        return r

    def form(self, page, action, match=None):
        r = page if isinstance(page, Resp) else self.get(page)
        p = Forms()
        p.feed(r.text)
        for f in p.forms:
            if f["action"] == f"/_action/{action}" and all(f["fields"].get(k) == str(v) for k, v in (match or {}).items()):
                return f
        raise KeyError(f"form {action} {match} not found")

    def submit(self, page, action, fields=None, match=None, files=None, follow=True, extra_headers=None):
        """Charge la page, prend le formulaire `action`, envoie ses champs cachés et `fields`."""
        f = self.form(page, action, match)
        data = dict(f["fields"])
        data.update({k: str(v) for k, v in (fields or {}).items()})
        h = dict(extra_headers or {})
        if files:
            bnd = uuid.uuid4().hex
            parts = []
            for k, v in data.items():
                parts.append(f'--{bnd}\r\nContent-Disposition: form-data; name="{k}"\r\n\r\n{v}\r\n'.encode())
            for k, (fname, content) in files.items():
                parts.append(f'--{bnd}\r\nContent-Disposition: form-data; name="{k}"; filename="{fname}"\r\n'
                             f'Content-Type: application/octet-stream\r\n\r\n'.encode() + content + b"\r\n")
            parts.append(f"--{bnd}--\r\n".encode())
            body = b"".join(parts)
            h["Content-Type"] = f"multipart/form-data; boundary={bnd}"
        else:
            body = urlencode(data).encode()
            h["Content-Type"] = "application/x-www-form-urlencoded"
        r = self.raw("POST", f["action"], body, h)
        first = r
        if follow and r.status == 303:
            r = self.get(r.header("location"))
        r.first = first
        return r

    def login(self, email, password):
        return self.submit("/login", "auth_login", {"email": email, "password": password})


def api(base, method, path, token=None, body=None, raw_body=None, ctype=None):
    u = urlsplit(base)
    c = http.client.HTTPConnection(u.hostname, u.port, timeout=60)
    h = {}
    if token:
        h["Authorization"] = f"Bearer {token}"
    data = None
    if body is not None:
        data = json.dumps(body).encode()
        h["Content-Type"] = "application/json"
    if raw_body is not None:
        data = raw_body
        if ctype:
            h["Content-Type"] = ctype
    c.request(method, path, body=data, headers=h)
    r = c.getresponse()
    out = Resp(r.status, {k.lower(): v for k, v in r.getheaders()}, r.read())
    c.close()
    return out

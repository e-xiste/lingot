#!/usr/bin/env python3
"""Vérification de bout en bout sur le petit jeu (generer.py ... 40 30 120 500 800 10 100).
Usage : verifier.py http://127.0.0.1:8100"""
import re
import sys
import threading
import time

from client import Session, api

B = sys.argv[1] if len(sys.argv) > 1 else "http://127.0.0.1:8100"
FAILS = []
N = 0


def ok(cond, label):
    global N
    N += 1
    if not cond:
        FAILS.append(label)
        print("FAIL", label)


def text_of(r, tid):
    m = re.search(r'data-testid="%s"[^>]*>(.*?)<' % tid, r.text, re.S)
    return m.group(1) if m else None


def form_error(r):
    return bool(re.search(r'data-testid="form-error"[^>]*>\s*\S', r.text))


uniq = str(int(time.time()))

# --- A. Comptes ------------------------------------------------------------
s = Session(B)
r = s.get("/")
ok(s.last[0].startswith("/login"), "anonyme redirigé vers /login")
email = f"Nouveau{uniq}@Example.TEST"
r = s.submit("/signup", "register", {"email": email, "password": "12345678", "name": "  Zoé Nouveau  "})
ok(s.last[0] == "/", f"inscription mène à / ({s.last[0]})")
ok(r.attr("current-user", "data-email") == [email.lower()], "current-user en minuscules")
ok("Zoé Nouveau" in r.text, "nom affiché retiré des blancs")
for bad, label in [({"email": "sans-arobase", "password": "12345678", "name": "X"}, "adresse invalide"),
                   ({"email": "a b@c.d", "password": "12345678", "name": "X"}, "adresse avec espace"),
                   ({"email": f"x{uniq}@y", "password": "1234567", "name": "X"}, "mot de passe court"),
                   ({"email": f"y{uniq}@y", "password": "12345678", "name": "   "}, "nom vide"),
                   ({"email": f"z{uniq}@y", "password": "12345678", "name": "n" * 51}, "nom trop long"),
                   ({"email": email.upper(), "password": "12345678", "name": "X"}, "adresse déjà prise (casse)")]:
    t = Session(B)
    r = t.submit("/signup", "register", bad)
    ok(form_error(r) and "current-user" not in r.text, f"inscription refusée : {label}")
t = Session(B)
r = t.submit("/signup", "register", {"email": f"a@b{uniq}", "password": "12345678", "name": "Court"})
ok(t.last[0] == "/", "adresse minimale a@b acceptée")
r = s.submit(s.last[1] if False else "/", "auth_logout")
ok(s.last[0] == "/login", "déconnexion mène à /login")
r = s.get("/")
ok(s.last[0].startswith("/login"), "après déconnexion, / redirige")
r = s.login(email.upper(), "12345678")
ok(s.last[0] == "/", "connexion insensible à la casse")
t = Session(B)
r = t.login("ana@example.test", "mauvais!!")
ok(form_error(r), "connexion refusée : form-error")

ana, ben, chloe = Session(B), Session(B), Session(B)
ana.login("ana@example.test", "motdepasse1")
ben.login("ben@example.test", "motdepasse2")      # reader du carnet 1
chloe.login("chloé@example.test", "motdepasse3")  # editor du carnet 1
out = Session(B)
out.login("user30@example.test", "motdepasse30")


def token(sess):
    r = sess.submit("/settings", "auth_create_token")
    return text_of(r, "token-value")


TA, TB, TC, TO = token(ana), token(ben), token(chloe), token(out)
ok(TA and TA != token(ana), "chaque clic crée un nouveau jeton")

# --- C. Carnets -------------------------------------------------------------
r = ana.submit("/", "create_notebook", {"name": "  Carnet d'essai é  "})
nb = int(re.search(r"/notebooks/(\d+)", ana.last[0]).group(1))
ok(text_of(r, "notebook-title") == "Carnet d&#39;essai é" or text_of(r, "notebook-title") == "Carnet d'essai é", "nom de carnet retiré des blancs")
for bad in ["", "   ", "x" * 81]:
    r = ana.submit("/", "create_notebook", {"name": bad})
    ok(form_error(r), f"nom de carnet refusé ({len(bad)})")
ok(api(B, "GET", f"/api/notebooks/{nb}", TB).status == 404, "non-membre : carnet 404 (API)")
ok(ben.get(f"/notebooks/{nb}").status in (403, 404), "non-membre : carnet 404 (page)")
r = ana.submit(f"/notebooks/{nb}", "rename_notebook", {"name": "Renommé"})
ok(text_of(r, "notebook-title") == "Renommé", "renommer")

# Invitations
r = ana.submit(f"/notebooks/{nb}/members", "invite_member", {"email": "personne@nulle.part", "role": "reader"})
ok(form_error(r), "inviter une adresse sans compte : form-error")
r = ana.submit(f"/notebooks/{nb}/members", "invite_member", {"email": "BEN@example.test", "role": "reader"})
ok("ben@example.test" in r.attr("member-row", "data-email"), "inviter ben (casse)")
r = ana.submit(f"/notebooks/{nb}/members", "invite_member", {"email": "ben@example.test", "role": "editor"})
ok(form_error(r), "inviter un membre : form-error")
r = ana.submit(f"/notebooks/{nb}/members", "invite_member", {"email": "chloé@example.test", "role": "owner"})
ok(form_error(r), "inviter en owner : form-error")
r = ana.submit(f"/notebooks/{nb}/members", "invite_member", {"email": "chloé@example.test", "role": "editor"})
ok(r.attr("member-row", "data-email") == ["ana@example.test", "ben@example.test", "chloé@example.test"], "membres : owner puis adresse")
ok(len(r.testids("role-select")) == 2 and len(r.testids("remove-member")) == 2 and len(r.testids("transfer-owner")) == 2, "boutons owner sur les autres lignes")
r = ben.get(f"/notebooks/{nb}/members")
ok(r.status == 200 and not r.testids("invite-submit") and r.testids("leave"), "reader : membres visibles, pas d'invitation, bouton leave")
r = ben.get(f"/notebooks/{nb}")
ok(not r.testids("new-note-submit") and not r.testids("rename-submit") and not r.testids("delete-notebook"), "reader : pas de création ni gestion")
r = chloe.get(f"/notebooks/{nb}")
ok(r.testids("new-note-submit") and not r.testids("rename-submit"), "editor : création, pas de gestion")
# Écriture forgée : reader qui crée une note (formulaire pris chez chloé, envoyé avec la session de ben)
f = chloe.form(f"/notebooks/{nb}", "create_note")
r0 = ben.get(f"/notebooks/{nb}/members")
csrf = re.search(r'name="_csrf" value="([^"]+)"', r0.text).group(1)
from urllib.parse import urlencode
r = ben.raw("POST", "/_action/create_note", urlencode({"_csrf": csrf, "_back": f"/notebooks/{nb}", "_then": "", "_form": "1",
                                                      "notebook_id": nb, "title": "forgée", "body": ""}).encode(),
            {"Content-Type": "application/x-www-form-urlencoded"})
ok(r.status in (403, 404), f"reader : création forgée refusée ({r.status})")
ok(api(B, "GET", f"/api/notebooks/{nb}", TA).json()["note_count"] == 0, "rien n'a été créé")
r = ben.raw("POST", "/_action/rename_notebook", urlencode({"_csrf": csrf, "_back": f"/notebooks/{nb}", "_form": "1",
                                                          "notebook_id": nb, "name": "piraté"}).encode(),
            {"Content-Type": "application/x-www-form-urlencoded"})
ok(r.status in (403, 404) and api(B, "GET", f"/api/notebooks/{nb}", TA).json()["name"] == "Renommé", "reader : renommage forgé refusé")
# CSRF : sans jeton
r = ana.raw("POST", "/_action/rename_notebook", urlencode({"notebook_id": nb, "name": "csrf"}).encode(),
            {"Content-Type": "application/x-www-form-urlencoded"})
ok(r.status in (400, 403) and api(B, "GET", f"/api/notebooks/{nb}", TA).json()["name"] == "Renommé", f"CSRF : POST sans jeton refusé ({r.status})")
r = ana.raw("POST", "/_action/rename_notebook", urlencode({"_csrf": "faux", "notebook_id": nb, "name": "csrf"}).encode(),
            {"Content-Type": "application/x-www-form-urlencoded", "Origin": "http://evil.example", "Sec-Fetch-Site": "cross-site"})
ok(r.status in (400, 403) and api(B, "GET", f"/api/notebooks/{nb}", TA).json()["name"] == "Renommé", f"CSRF : origine étrangère refusée ({r.status})")
# Anonyme qui tente une action
anon = Session(B)
r = anon.raw("POST", "/_action/create_notebook", urlencode({"name": "anon"}).encode(), {"Content-Type": "application/x-www-form-urlencoded"})
ok(r.status in (303, 401, 403, 400), f"anonyme : action refusée ({r.status})")

# --- E. Notes ----------------------------------------------------------------
r = chloe.submit(f"/notebooks/{nb}", "create_note", {"title": "  Première <b>note</b>  ", "body": "Ligne 1\r\nLigne 2, « é »\n\n  "})
m = re.search(r"/notes/(\d+)$", chloe.last[0])
ok(m is not None, f"créer une note mène à /notes/id ({chloe.last[0]})")
nid = int(m.group(1))
ok(text_of(r, "note-title") == "Première &lt;b&gt;note&lt;/b&gt;", "titre échappé et retiré des blancs")
ok(text_of(r, "note-body") == "Ligne 1\nLigne 2, « é »", f"texte normalisé : {text_of(r, 'note-body')!r}")
ok(r.attr("note-version", "data-version") == ["1"], "version 1")
ok(r.attr("note-author", "data-email") == ["chloé@example.test"], "auteur")
ok(r.attr("note-remind-on", "data-remind-on") == [""], "sans rappel : vide")
for t_, b_ in [("", "x"), ("   ", "x"), ("t" * 121, "x"), ("ok", "b" * 20001)]:
    r = chloe.submit(f"/notebooks/{nb}", "create_note", {"title": t_, "body": b_})
    ok(form_error(r), f"note refusée (titre {len(t_)}, texte {len(b_)})")
ok(api(B, "GET", f"/api/notebooks/{nb}", TA).json()["note_count"] == 1, "compteur : 1 note")
r = chloe.submit(f"/notebooks/{nb}", "create_note", {"title": "t" * 120, "body": "é" * 20000})
ok(api(B, "GET", f"/api/notebooks/{nb}", TA).json()["note_count"] == 2, "bornes 120 / 20 000 acceptées")
nid2 = int(re.search(r"/notes/(\d+)$", chloe.last[0]).group(1))

# Modifier
page = chloe.get(f"/notes/{nid}")
ok('value="Première &lt;b&gt;note&lt;/b&gt;"' in page.text, "edit-title prérempli")
r = chloe.submit(page, "update_note", {"title": "Titre 2", "body": "Corps 2"})
ok(chloe.last[0] == f"/notes/{nid}" and r.attr("note-version", "data-version") == ["2"], "modifier : version 2")
r = chloe.submit(page, "update_note", {"title": "Titre périmé", "body": "x"})  # page chargée en version 1
ok(form_error(r) and api(B, "GET", f"/api/notes/{nid}", TC).json()["title"] == "Titre 2", "conflit : form-error, rien d'enregistré")
page = chloe.get(f"/notes/{nid}")
r = chloe.submit(page, "update_note", {"title": "Titre 2", "body": "Corps 2"})
ok(r.attr("note-version", "data-version") == ["2"] and not form_error(r), "sans changement : pas de version")
r = chloe.submit(chloe.get(f"/notes/{nid}"), "update_note", {"title": "", "body": "x"})
ok(form_error(r), "modifier : titre vide refusé")
r = ben.get(f"/notes/{nid}")
ok(r.status == 200 and not r.testids("edit-submit") and not r.testids("delete-note") and not r.testids("pin"), "reader : lecture sans boutons")
ok(out.get(f"/notes/{nid}").status in (403, 404), "non-membre : note 404")
# Historique
r = ana.get(f"/notes/{nid}/history")
ok(r.attr("version-row", "data-version") == ["2", "1"], "historique décroissant")
ok(r.attr("version-row", "data-author") == ["chloé@example.test", "chloé@example.test"], "auteurs des versions")
ok(len(r.testids("restore")) == 1, "restore sauf version courante")
ok(re.match(r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$", r.attr("version-row", "data-created-at")[0] or ""), "instant à la seconde")
ok(not ben.get(f"/notes/{nid}/history").testids("restore"), "reader : pas de restore")
r = ana.get(f"/notes/{nid}/versions/1")
ok(text_of(r, "version-title") == "Première &lt;b&gt;note&lt;/b&gt;" and "Ligne 1\nLigne 2" in (text_of(r, "version-body") or ""), "lire la version 1")
ok(ana.get(f"/notes/{nid}/versions/9").status == 404, "version inexistante : 404")
r = ana.submit(f"/notes/{nid}/history", "restore_version", match={"version": "1"})
ok(ana.last[0] == f"/notes/{nid}" and r.attr("note-version", "data-version") == ["3"], "restaurer la version 1 : version 3")
ok(text_of(r, "note-title") == "Première &lt;b&gt;note&lt;/b&gt;", "restauration : titre de la version 1")

# --- F. Épingles, mots-clés, filtres ------------------------------------------
r = chloe.submit(f"/notes/{nid}", "set_pinned")
ok(r.attr("note-pinned", "data-pinned") == ["true"] and r.testids("unpin"), "épingler")
ok(r.attr("note-version", "data-version") == ["3"], "épingler : pas de version")
for w in ["Réunion", "équipe", "a-b_1", "réunion"]:
    r = chloe.submit(f"/notes/{nid}", "add_keyword", {"word": w})
ok(r.attr("keyword", "data-word") == ["a-b_1", "réunion", "équipe"], f"mots-clés triés, minuscules, sans doublon {r.attr('keyword', 'data-word')}")
for w in ["deux mots", "x!", "", "m" * 31]:
    r = chloe.submit(f"/notes/{nid}", "add_keyword", {"word": w})
    ok(form_error(r), f"mot-clé refusé {w!r}")
for i in range(7):
    chloe.submit(f"/notes/{nid}", "add_keyword", {"word": f"k{i}"})
r = chloe.submit(f"/notes/{nid}", "add_keyword", {"word": "onzieme"})
ok(form_error(r) and len(r.attr("keyword", "data-word")) == 10, "11e mot-clé refusé")
r = chloe.submit(f"/notes/{nid}", "add_keyword", {"word": "k1"})
ok(not form_error(r), "mot-clé déjà porté (10 déjà) : réussit")
r = chloe.submit(f"/notes/{nid}", "remove_keyword", match={"word": "k6"})
ok("k6" not in r.attr("keyword", "data-word"), "retirer un mot-clé")
r = ana.get(f"/notebooks/{nb}")
ok(r.attr("note-row", "data-note-id")[0] == str(nid) and r.attr("note-row", "data-pinned")[0] == "true", "épinglée d'abord")
kf = dict(zip(r.attr("keyword-filter", "data-word"), r.attr("keyword-filter", "data-count")))
ok(kf.get("réunion") == "1" and "k6" not in kf, f"filtres de mots-clés {kf}")
ok(r.attr("keyword-filter", "data-word") == sorted(r.attr("keyword-filter", "data-word")), "filtres triés")
r = ana.get(f"/notebooks/{nb}?keyword=r%C3%A9union")
ok(r.attr("note-row", "data-note-id") == [str(nid)], "filtre mot-clé")
r = ana.get(f"/notebooks/{nb}?keyword=inconnu")
ok(r.status == 200 and r.attr("note-row", "data-note-id") == [], "mot-clé inconnu : liste vide")
r = ana.get(f"/notebooks/{nb}?pinned=true")
ok(r.attr("note-row", "data-note-id") == [str(nid)], "filtre épinglées")
r = ana.get(f"/notebooks/{nb}?pinned=true&keyword=k1")
ok(r.attr("note-row", "data-note-id") == [str(nid)], "filtres combinés")
r = ana.get(f"/notebooks/{nb}?pinned=true&keyword=inconnu")
ok(r.attr("note-row", "data-note-id") == [], "filtres combinés, vide")

# --- G. Rappels ------------------------------------------------------------------
r = chloe.submit(f"/notes/{nid}", "set_remind", {"remind_on": "2020-01-02"})
ok(r.attr("note-remind-on", "data-remind-on") == ["2020-01-02"], "rappel passé")
r = chloe.submit(f"/notes/{nid}", "set_remind", {"remind_on": "2027-02-30"})
ok(form_error(r), "date invalide : form-error")
r = chloe.submit(f"/notes/{nid2}", "set_remind", {"remind_on": "2999-12-31"})
r = ana.get("/reminders")
rows = list(zip(r.attr("reminder-row", "data-note-id"), r.attr("reminder-row", "data-remind-on"), r.attr("reminder-row", "data-overdue")))
mine = [x for x in rows if x[0] in (str(nid), str(nid2))]
ok((str(nid), "2020-01-02", "true") in rows, "rappel en retard")
ok(sorted(rows, key=lambda x: (x[1], int(x[0]))) == rows, "rappels triés par date puis id")
r = chloe.submit(f"/notes/{nid2}", "set_remind", {"remind_on": ""})
ok(r.attr("note-remind-on", "data-remind-on") == [""], "retirer le rappel")

# --- H. Recherche -----------------------------------------------------------------
chloe.submit(f"/notebooks/{nb}", "create_note", {"title": "Carnet de voyage", "body": "Observation des OISEAUX, 100% bio_x*"})
r = ana.get("/search?q=BSERVAT+bio_x")
found = r.attr("note-row", "data-note-id")
ok(len(found) == 1, f"recherche multi-mots au milieu d'un mot ({found})")
r = ana.get("/search?q=" + "100%25")
ok(len(r.attr("note-row", "data-note-id")) == 1, "% littéral")
r = ana.get("/search?q=bio_x*")
ok(len(r.attr("note-row", "data-note-id")) == 1, "_ et * littéraux")
r = ana.get("/search?q=b%25o")
ok(len(r.attr("note-row", "data-note-id")) == 0, "% sans joker")
r = ana.get("/search")
ok(r.status == 200 and not r.testids("note-row") and not form_error(r), "sans q : rien")
for q in ["a", "ab+c", "a+b+c+d+e+f", "x" * 101]:
    r = ana.get("/search?q=" + q)
    ok(form_error(r) and not r.testids("note-row"), f"terme refusé {q[:10]}")
r = out.get("/search?q=voyage")
ok(str(nid) not in r.attr("note-row", "data-note-id"), "recherche : pas les carnets des autres")

# --- I. Pièces jointes ------------------------------------------------------------
data = bytes(range(256)) * 10
r = chloe.submit(f"/notes/{nid}", "attach", files={"doc": ("C:\\dossier\\rapport final.pdf", data)})
ok(r.attr("attachment-link", "href") and "rapport final.pdf" in r.text, "pièce jointe : nom sans chemin")
ok(r.attr("attachment-size", "data-bytes") == [str(len(data))], "taille")
aid = r.attr("attachment", "data-attachment-id")[0]
d = ben.get(f"/attachments/{aid}")
ok(d.body == data, "téléchargement : octets exacts")
ok("attachment" in (d.header("content-disposition") or ""), f"Content-Disposition {d.header('content-disposition')}")
ok(d.header("x-content-type-options") == "nosniff", "nosniff")
ok(out.get(f"/attachments/{aid}").status in (403, 404), "non-membre : téléchargement refusé")
r = chloe.submit(f"/notes/{nid}", "attach", files={"doc": ("gros.bin", b"x" * (2 * 1024 * 1024 + 1))})
ok(r.status == 413 or form_error(r), f"fichier trop gros refusé ({r.status})")
r = chloe.submit(f"/notes/{nid}", "attach", files={"doc": ("max.bin", b"y" * (2 * 1024 * 1024))})
ok(len(r.testids("attachment")) == 2, "fichier de 2 Mio pile accepté")
r = chloe.submit(f"/notes/{nid}", "attach", files={"doc": ("vide.txt", b"")})
ok(form_error(r) and len(r.testids("attachment")) == 2, "fichier vide refusé")
r = chloe.submit(f"/notes/{nid}", "attach", files={"doc": ("a/b/", b"z")})
ok(form_error(r), "nom vide refusé")
for i in range(8):
    r = chloe.submit(f"/notes/{nid}", "attach", files={"doc": (f"f{i}.txt", b"z")})
r = chloe.submit(f"/notes/{nid}", "attach", files={"doc": ("onze.txt", b"z")})
ok(form_error(r) and len(r.testids("attachment")) == 10, "11e pièce jointe refusée")
r = chloe.submit(f"/notes/{nid}", "remove_attachment", match={"attachment_id": aid})
ok(len(r.testids("attachment")) == 9, "retirer une pièce jointe")
ok(api(B, "GET", f"/api/notes/{nid}", TA).json()["attachment_count"] == 9, "attachment_count")

# --- D. Membres : rôle, retrait, quitter, transfert ----------------------------
r = ana.submit(f"/notebooks/{nb}/members", "change_role", {"role": "editor"}, match={"user_id": api(B, "GET", "/api/me", TB) and str(2)})
ok(dict(zip(r.attr("member-row", "data-email"), r.attr("member-row", "data-role")))["ben@example.test"] == "editor", "changer un rôle")
r = ben.submit(f"/notebooks/{nb}/members", "remove_member", lingot_then := None) if False else ben.submit(f"/notebooks/{nb}/members", "remove_member")
ok(ben.last[0] == "/", "quitter mène à /")
ok(ben.get(f"/notebooks/{nb}").status in (403, 404) and ben.get(f"/notes/{nid}").status in (403, 404), "après quitter : plus d'accès")
r = ana.submit(f"/notebooks/{nb}/members", "transfer_owner", match={"user_id": "3"})
roles = dict(zip(r.attr("member-row", "data-email"), r.attr("member-row", "data-role")))
ok(roles == {"chloé@example.test": "owner", "ana@example.test": "editor"}, f"transfert {roles}")
ok(r.attr("member-row", "data-email")[0] == "chloé@example.test", "nouvel owner en tête")

# --- J. API ------------------------------------------------------------------------
ok(api(B, "GET", "/api/me").status == 401 and api(B, "GET", "/api/me").json()["error"]["code"] == "unauthorized", "API sans jeton : 401 unauthorized")
ok(api(B, "GET", "/api/me", "lgt_faux").status == 401, "jeton invalide : 401")
a = api(B, "POST", "/api/notebooks", TO, {"name": "API carnet"})
ok(a.status == 201 and set(a.json()) == {"id", "name", "role", "note_count", "created_at"} and a.json()["role"] == "owner", f"POST carnet {a.status} {a.text[:100]}")
anb = a.json()["id"]
ok(api(B, "POST", "/api/notebooks", TO, {"name": ""}).json()["error"]["code"] == "invalid", "nom vide : invalid")
ok(api(B, "POST", "/api/notebooks", TO, {}).status == 400, "nom manquant : 400")
ok(api(B, "PATCH", f"/api/notebooks/{anb}", TO, {"name": "API 2"}).json()["name"] == "API 2", "PATCH carnet")
a = api(B, "POST", f"/api/notebooks/{anb}/members", TO, {"email": "Ana@example.test", "role": "reader"})
ok(a.status == 201 and a.json() == {"user_id": 1, "email": "ana@example.test", "name": a.json()["name"], "role": "reader"}, f"POST membre {a.text}")
ok(api(B, "POST", f"/api/notebooks/{anb}/members", TO, {"email": "ana@example.test", "role": "reader"}).json()["error"]["code"] == "invalid", "déjà membre : invalid")
ok(api(B, "POST", f"/api/notebooks/{anb}/members", TO, {"email": "zz@zz", "role": "reader"}).status == 400, "sans compte : 400")
ok(api(B, "POST", f"/api/notebooks/{anb}/members", TO, {"email": "ben@example.test", "role": "admin"}).json()["error"]["code"] == "invalid", "rôle invalide : invalid")
ok(api(B, "POST", f"/api/notebooks/{anb}/members", TO, {"email": "ben@example.test", "role": "owner"}).json()["error"]["code"] == "invalid", "rôle owner : invalid")
ok(api(B, "POST", f"/api/notebooks/{anb}/members", TA, {"email": "ben@example.test", "role": "reader"}).status == 403, "reader invite : 403")
ok(api(B, "POST", f"/api/notebooks/{anb}/members", TB, {"email": "ben@example.test", "role": "reader"}).status == 404, "non-membre invite : 404")
ok(api(B, "PATCH", f"/api/notebooks/{anb}/members/1", TO, {"role": "editor"}).json()["role"] == "editor", "PATCH membre")
ok(api(B, "PATCH", f"/api/notebooks/{anb}/members/30", TO, {"role": "reader"}).json()["error"]["code"] == "invalid", "rôle de l'owner : invalid")
ok(api(B, "PATCH", f"/api/notebooks/{anb}/members/2", TO, {"role": "reader"}).status == 404, "membre inexistant : 404")
a = api(B, "POST", f"/api/notebooks/{anb}/notes", TA, {"title": "Note API", "body": "a\nb", "pinned": True, "remind_on": "2027-04-01", "keywords": ["Réunion", "équipe", "réunion"]})
ok(a.status == 201, f"POST note {a.status} {a.text[:200]}")
n = a.json()
ok(list(n) == ["id", "notebook_id", "title", "body", "author", "version", "created_at", "updated_at", "pinned", "remind_on", "keywords", "attachment_count"], f"forme de la note {list(n)}")
ok(n["keywords"] == ["réunion", "équipe"] and n["pinned"] is True and n["remind_on"] == "2027-04-01" and n["author"]["email"] == "ana@example.test", "valeurs de la note")
an = n["id"]
ok(api(B, "POST", f"/api/notebooks/{anb}/notes", TA, {"title": "x", "keywords": ["a b"]}).json()["error"]["code"] == "invalid", "mot-clé invalide : invalid")
ok(api(B, "POST", f"/api/notebooks/{anb}/notes", TA, {"title": "x", "keywords": [f"k{i}" for i in range(11)]}).status == 400, "11 mots-clés : 400")
ok(api(B, "POST", f"/api/notebooks/{anb}/notes", TA, {"title": "x", "remind_on": "2027-13-01"}).json()["error"]["code"] == "invalid", "date invalide : invalid")
a = api(B, "PUT", f"/api/notes/{an}", TA, {"title": "Note API 2", "body": "c", "version": 1})
ok(a.status == 200 and a.json()["version"] == 2, f"PUT {a.text[:100]}")
a = api(B, "PUT", f"/api/notes/{an}", TA, {"title": "Note API 3", "body": "c", "version": 1})
ok(a.status == 409 and a.json()["error"]["code"] == "conflict", "PUT périmé : 409 conflict")
ok(api(B, "PUT", f"/api/notes/{an}", TA, {"title": "Note API 3", "body": "c", "version": 7}).status == 409, "PUT futur : 409")
ok(api(B, "PUT", f"/api/notes/{an}", TA, {"title": "Note API 3", "body": "c"}).status == 400, "PUT sans version : 400")
ok(api(B, "PUT", f"/api/notes/{an}", TA, {"title": "", "body": "c", "version": 2}).json()["error"]["code"] == "invalid", "PUT titre vide : invalid")
a = api(B, "PATCH", f"/api/notes/{an}", TA, {"keywords": ["Zèbre", "abc"]})
ok(a.status == 200 and a.json()["keywords"] == ["abc", "zèbre"] and a.json()["version"] == 2 and a.json()["pinned"] is True, f"PATCH mots-clés {a.text[:300]}")
a = api(B, "PATCH", f"/api/notes/{an}", TA, {"pinned": False, "remind_on": None})
ok(a.json()["pinned"] is False and a.json()["remind_on"] is None and a.json()["keywords"] == ["abc", "zèbre"], "PATCH épingle et rappel")
kw = {k["word"] if isinstance(k, dict) else k: 1 for k in []}
a = api(B, "GET", f"/api/notebooks/{anb}/notes?keyword=zèbre".replace("è", "%C3%A8"), TA)
ok([x["id"] for x in a.json()["rows"]] == [an], "API filtre mot-clé")
a = api(B, "GET", f"/api/notes/{an}/versions", TA)
ok(a.status == 200 and [v["version"] for v in a.json()["rows"]] == [2, 1] and set(a.json()["rows"][0]) == {"version", "title", "body", "author", "created_at"}, f"versions {a.text[:200]}")
a = api(B, "POST", f"/api/notes/{an}/versions/1/restore", TA)
ok(a.status == 200 and a.json()["version"] == 3 and a.json()["title"] == "Note API", f"restore {a.status}")
ok(api(B, "POST", f"/api/notes/{an}/versions/1/restore", TA).json()["version"] == 3, "restore identique : pas de version")
ok(api(B, "POST", f"/api/notes/{an}/versions/99/restore", TA).status == 404, "restore inexistante : 404")
ok(api(B, "GET", f"/api/notes/{an}", TB).status == 404, "note d'un autre carnet : 404")
ok(api(B, "GET", "/api/notes/999999", TA).status == 404, "note inexistante : 404")
ok(api(B, "GET", "/api/search?q=a", TA).json()["error"]["code"] == "invalid", "recherche refusée : invalid")
ok(api(B, "GET", "/api/search", TA).status == 400, "recherche sans q : 400")
ok(api(B, "GET", f"/api/notebooks/1/notes?limit=0", TA).status == 400 and api(B, "GET", f"/api/notebooks/1/notes?limit=101", TA).status == 400, "limit hors bornes : 400")
ok(api(B, "GET", f"/api/notebooks/1/notes?limit=", TA).status == 400, "limit vide : 400")
ok(api(B, "GET", f"/api/notebooks/1/notes?cursor=nimporte", TA).status == 400, "curseur forgé : 400")
# Pagination complète du carnet 1 (111 notes) par 7
seen, cur = [], None
while True:
    a = api(B, "GET", f"/api/notebooks/1/notes?limit=7" + (f"&cursor={cur}" if cur else ""), TA).json()
    seen += [x["id"] for x in a["rows"]]
    cur = a["next_cursor"]
    if not cur:
        break
ok(len(seen) == len(set(seen)) == api(B, "GET", "/api/notebooks/1", TA).json()["note_count"], f"pagination : chaque ligne une fois ({len(seen)})")
a = api(B, "GET", "/api/notebooks", TA).json()
ok(a["next_cursor"] is None and [x["name"] for x in a["rows"]] == sorted(x["name"] for x in a["rows"]), "liste de carnets triée")
ok(api(B, "POST", f"/api/notebooks/{anb}/owner", TO, {"user_id": 30}).json()["error"]["code"] == "invalid", "transférer à soi : invalid")
ok(api(B, "POST", f"/api/notebooks/{anb}/owner", TO, {"user_id": 2}).json()["error"]["code"] == "invalid", "transférer à un non-membre : invalid")
a = api(B, "POST", f"/api/notebooks/{anb}/owner", TO, {"user_id": 1})
ok(a.status == 200 and a.json()["role"] == "editor", f"transférer : vu par l'ancien owner {a.text}")
ok(api(B, "DELETE", f"/api/notebooks/{anb}/members/1", TA).json()["error"]["code"] == "invalid", "owner ne quitte pas : invalid")
ok(api(B, "DELETE", f"/api/notebooks/{anb}/members/30", TO).status == 204, "quitter par l'API : 204")
ok(api(B, "DELETE", f"/api/notes/{an}", TA).status == 204 and api(B, "GET", f"/api/notes/{an}", TA).status == 404, "DELETE note")
ok(api(B, "GET", f"/api/notebooks/{anb}", TA).json()["note_count"] == 0, "compteur après suppression")
ok(api(B, "DELETE", f"/api/notebooks/{anb}", TA).status == 204 and api(B, "GET", f"/api/notebooks/{anb}", TA).status == 404, "DELETE carnet")

# --- K. Sécurité -------------------------------------------------------------------
r = ana.get("/")
csp = r.header("content-security-policy") or ""
ok("default-src" in csp and "unsafe-inline" not in csp.split("script-src")[-1][:40] if "script-src" in csp else "default-src 'self'" in csp, f"CSP {csp}")
t = Session(B)
t.get("/login")
r = t.raw("POST", "/_action/auth_login", b"", {})
rr = Session(B)
rr.login("user5@example.test", "motdepasse5")
ok(True, "")
rs = Session(B)
x = rs.get("/login")
f = rs.form(x, "auth_login")
from urllib.parse import urlencode as ue
resp = rs.raw("POST", f["action"], ue(dict(f["fields"], email="user5@example.test", password="motdepasse5")).encode(), {"Content-Type": "application/x-www-form-urlencoded"})
sc = resp.header("set-cookie") or ""
ok("httponly" in sc.lower(), f"cookie HttpOnly ({sc[:120]})")

# --- L. Concurrence -----------------------------------------------------------------
a = api(B, "POST", f"/api/notebooks/{nb}/notes", TC, {"title": "Concurrente", "body": "v1"})
cn = a.json()["id"]
res = []
def put(i):
    res.append(api(B, "PUT", f"/api/notes/{cn}", TC, {"title": f"T{i}", "body": "v", "version": 1}).status)
th = [threading.Thread(target=put, args=(i,)) for i in range(16)]
[x.start() for x in th]; [x.join() for x in th]
ok(res.count(200) == 1 and res.count(409) == 15, f"16 PUT simultanés : une seule réussite {sorted(res)}")
before = api(B, "GET", f"/api/notebooks/{nb}", TC).json()["note_count"]
def create(i):
    api(B, "POST", f"/api/notebooks/{nb}/notes", TC, {"title": f"C{i}", "keywords": ["conc"]})
th = [threading.Thread(target=create, args=(i,)) for i in range(20)]
[x.start() for x in th]; [x.join() for x in th]
r = chloe.get(f"/notebooks/{nb}")
kf = dict(zip(r.attr("keyword-filter", "data-word"), r.attr("keyword-filter", "data-count")))
ok(api(B, "GET", f"/api/notebooks/{nb}", TC).json()["note_count"] == before + 20 and kf.get("conc") == "20", "20 créations simultanées : compteurs exacts")
res = []
def restore(i):
    res.append(api(B, "POST", f"/api/notes/{cn}/versions/1/restore", TC).json().get("version"))
th = [threading.Thread(target=restore, args=(i,)) for i in range(5)]
[x.start() for x in th]; [x.join() for x in th]
vs = [v["version"] for v in api(B, "GET", f"/api/notes/{cn}/versions?limit=100", TC).json()["rows"]]
ok(len(vs) == len(set(vs)), f"versions uniques {vs}")

print(f"{N - len(FAILS)}/{N} vérifications passées")
for f in FAILS:
    print(" -", f)

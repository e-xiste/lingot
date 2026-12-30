#!/usr/bin/env python3
"""Convertit les CSV de l'annexe D en CSV d'import Lingot (un fichier par table)."""
import csv
import sys
from datetime import datetime, timedelta, timezone

src, dst = sys.argv[1], sys.argv[2]


def rows(name):
    with open(f"{src}/{name}", newline="", encoding="utf-8") as f:
        yield from csv.DictReader(f)


def writer(name, header):
    f = open(f"{dst}/{name}", "w", newline="", encoding="utf-8")
    w = csv.writer(f, lineterminator="\n")
    w.writerow(header)
    return f, w


fu, wu = writer("auth_user.csv", ["id", "email", "password"])
fp, wp = writer("profiles.csv", ["id", "user_id", "name", "role"])
for r in rows("users.csv"):
    wu.writerow([r["id"], r["email"].strip().lower(), r["password"]])
    wp.writerow([r["id"], r["id"], r["name"], r["role"]])
fu.close()
fp.close()

f, w = writer("services.csv", ["id", "name", "duration_min", "price_cents", "active"])
for r in rows("services.csv"):
    w.writerow([r["id"], r["name"], r["duration_min"], r["price_cents"], r["active"]])
f.close()

f, w = writer("codes.csv", ["id", "code", "percent", "valid_until", "max_uses", "active"])
for r in rows("codes.csv"):
    w.writerow([r["id"], r["code"], r["percent"], r["valid_until"], r["max_uses"], r["active"]])
f.close()

cols = ["id", "client_id", "staff_id", "service_id", "start", "end_at", "duration_min",
        "price_cents", "code_id", "discount_percent", "discount_cents", "total_cents",
        "status", "cancel_reason", "created_at", "reminded_at"]
f, w = writer("bookings.csv", cols)
for r in rows("bookings.csv"):
    start = datetime.strptime(r["start"], "%Y-%m-%dT%H:%M:%SZ").replace(tzinfo=timezone.utc)
    r["end_at"] = (start + timedelta(minutes=int(r["duration_min"]))).strftime("%Y-%m-%dT%H:%M:%SZ")
    w.writerow([r[c] for c in cols])
f.close()

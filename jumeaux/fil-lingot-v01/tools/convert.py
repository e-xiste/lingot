#!/usr/bin/env python3
"""Convertit les CSV de l'annexe C en un CSV par table Lingot (lingot import)."""
import csv
import sys

src, dst = sys.argv[1], sys.argv[2]
csv.field_size_limit(1 << 24)


def rows(name):
    with open(f"{src}/{name}", newline="", encoding="utf-8") as f:
        r = csv.reader(f)
        next(r, None)
        yield from r


def writer(name, header):
    f = open(f"{dst}/{name}", "w", newline="", encoding="utf-8")
    w = csv.writer(f, lineterminator="\n")
    w.writerow(header)
    return f, w


fu, wu = writer("auth_user.csv", ["id", "email", "password"])
fp, wp = writer("profiles.csv", ["id", "user_id", "handle", "name"])
users = []
for uid, email, password, handle, name in rows("users.csv"):
    wu.writerow([uid, email.lower(), password])
    wp.writerow([uid, uid, handle, name])
    users.append(uid)
fu.close()
fp.close()

f, w = writer("posts.csv", ["id", "author_id", "reply_to", "is_reply", "body", "created_at"])
for pid, author, reply_to, body, created in rows("posts.csv"):
    w.writerow([pid, author, reply_to, "true" if reply_to else "false", body, created])
f.close()

f, w = writer("follows.csv", ["id", "follower_id", "followee_id", "own", "created_at"])
n = 0
for follower, followee, created in rows("follows.csv"):
    n += 1
    w.writerow([n, follower, followee, "false", created])
for uid in users:
    n += 1
    w.writerow([n, uid, uid, "true", "2000-01-01T00:00:00Z"])
f.close()

f, w = writer("likes.csv", ["id", "user_id", "post_id", "created_at"])
n = 0
for user, post, created in rows("likes.csv"):
    n += 1
    w.writerow([n, user, post, created])
f.close()

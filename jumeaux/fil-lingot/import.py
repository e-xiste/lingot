#!/usr/bin/env python3
"""Convertit les CSV de l'annexe C vers un CSV par table de Lingot.

Calcule les compteurs et écrit le fil (`timeline`) : pour chaque compte, ses
messages et les 200 derniers de chaque compte suivi.
"""
import csv
import os
import sys
from collections import defaultdict

FEED_PER_FOLLOWEE = 200


def rows(path):
    with open(path, newline="", encoding="utf-8") as f:
        r = csv.reader(f)
        next(r)
        yield from r


def main(src, out):
    os.makedirs(out, exist_ok=True)

    def writer(name, header):
        f = open(os.path.join(out, name), "w", newline="", encoding="utf-8")
        w = csv.writer(f, lineterminator="\n")
        w.writerow(header)
        return f, w

    post_count = defaultdict(int)
    follower_count = defaultdict(int)
    following_count = defaultdict(int)
    like_count = defaultdict(int)
    reply_count = defaultdict(int)

    # Messages : compteurs, puis messages récents par auteur.
    posts = []
    by_author = defaultdict(list)
    for pid, author, reply_to, body, created in rows(os.path.join(src, "posts.csv")):
        posts.append((pid, author, reply_to, body, created))
        post_count[author] += 1
        if reply_to:
            reply_count[reply_to] += 1
        by_author[author].append((created, int(pid)))
    for lst in by_author.values():
        lst.sort(reverse=True)

    follows = list(rows(os.path.join(src, "follows.csv")))
    for follower, followee, _ in follows:
        follower_count[followee] += 1
        following_count[follower] += 1

    f, w = writer("likes.csv", ["id", "user_id", "post_id", "created_at"])
    for i, (uid, pid, created) in enumerate(rows(os.path.join(src, "likes.csv")), 1):
        like_count[pid] += 1
        w.writerow([i, uid, pid, created])
    f.close()

    fu, wu = writer("auth_user.csv", ["id", "email", "password"])
    fp, wp = writer("profiles.csv", ["id", "user_id", "handle", "name", "post_count",
                                      "follower_count", "following_count"])
    for uid, email, password, handle, name in rows(os.path.join(src, "users.csv")):
        wu.writerow([uid, email.strip().lower(), password])
        wp.writerow([uid, uid, handle, name, post_count[uid], follower_count[uid],
                     following_count[uid]])
    fu.close()
    fp.close()

    f, w = writer("posts.csv", ["id", "author_id", "reply_to", "is_reply", "body", "created_at",
                                "like_count", "reply_count"])
    for pid, author, reply_to, body, created in posts:
        w.writerow([pid, author, reply_to, "true" if reply_to else "false", body, created,
                    like_count[pid], reply_count[pid]])
    f.close()
    del posts

    f, w = writer("follows.csv", ["id", "follower_id", "followee_id", "created_at"])
    for i, (follower, followee, created) in enumerate(follows, 1):
        w.writerow([i, follower, followee, created])
    f.close()

    # Fil : ses propres messages, puis ceux des comptes suivis.
    f, w = writer("timeline.csv", ["id", "owner", "post_id", "author_id", "created_at"])
    n = 0
    for author, lst in by_author.items():
        for created, pid in lst:
            n += 1
            w.writerow([n, author, pid, author, created])
    for follower, followee, _ in follows:
        for created, pid in by_author.get(followee, ())[:FEED_PER_FOLLOWEE]:
            n += 1
            w.writerow([n, follower, pid, followee, created])
    f.close()


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])

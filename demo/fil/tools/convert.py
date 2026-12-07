#!/usr/bin/env python3
"""Convertit les quatre CSV du cahier (users, posts, follows, likes) en un CSV
par table de l'application Fil, pour `lingot import app --dir <sortie>`.

Calcule aussi ce que l'application tient à jour d'elle-même : compteurs des
profils et des messages, et le fil d'accueil (table feed) : pour chaque compte,
ses messages et les 200 derniers messages de chaque compte qu'il suit."""
import csv, sys, os, heapq
from datetime import datetime, timezone

FEED_PER_FOLLOW = 200


def ts(v):
    """Instant en `AAAA-MM-JJTHH:MM:SSZ` (UTC)."""
    v = v.strip()
    if not v:
        return datetime.now(timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ')
    if v.isdigit():
        return datetime.fromtimestamp(int(v), timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ')
    s = v.replace(' ', 'T')
    if s.endswith('Z'):
        s = s[:-1] + '+00:00'
    if len(s) == 10:
        s += 'T00:00:00'
    d = datetime.fromisoformat(s)
    if d.tzinfo is None:
        d = d.replace(tzinfo=timezone.utc)
    d = d.astimezone(timezone.utc)
    if d.microsecond:
        return d.strftime('%Y-%m-%dT%H:%M:%S.%fZ')
    return d.strftime('%Y-%m-%dT%H:%M:%SZ')


def rows(path):
    with open(path, newline='', encoding='utf-8') as f:
        yield from csv.DictReader(f)


def main(src, dst):
    os.makedirs(dst, exist_ok=True)
    w = lambda name, cols: _writer(os.path.join(dst, name + '.csv'), cols)

    users = []
    for r in rows(os.path.join(src, 'users.csv')):
        users.append((int(r['id']), r['email'].strip().lower(), r['password'], r['handle'], r['name']))

    # Messages : par auteur, pour le fil ; compteurs de réponses.
    posts = []
    by_author = {}
    reply_count = {}
    for r in rows(os.path.join(src, 'posts.csv')):
        pid, aid = int(r['id']), int(r['author_id'])
        rt = r['reply_to'].strip()
        created = ts(r['created_at'])
        posts.append((pid, aid, rt, r['body'], created))
        by_author.setdefault(aid, []).append((created, pid))
        if rt:
            reply_count[int(rt)] = reply_count.get(int(rt), 0) + 1
    for lst in by_author.values():
        lst.sort(reverse=True)

    like_count = {}
    fl, lk = w('likes', ['id', 'user_id', 'post_id', 'created_at'])
    seen = set()
    n = 0
    for r in rows(os.path.join(src, 'likes.csv')):
        key = (int(r['user_id']), int(r['post_id']))
        if key in seen:
            continue
        seen.add(key)
        n += 1
        lk.writerow([n, key[0], key[1], ts(r['created_at'])])
        like_count[key[1]] = like_count.get(key[1], 0) + 1
    fl.close()
    del seen

    fp, pw = w('posts', ['id', 'author_id', 'reply_to', 'body', 'like_count', 'reply_count', 'created_at'])
    for pid, aid, rt, body, created in posts:
        pw.writerow([pid, aid, rt, body, like_count.get(pid, 0), reply_count.get(pid, 0), created])
    fp.close()
    del posts, like_count, reply_count

    follower_count, following_count = {}, {}
    ff, fw = w('follows', ['id', 'follower_id', 'followee_id', 'created_at'])
    fe, ew = w('feed', ['id', 'owner_id', 'author_id', 'post_id', 'created_at'])
    feed_id = 0
    following = {}
    n = 0
    for r in rows(os.path.join(src, 'follows.csv')):
        a, b = int(r['follower_id']), int(r['followee_id'])
        if a == b or b in following.setdefault(a, set()):
            continue
        following[a].add(b)
        n += 1
        fw.writerow([n, a, b, ts(r['created_at'])])
        follower_count[b] = follower_count.get(b, 0) + 1
        following_count[a] = following_count.get(a, 0) + 1
    ff.close()
    # Fil : les miens, et les 200 derniers de chaque compte suivi.
    for uid, *_ in users:
        for created, pid in by_author.get(uid, []):
            feed_id += 1
            ew.writerow([feed_id, uid, uid, pid, created])
        for b in following.get(uid, ()):
            for created, pid in by_author.get(b, [])[:FEED_PER_FOLLOW]:
                feed_id += 1
                ew.writerow([feed_id, uid, b, pid, created])
    fe.close()

    fa, aw = w('auth_user', ['id', 'email', 'password'])
    fr, rw = w('profiles', ['id', 'user_id', 'handle', 'name', 'post_count', 'follower_count', 'following_count'])
    for uid, email, pwd, handle, name in users:
        aw.writerow([uid, email, pwd])
        rw.writerow([uid, uid, handle, name, len(by_author.get(uid, [])),
                     follower_count.get(uid, 0), following_count.get(uid, 0)])
    fa.close(); fr.close()
    print(f'users={len(users)} follows={n} feed={feed_id}', file=sys.stderr)


def _writer(path, cols):
    f = open(path, 'w', newline='', encoding='utf-8')
    wr = csv.writer(f)
    wr.writerow(cols)
    return f, wr


if __name__ == '__main__':
    main(sys.argv[1], sys.argv[2])

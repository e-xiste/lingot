#!/usr/bin/env python3
"""Petit jeu d'essai au format du cahier : 40 comptes ordinaires, un compte
« star » (id 1) suivi par N autres (défaut 3000)."""
import csv, sys, os, random
random.seed(7)
out = sys.argv[1]
nfans = int(sys.argv[2]) if len(sys.argv) > 2 else 3000
os.makedirs(out, exist_ok=True)
users = [(1, 'star@example.test', 'password1', 'star', 'La Star')]
for i in range(2, 42):
    users.append((i, f'user{i}@example.test', 'password1', f'user{i}', f'Utilisateur {i}'))
for i in range(42, 42 + nfans):
    users.append((i, f'fan{i}@example.test', 'password1', f'fan{i}', f'Fan {i}'))
with open(f'{out}/users.csv', 'w', newline='') as f:
    w = csv.writer(f); w.writerow(['id', 'email', 'password', 'handle', 'name']); w.writerows(users)
posts = []
pid = 0
# star : 300 messages ; ordinaires : 5 chacun.
for k in range(300):
    pid += 1
    posts.append((pid, 1, '', f'Message {k} de la star, avec une virgule, et des "guillemets"', f'2026-01-01 {k//60:02d}:{k%60:02d}:00'))
for u in range(2, 42):
    for k in range(5):
        pid += 1
        rt = str(random.randint(1, 300)) if k == 4 else ''
        posts.append((pid, u, rt, f'Message {k} de user{u}', f'2026-02-{1+k:02d}T10:{u:02d}:00Z'))
with open(f'{out}/posts.csv', 'w', newline='') as f:
    w = csv.writer(f); w.writerow(['id', 'author_id', 'reply_to', 'body', 'created_at']); w.writerows(posts)
follows = []
for u in range(2, 42 + nfans):
    follows.append((u, 1, '2026-01-15T00:00:00Z'))
for u in range(2, 42):
    for v in random.sample(range(2, 42), 10):
        if v != u:
            follows.append((u, v, '2026-01-16T00:00:00Z'))
with open(f'{out}/follows.csv', 'w', newline='') as f:
    w = csv.writer(f); w.writerow(['follower_id', 'followee_id', 'created_at']); w.writerows(follows)
likes = []
for u in range(2, 42 + nfans):
    likes.append((u, 300, '2026-02-10T00:00:00Z'))
for u in range(2, 42):
    for p in random.sample(range(1, pid + 1), 5):
        likes.append((u, p, '2026-02-11T00:00:00Z'))
with open(f'{out}/likes.csv', 'w', newline='') as f:
    w = csv.writer(f); w.writerow(['user_id', 'post_id', 'created_at']); w.writerows(likes)
print(len(users), len(posts), len(follows), len(likes))

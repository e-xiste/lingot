"""Jeu de données de la page des graphiques de la vitrine (`/charts`).

Chiffres inventés, sans secret, produits par un générateur à graine fixe :
le fichier est le même à chaque lancement.

Usage : python3 examples/ui/tools/figures.py > examples/ui/seed/figures.csv
puis `lingot import examples/ui/app --dir examples/ui/seed`.
"""

import csv
import datetime
import math
import random
import sys

rnd = random.Random(14122026)
rows = []


def add(panel, label="", day="", minute="", series="", amount="", units="", rate=""):
    rows.append([len(rows) + 1, panel, label, day, minute, series, amount, units, rate])


def month(i):
    return datetime.date(2026 + (i // 12), i % 12 + 1, 1).isoformat()


# Chiffre d'affaires par mois : une série, une date par point.
for i in range(12):
    add("revenue", day=month(i), amount=f"{18000 + 2400 * i + rnd.randint(-2500, 2500):.2f}")

# Ventes par région : six mois, trois séries.
for i in range(6):
    for region, base in (("North", 420), ("South", 310), ("West", 180)):
        add("regions", day=month(i), series=region, units=base + 25 * i + rnd.randint(-60, 60))

# Résultat par trimestre : des valeurs négatives.
for q, vals in zip(("Q1", "Q2", "Q3", "Q4"), ((1200, -450, 300), (900, -800, 150), (-300, -200, 500), (1600, 250, -120))):
    for series, v in zip(("Products", "Services", "Licences"), vals):
        add("result", label=q, series=series, amount=f"{v:.2f}")

# Pages les plus vues : libellés longs, barres horizontales.
for label, n in (
    ("Home", 48210),
    ("Pricing", 21980),
    ("Documentation, getting started with a first application", 17344),
    ("Blog", 9120),
    ("Changelog", 4310),
    ("Careers", 1890),
    ("Legal notice", 240),
    ("Écart <b>&amp; \"quotes\"", 12),
):
    add("pages", label=label, units=n)

# Budget par équipe et par poste : barres horizontales empilées.
for team in ("Engineering", "Design", "Sales", "Support"):
    for post, base in (("Salaries", 300), ("Tools", 60), ("Travel", 25)):
        add("budget", label=team, series=post, amount=f"{base * rnd.uniform(0.5, 1.6):.2f}")

# Visites par jour : quatre-vingt-dix jours, trois séries, axe de dates.
start = datetime.date(2026, 9, 15)
for d in range(90):
    day = (start + datetime.timedelta(days=d)).isoformat()
    for series, base, amp in (("Organic", 900, 180), ("Direct", 520, 90), ("Referral", 260, 120)):
        week = 0.75 if (start + datetime.timedelta(days=d)).weekday() >= 5 else 1.0
        add("visits", day=day, series=series, units=int((base + d * 3 + amp * math.sin(d / 6.0)) * week + rnd.randint(-40, 40)))

# Charge d'un serveur : un point par heure sur deux jours.
for h in range(48):
    add("load", day="2026-12-12", minute=h * 60, rate=f"{0.35 + 0.25 * math.sin(h / 3.8) + rnd.uniform(-0.05, 0.05):.6f}")

# Trafic par source : aires empilées, douze mois.
for i in range(12):
    for series, base in (("Search", 40), ("Social", 22), ("Email", 12), ("Ads", 8)):
        add("traffic", day=month(i), series=series, units=int(base * (1 + i * 0.09) + rnd.randint(-4, 4)))

# Parts de marché : cinq parts ; puis onze, dont le reste est regroupé.
for label, v in (("Chrome", 6510), ("Safari", 1870), ("Edge", 520), ("Firefox", 270), ("Opera", 210)):
    add("browsers", label=label, units=v)
for i, v in enumerate((310, 240, 180, 150, 120, 90, 70, 50, 40, 30, 20)):
    add("langs", label=f"Language {i + 1}", units=v)

# États limites : une valeur, de très grands nombres, de très petits.
add("one", label="Only", units=42)
for label, v in (("2022", 812_000_000_000), ("2023", 1_240_000_000_000), ("2024", 1_930_000_000_000), ("2025", 2_715_000_000_000)):
    add("huge", label=label, units=v)
for i in range(8):
    add("tiny", label=f"T{i + 1}", rate=f"{0.000012 + 0.000004 * math.sin(i) + i * 0.000001:.6f}")

# Mille points : la borne relevée par déclaration.
value = 100.0
for d in range(1000):
    value += rnd.uniform(-3, 3.2)
    add("long", day=(datetime.date(2024, 1, 1) + datetime.timedelta(days=d)).isoformat(), amount=f"{value:.2f}")

out = csv.writer(sys.stdout, lineterminator="\n")
out.writerow(["id", "panel", "label", "day", "minute", "series", "amount", "units", "rate"])
out.writerows(rows)

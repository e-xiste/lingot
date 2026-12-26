"""Écrit app/qmode.lingot et app/templates/_qrows.html : douze vues du filtre q
(4 tris x 3 tailles, page N numérotée), sans `sort` ni `limit` implicites qu'une
valeur refusée changerait en page 400."""
import os

HERE = os.path.dirname(os.path.abspath(__file__))
SORTS = [("pd", "-population", "c.population desc, c.id"), ("pa", "population", "c.population, c.id"),
         ("na", "name", "c.name, c.id"), ("nd", "-name", "c.name desc, c.id")]
SIZES = [25, 50, 100]
views, loads, params, rows, pager = [], [], [], [], []
for key, sort, order in SORTS:
    for n in SIZES:
        v = f"q_{key}{n}"
        cur = f"{v}_cursor"
        views.append(f"""view {v}(q text = null, country text = null, s text = null, size int = null) as
  select c.id, c.name, c.country, c.population, fr(c.population) as pop_fr
  from cities c
  where coalesce(:s, '-population') = '{sort}' and coalesce(:size, 25) = {n}
    and length(trim(:q)) between 2 and 50
    and contains(lower(c.name), lower(trim(:q)))
    and (:country is null or c.country = :country)
  order by {order}
  page {n} numbered 200000 scan (cities);
policy {v}: public;
""")
        loads.append(f"  load {v} = {v}(q => :q, country => :country, s => :sort, size => :size, page => :page)")
        rows.append(f"{{{{#each {v}.rows as c}}}}{{{{> row c=c}}}}{{{{/each}}}}")

with open(os.path.join(HERE, "..", "app", "qmode.lingot"), "w") as f:
    f.write("-- Généré par tools/gen_q.py : filtre q, 4 tris x 3 tailles, page N numérotée.\n\n")
    f.write("\n".join(views))
with open(os.path.join(HERE, "..", "app", "templates", "_qrows.html"), "w") as f:
    f.write("\n".join(rows) + "\n")
print("\n".join(loads))

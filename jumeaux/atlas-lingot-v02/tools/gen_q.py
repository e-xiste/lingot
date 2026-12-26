"""Écrit app/qmode.lingot et app/templates/_qmode.html : douze vues du filtre q
(4 tris x 3 tailles), chacune avec son curseur, car un paramètre implicite
(sort, limit, page numbered) refusé rendrait toute la page /cities en 400."""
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
        views.append(f"""view {v}(q text = null, country text = null, s text = null, size int = null, pg int = null, via int = null) as
  select c.id, c.name, c.country, c.population, fr(c.population) as pop_fr
  from cities c
  where coalesce(:s, '-population') = '{sort}' and coalesce(:size, 25) = {n}
    and length(trim(:q)) between 2 and 50
    and (coalesce(:pg, 1) = 1 or :via = 1)
    and contains(lower(c.name), lower(trim(:q)))
    and (:country is null or c.country = :country)
  order by {order}
  page {n} scan (cities);
policy {v}: public;
""")
        params.append(f"{cur} text = null")
        loads.append(f"  load {v} = {v}(q => :q, country => :country, s => :sort, size => :size, pg => :page, via => :via, cursor => :{cur})")
        rows.append(f"{{{{#each {v}.rows as c}}}}{{{{> row c=c}}}}{{{{/each}}}}")
        base = "/cities?q={{params.q}}&amp;country={{params.country}}&amp;sort={{params.sort}}&amp;size={{params.size}}"
        pager.append(f"""{{{{#if {v}.next_cursor}}}}<a data-testid="page-next" rel="next" href="{base}&amp;page={{{{flags.next}}}}&amp;via=1&amp;{cur}={{{{{v}.next_cursor}}}}&amp;back={{{{params.{cur}}}}}">Page suivante →</a>{{{{/if}}}}""")
        pager.append(f"""{{{{#if flags.prev > 1}}}}{{{{#if params.{cur}}}}}{{{{#if params.back}}}}<a data-testid="page-prev" rel="prev" href="{base}&amp;page={{{{flags.prev}}}}&amp;via=1&amp;{cur}={{{{params.back}}}}">← Page précédente</a>{{{{/if}}}}{{{{/if}}}}{{{{/if}}}}""")

with open(os.path.join(HERE, "..", "app", "qmode.lingot"), "w") as f:
    f.write("-- Généré par tools/gen_q.py : filtre q, 4 tris x 3 tailles, un curseur par vue.\n\n")
    f.write("\n".join(views))
with open(os.path.join(HERE, "..", "app", "templates", "_qrows.html"), "w") as f:
    f.write("\n".join(rows) + "\n")
with open(os.path.join(HERE, "..", "app", "templates", "_qpager.html"), "w") as f:
    f.write("\n".join(pager) + "\n")
print(",\n                ".join(params))
print("\n".join(loads))

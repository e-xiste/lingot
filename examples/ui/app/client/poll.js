// Module client de la vitrine : un sondage en barres.
// `host` : l'élément `lingot-module="poll"` ; `data` : les lignes de son
// `lingot-data`, en JSON ; `lingot.act` appelle une action de
// `lingot-actions`, `lingot.read` relit les lignes.
export default function (host, data, lingot) {
  const status = document.createElement("p");
  status.setAttribute("role", "status");
  const list = document.createElement("div");
  list.className = "flex flex-col gap-2";
  host.replaceChildren(list, status);

  function draw({ rows }) {
    const max = Math.max(1, ...rows.map((r) => r.votes));
    list.replaceChildren(
      ...rows.map((r) => {
        const button = document.createElement("button");
        button.type = "button";
        button.className = "flex items-center gap-3 text-left";
        const bar = document.createElement("meter");
        bar.max = max;
        bar.value = r.votes;
        bar.setAttribute("aria-hidden", "true");
        const text = document.createElement("span");
        text.textContent = `${r.label}: ${r.votes}`;
        button.append(bar, text);
        button.addEventListener("click", async () => {
          try {
            await lingot.act("vote", { id: r.id });
            status.textContent = `Voted for ${r.label}.`;
            draw(await lingot.read());
          } catch (e) {
            status.textContent = `The vote failed (${e.code || e.status}).`;
          }
        });
        return button;
      }),
    );
  }
  draw(data);
  // Appelée quand `lingot-live` relit la page : un autre visiteur a voté.
  return draw;
}

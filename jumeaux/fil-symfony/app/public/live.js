// Live feed (annex A.1): every 2 s, ask the server for the head of the feed
// and put the posts not shown yet at the top. The compose form is untouched.
(() => {
  const feed = document.getElementById('feed');
  if (!feed || !feed.dataset.live) return;
  const maxId = () => Math.max(0, ...[...feed.querySelectorAll(':scope > [data-post-id]')].map(e => +e.dataset.postId));
  let busy = false;
  async function poll() {
    if (busy) return;
    busy = true;
    try {
      const r = await fetch('/feed/live?after=' + maxId(), {credentials: 'same-origin', headers: {Accept: 'text/html'}});
      if (!r.ok) return;
      const tpl = document.createElement('template');
      tpl.innerHTML = await r.text();
      const fresh = [...tpl.content.querySelectorAll('[data-testid="post"]')]
        .filter(p => !feed.querySelector(':scope > [data-post-id="' + p.dataset.postId + '"]'));
      for (const p of fresh.reverse()) {
        p.classList.add('fresh');
        feed.prepend(p);
      }
    } catch (e) { /* network hiccup: next tick */ } finally { busy = false; }
  }
  setInterval(poll, 2000);
})();

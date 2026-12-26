// Captures Chrome headless par CDP : node shot.js <sortie> <port chrome> <cookie> <chemin>... ; JS de la page désactivé.
const [out, cport, cookie, ...paths] = process.argv.slice(2);
const base = 'http://127.0.0.1:' + (process.env.PORT || 8100);
(async () => {
  const list = await (await fetch(`http://127.0.0.1:${cport}/json/new?about:blank`, { method: 'PUT' })).json();
  const ws = new WebSocket(list.webSocketDebuggerUrl);
  await new Promise((r) => ws.onopen = r);
  let id = 0; const pend = {};
  ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id && pend[d.id]) { pend[d.id](d.result); delete pend[d.id]; } };
  const send = (method, params = {}) => new Promise((r) => { pend[++id] = r; ws.send(JSON.stringify({ id, method, params })); });
  await send('Page.enable'); await send('Network.enable');
  await send('Emulation.setScriptExecutionDisabled', { value: true });
  for (const c of cookie.split('; ').filter(Boolean)) {
    const [name, value] = c.split('=');
    await send('Network.setCookie', { name, value, url: base });
  }
  await send('Emulation.setDeviceMetricsOverride', { width: +(process.env.W || 1200), height: 900, deviceScaleFactor: 1, mobile: false });
  let i = 0;
  for (const p of paths) {
    await send('Page.navigate', { url: base + p });
    await new Promise((r) => setTimeout(r, 700));
    const shot = await send('Page.captureScreenshot', { format: 'png', captureBeyondViewport: !process.env.VIEWPORT });
    require('fs').writeFileSync(`${out}-${i++}.png`, Buffer.from(shot.data, 'base64'));
  }
  ws.close(); process.exit(0);
})();

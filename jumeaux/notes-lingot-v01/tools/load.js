// Charge HTTP : node load.js <scénario.json> <secondes> <connexions>
// scénario : {"requests":[{"method","path","headers","body"}], "put": [{"id","token","version"}]}
const http = require('http');
const fs = require('fs');
const [file, secs, conns] = [process.argv[2], +process.argv[3], +process.argv[4]];
const sc = JSON.parse(fs.readFileSync(file));
const agent = new http.Agent({ keepAlive: true, maxSockets: conns });
const lat = []; let errs = 0, codes = {};
const end = Date.now() + secs * 1000;
let k = 0;
function one(req) {
  return new Promise((res) => {
    const t = process.hrtime.bigint();
    const r = http.request({ host: '127.0.0.1', port: +(process.env.PORT || 8100), method: req.method || 'GET',
      path: req.path, headers: req.headers || {}, agent }, (rs) => {
      rs.resume();
      rs.on('end', () => { lat.push(Number(process.hrtime.bigint() - t) / 1e6); codes[rs.statusCode] = (codes[rs.statusCode] || 0) + 1; res(rs.statusCode); });
    });
    r.on('error', () => { errs++; res(0); });
    if (req.body) r.write(req.body);
    r.end();
  });
}
async function worker(w) {
  while (Date.now() < end) {
    if (sc.put) {
      const p = sc.put[w % sc.put.length];
      const body = JSON.stringify({ title: 'charge ' + (p.version + 1), body: 'texte ' + Math.random(), version: p.version });
      const code = await one({ method: 'PUT', path: '/api/notes/' + p.id, body,
        headers: { 'authorization': 'Bearer ' + p.token, 'content-type': 'application/json', 'content-length': Buffer.byteLength(body) } });
      if (code === 200) p.version++;
    } else {
      await one(sc.requests[k++ % sc.requests.length]);
    }
  }
}
(async () => {
  const t0 = Date.now();
  await Promise.all([...Array(conns).keys()].map(worker));
  const dt = (Date.now() - t0) / 1000;
  lat.sort((a, b) => a - b);
  const q = (p) => lat[Math.min(lat.length - 1, Math.floor(lat.length * p))].toFixed(2);
  console.log(JSON.stringify({ requests: lat.length, rps: Math.round(lat.length / dt), p50: q(0.5), p90: q(0.9), p99: q(0.99), max: q(0.9999), errors: errs, codes }));
})();

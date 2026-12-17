// Fetches Stremio's own streaming server once, checks it's exactly the version Wisp was tested with, and runs it.
const fs = require('fs'), path = require('path'), crypto = require('crypto'), net = require('net');
const VERSION = '4.21.1', SUM = '405eb494d6708406a30e716c3cfb5abae7a5e9c7a8b79446d64c3f821385930f';
const dir = process.env.APP_PATH, file = path.join(dir, 'server.js'), conf = path.join(dir, 'server-settings.json');
const right = b => crypto.createHash('sha256').update(b).digest('hex') === SUM;
const have = () => { try { return right(fs.readFileSync(file)) } catch { return false } };

// It would answer anyone on the same Wi-Fi. Here it only answers this PC.
const listen = net.Server.prototype.listen;
net.Server.prototype.listen = function (port, ...rest) {
  if (!(Number(port) >= 11470 && Number(port) <= 12470)) return listen.call(this, port, ...rest);
  return listen.call(this, { port: Number(port), host: '127.0.0.1' }, ...rest.filter(f => typeof f === 'function'));
};

// Where it may keep video while you watch: on this PC's own drive if Wisp lives there, otherwise a little memory, never the stick.
function settings() {
  const GB = 2 ** 30; let s = {}, free = 0;
  try { s = JSON.parse(fs.readFileSync(conf)) } catch { }
  try { const f = fs.statfsSync('/run/cache'); fs.accessSync('/run/cache', fs.constants.W_OK); free = f.bavail * f.bsize } catch { }
  if (free > 20 * GB) { s.cacheRoot = '/run/cache'; if (!(s.cacheSize > 0)) s.cacheSize = 2 * GB } else { s.cacheRoot = dir; s.cacheSize = 0 }
  fs.writeFileSync(conf, JSON.stringify(s, null, 4));
}

(async () => {
  fs.mkdirSync(dir, { recursive: true });
  if (!have()) {
    const r = await fetch(`https://dl.strem.io/server/v${VERSION}/desktop/server.js`, { signal: AbortSignal.timeout(60000) });
    if (!r.ok) throw new Error(`Stremio answered with error ${r.status}`);
    const b = Buffer.from(await r.arrayBuffer());
    if (!right(b)) throw new Error("the streaming server isn't the version Wisp expects, so it wasn't run");
    fs.writeFileSync(file, b);
  }
  settings(); require(file);
})().catch(e => { console.error('Streaming server: ' + e.message); process.exit(1) });

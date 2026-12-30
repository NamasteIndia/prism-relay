// The server the benchmark downloads from (bench.py starts it): any path is a file of ?size= bytes.
//   throttle=<bytes/s>   for each connection     limit=<n>    more connections than that get a 503
//   drop=<0..1>          chance that a connection breaks before each 256 KiB
//   run=<id>             groups the requests for GET /stats?run=<id>
// It answers on every 127.x.y.z, so that each measurement can have a host of its own: some apps remember
// how many connections a host took.
// The content is one block of random bytes over and over. Its length is a prime number, so that a part
// saved in the wrong place changes the file's SHA-256.
import { createCipheriv } from 'node:crypto';
import { createServer } from 'node:http';

const BLOCK = 67108859;
const CHUNK = 256 * 1024;
const cipher = createCipheriv('aes-128-ctr', 'prism-benchmark!', Buffer.alloc(16));
const once = cipher.update(Buffer.alloc(BLOCK));
const block = Buffer.concat([once, once.subarray(0, CHUNK)]);
const runs = new Map();
const statsOf = (id) => {
  if (!runs.has(id)) runs.set(id, { requests: 0, active: 0, peak: 0, refused: 0, dropped: 0, bytes: 0, first: 0, last: 0 });
  return runs.get(id);
};

const server = createServer((req, res) => {
  const url = new URL(req.url, 'http://localhost');
  const get = (name, or) => Number(url.searchParams.get(name) ?? or);
  const stats = statsOf(url.searchParams.get('run') ?? '');
  if (url.pathname === '/stats') return res.end(JSON.stringify(stats));
  const size = get('size', 1e6);
  const throttle = get('throttle', 0);
  const limit = get('limit', 0);
  const drop = get('drop', 0);
  stats.requests++;
  stats.first ||= Date.now();
  if (limit && stats.active >= limit) {
    stats.refused++;
    res.writeHead(503, { 'retry-after': '1', connection: 'close', 'content-length': 0 });
    return res.end();
  }
  const range = /^bytes=(\d+)-(\d*)$/.exec(req.headers.range ?? '');
  const start = range ? Number(range[1]) : 0;
  const end = range && range[2] ? Math.min(Number(range[2]), size - 1) : size - 1;
  if (start >= size) {
    res.writeHead(416, { 'content-range': `bytes */${size}`, 'content-length': 0 });
    return res.end();
  }
  res.writeHead(range ? 206 : 200, {
    'content-type': 'application/octet-stream',
    'content-disposition': `attachment; filename="${url.pathname.slice(1)}"`,
    'accept-ranges': 'bytes',
    etag: `"${url.pathname.slice(1)}-${size}"`,
    'content-length': end - start + 1,
    ...(range ? { 'content-range': `bytes ${start}-${end}/${size}` } : {}),
  });
  if (req.method === 'HEAD') return res.end();
  stats.active++;
  stats.peak = Math.max(stats.peak, stats.active);
  let open = true;
  let timer;
  res.on('close', () => {
    open = false;
    clearTimeout(timer);
    stats.active--;
  });
  const began = performance.now();
  let at = start;
  const send = () => {
    while (open && at <= end) {
      if (throttle) {
        const wait = began + ((at - start) / throttle) * 1000 - performance.now();
        if (wait > 2) {
          timer = setTimeout(send, wait);
          return;
        }
      }
      if (drop && at > start && Math.random() < drop * (throttle ? 0.25 : 1)) {
        stats.dropped++;
        return res.destroy();
      }
      // Throttled connections get small pieces, so that the last one is on time too.
      const n = Math.min(end - at + 1, throttle ? 64 * 1024 : CHUNK);
      const from = at % BLOCK;
      at += n;
      stats.bytes += n;
      stats.last = Date.now();
      if (!res.write(block.subarray(from, from + n))) return void res.once('drain', send);
    }
    if (open) res.end();
  };
  send();
});
server.keepAliveTimeout = 30000;
server.listen(Number(process.argv[2] ?? 8099), '0.0.0.0', () => console.log('listening'));

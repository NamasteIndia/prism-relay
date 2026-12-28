// A local file server for scripts/measure-usage.ps1: any path is a file of ?size= bytes, with ranges.
import { createServer } from 'node:http';

const block = Buffer.alloc(256 * 1024, 'prism relay ');
createServer((req, res) => {
  const size = Number(new URL(req.url, 'http://localhost').searchParams.get('size') ?? 1e9);
  const range = /^bytes=(\d+)-(\d*)$/.exec(req.headers.range ?? '');
  const start = range ? Number(range[1]) : 0;
  const end = range && range[2] ? Math.min(Number(range[2]), size - 1) : size - 1;
  res.writeHead(range ? 206 : 200, {
    'content-type': 'application/octet-stream',
    'accept-ranges': 'bytes',
    etag: `"${size}"`,
    'content-length': end - start + 1,
    ...(range ? { 'content-range': `bytes ${start}-${end}/${size}` } : {}),
  });
  if (req.method === 'HEAD') return res.end();
  let left = end - start + 1;
  const send = () => {
    while (left > 0) {
      const n = Math.min(left, block.length);
      left -= n;
      if (!res.write(n === block.length ? block : block.subarray(0, n))) return res.once('drain', send);
    }
    res.end();
  };
  send();
}).listen(8099, '127.0.0.1', () => console.log('listening'));

// Compares downloads through every relay region with direct ones, from the computer it runs on.
//
//   node relay-regions.mjs --worker "https://prism-relay-{id}.<account>.workers.dev" --key-file <file> --out <file.json>
//        --file singapore
//        [--main <address of another Worker>] [--seconds 6] [--cap 25] [--budget 1000] [--top 6] [--only tokyo,paris]
//
// Like Prism Relay it opens 16 connections, each asking for its own part of the file. One download at a time, or they
// would share the line; each ends after --seconds or --cap MB. First every region once per file, then the best --top
// of each file twice more. Direct downloads in between show how steady the line is. It stops at --budget MB.
// Workers' free plan: 100,000 requests a day; one file takes about 700. A file takes up to 5 minutes; without
// --file all three run one after the other. The key is only read from its file, never printed.
import { readFileSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import https from 'node:https';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';

// Not behind Cloudflare, where Workers can't connect to. They refuse browsers' names, hence UA.
export const FILES = [
  { id: 'singapore', url: 'https://sin-speed.hetzner.com/1GB.bin' },
  { id: 'germany', url: 'https://fsn1-speed.hetzner.com/1GB.bin' },
  { id: 'us-east', url: 'https://ash-speed.hetzner.com/1GB.bin' },
];
const UA = 'prism-relay-benchmark/1';
const CONNECTIONS = 16;
const PART = 60_000_000;
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
export const median = (list) => {
  const s = [...list].sort((a, b) => a - b);
  return s.length ? (s[(s.length - 1) >> 1] + s[s.length >> 1]) / 2 : null;
};

/** One download: MB/s once it is up to speed, MB/s with the start, and the time to the first byte. */
export function measure({ url, relay, key }, { seconds, cap }) {
  const target = relay ? `${relay.replace(/\/$/, '')}/?url=${encodeURIComponent(url)}` : url;
  const lib = target.startsWith('https') ? https : http;
  const agent = new lib.Agent({ keepAlive: false, maxSockets: CONNECTIONS });
  return new Promise((done) => {
    const began = performance.now();
    const requests = [];
    const samples = [];
    const statuses = {};
    let bytes = 0;
    let first = null;
    let ended = 0;
    let colo = null;
    let over = false;
    const at = () => (performance.now() - began) / 1000;
    const finish = () => {
      if (over) return;
      over = true;
      clearInterval(sampler);
      clearTimeout(timer);
      const took = at();
      requests.forEach((r) => r.destroy());
      agent.destroy();
      // The last half of the time after the first byte: connections have reached their speed by then.
      const from = first === null ? 0 : first + (took - first) / 2;
      const start = samples.findLast((s) => s.t <= from) ?? { t: first ?? 0, bytes: 0 };
      const good = first !== null && took > start.t && (statuses[206] ?? 0) > 0;
      done({
        ok: good, steady: good ? (bytes - start.bytes) / 1e6 / (took - start.t) : 0, overall: bytes / 1e6 / took,
        first, took, mb: bytes / 1e6, connections: statuses[206] ?? 0, statuses, colo,
      });
    };
    const sampler = setInterval(() => samples.push({ t: at(), bytes }), 100);
    const timer = setTimeout(finish, seconds * 1000);
    const count = (what) => (statuses[what] = (statuses[what] ?? 0) + 1);
    const gone = () => ++ended === CONNECTIONS && finish();
    for (let i = 0; i < CONNECTIONS; i++) {
      const headers = { 'user-agent': UA, range: `bytes=${i * PART}-${(i + 1) * PART - 1}`, ...(relay ? { 'x-proxy-key': key } : {}) };
      const req = lib.get(target, { agent, headers }, (res) => {
        if (over) return;
        const why = res.headers['x-relay-error'];
        count(why ? `${res.statusCode} ${why}` : res.statusCode);
        colo ??= res.headers['x-relay-colo'] ?? null;
        res.on('close', gone);
        res.on('error', () => {});
        if (res.statusCode !== 206) return res.resume();
        res.on('data', (chunk) => {
          if (over) return;
          first ??= at();
          bytes += chunk.length;
          if (bytes >= cap * 1e6) finish();
        });
      });
      let answered = false;
      req.on('response', () => (answered = true));
      req.on('error', (e) => {
        if (over || answered) return;
        count(e.code ?? 'error');
        gone();
      });
      requests.push(req);
    }
  });
}

export function table(results, files) {
  const cell = (route, file) => {
    const mine = results.filter((r) => r.route === route && r.file === file);
    const good = mine.filter((r) => r.ok);
    return good.length ? { v: median(good.map((r) => r.steady)), text: `${median(good.map((r) => r.steady)).toFixed(1)}${mine.length > good.length ? ` (${mine.length - good.length} failed)` : ''}` } : { v: 0, text: mine.length ? '✘' : '—' };
  };
  const rows = [...new Set(results.map((r) => r.route))].map((route) => {
    const cells = files.map((f) => cell(route, f.id));
    const first = median(results.filter((r) => r.route === route && r.ok).map((r) => r.first));
    return { sum: cells.reduce((a, c) => a + c.v, 0), text: `| ${route} | ${cells.map((c) => c.text).join(' | ')} | ${first === null ? '—' : `${Math.round(first * 1000)} ms`} |` };
  });
  rows.sort((a, b) => b.sum - a.sum);
  return [`| Route | ${files.map((f) => f.id).join(' | ')} | First byte |`, `|---|${files.map(() => '---').join('|')}|---|`, ...rows.map((r) => r.text)].join('\n');
}

async function main() {
  const { values: a } = parseArgs({
    options: {
      worker: { type: 'string' }, main: { type: 'string' }, 'key-file': { type: 'string' }, out: { type: 'string' }, only: { type: 'string' },
      seconds: { type: 'string', default: '6' }, cap: { type: 'string', default: '25' }, budget: { type: 'string', default: '1000' }, top: { type: 'string', default: '6' },
      ids: { type: 'string' }, files: { type: 'string' }, file: { type: 'string' },
    },
  });
  const key = readFileSync(a['key-file'], 'utf8').trim();
  const files = (a.files ? JSON.parse(a.files) : FILES).filter((f) => !a.file || f.id === a.file);
  const ids = (a.ids ?? readFileSync(new URL('./regions.txt', import.meta.url), 'utf8')).split(/[\s,]+/).filter(Boolean);
  const wanted = a.only ? a.only.split(',') : ids;
  const routes = [...(a.main ? [{ id: 'automatic', relay: a.main }] : []), ...ids.filter((id) => wanted.includes(id)).map((id) => ({ id, relay: a.worker.replace('{id}', id) }))];
  const limits = { seconds: Number(a.seconds), cap: Number(a.cap) };
  const results = [];
  let used = 0;
  let requests = 0;
  const began = Date.now();
  const save = () => writeFileSync(a.out, JSON.stringify({ when: new Date(began).toISOString(), limits, usedMB: Math.round(used), requests, files, results }, null, 1));
  const run = async (route, file) => {
    if (used >= Number(a.budget)) return false;
    const r = await measure({ url: file.url, relay: route.relay, key }, limits);
    used += r.mb;
    if (route.relay) requests += CONNECTIONS;
    results.push({ route: route.id, file: file.id, at: Math.round((Date.now() - began) / 1000), ...r });
    console.log(`${file.id} via ${route.id}: ${r.steady.toFixed(1)} MB/s, first byte ${r.first?.toFixed(2) ?? '-'} s, ${r.connections} connections, ${JSON.stringify(r.statuses)}, ${Math.round(used)} MB used`);
    save();
    await sleep(300);
    return true;
  };
  const direct = { id: 'direct' };
  for (const file of files) {
    for (const [i, route] of routes.entries()) {
      if (i % 11 === 0) await run(direct, file);
      await run(route, file);
    }
  }
  for (let again = 0; again < 2; again++) {
    for (const file of files) {
      const speed = (route) => results.find((r) => r.route === route.id && r.file === file.id)?.steady ?? 0;
      const best = [...routes].sort((x, y) => speed(y) - speed(x)).slice(0, Number(a.top));
      const list = [direct, ...best, ...routes.filter((r) => r.id === 'automatic' && !best.includes(r))];
      for (const route of again ? list.reverse() : list) await run(route, file);
    }
  }
  if (used >= Number(a.budget)) console.log('STOPPED at the data budget: some routes were not measured');
  console.log(`\nMB/s (median)\n${table(results, files)}\n\n${Math.round(used)} MB, ${requests} requests to Workers, ${Math.round((Date.now() - began) / 1000)} s`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) await main();

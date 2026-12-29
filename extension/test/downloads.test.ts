import { describe, expect, it } from 'vitest';
import { downloadAction, fileKind, forTab, sameRows, shortTime, splitSpeed, graph } from '../src/shared/downloads';

describe('downloads in the popup', () => {
  it('pauses what runs or waits and continues what stopped', () => {
    expect(['queued', 'connecting', 'downloading', 'retrying'].map(downloadAction)).toEqual(Array(4).fill('pause'));
    expect(['idle', 'paused', 'failed'].map(downloadAction)).toEqual(Array(3).fill('resume'));
    expect(['processing', 'completed', 'something new'].map(downloadAction)).toEqual(Array(3).fill(undefined));
  });

  it('writes short times', () => {
    expect([4.4, 200, 7500].map(shortTime)).toEqual(['4s', '3m 20s', '2h 5m']);
  });

  it('knows when only the numbers changed', () => {
    const a = { downloadId: '1', name: 'a.zip', status: 'downloading', downloaded: 1 };
    expect(sameRows([a], [{ ...a, downloaded: 2 }])).toBe(true);
    expect(sameRows([a], [{ ...a, status: 'paused' }])).toBe(false);
    expect(sameRows([a], [])).toBe(false);
  });

  it('keeps a tab to its own downloads when the app is an older one', () => {
    const d = (downloadId: string, status: string) => ({ downloadId, status, name: 'a', downloaded: 0 });
    const old = { ok: true as const, active: 1, total: 3, downloads: [d('1', 'paused'), d('2', 'failed'), d('3', 'completed')] };
    expect(forTab(old, 'active').downloads.map((x) => x.downloadId)).toEqual(['1']);
    expect(forTab(old, 'failed').downloads.map((x) => x.downloadId)).toEqual(['2']);
    const now = { ...old, counts: { active: 1, failed: 1, completed: 1 } };
    expect(forTab(now, 'failed')).toBe(now);
  });

  it('splits a speed for the tiles', () => {
    expect([undefined, 0, 900, 11.7 * 2 ** 20].map(splitSpeed)).toEqual([['0', 'B/s'], ['0', 'B/s'], ['900', 'B/s'], ['11.7', 'MB/s']]);
  });

  it('knows a file by its extension', () => {
    expect(['a.MKV', 'b.mp3', 'c.tar.gz', 'd.pdf', 'setup.exe', 'e.webp', 'none', 'v1.2'].map(fileKind)).toEqual([
      'video', 'audio', 'archive', 'document', 'program', 'image', 'other', 'other',
    ]);
  });
});

describe('speed graphs', () => {
  it('follow the values, highest at the top', () => {
    const { line, area } = graph([0, 100, 50], 100, 30);
    const ys = [...line.matchAll(/([\d.]+)(?=C|$)/g)].map((m) => Number(m[1]));
    expect(ys[0]).toBe(29);
    expect(ys[1]).toBeLessThan(ys[2]!);
    expect(ys[2]).toBeLessThan(ys[0]!);
    expect(area.startsWith(line)).toBe(true);
    // Nothing moves: a flat line at the bottom, not a full one.
    expect(graph([0, 0], 100, 30).line).toBe('M0.0 29.0C50.0 29.0 50.0 29.0 100.0 29.0');
  });
});

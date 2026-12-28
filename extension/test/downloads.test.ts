import { describe, expect, it } from 'vitest';
import { downloadAction, sameRows, shortTime } from '../src/shared/downloads';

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
});

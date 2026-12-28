import type { PopupDownload } from './protocol';

export type DownloadAction = 'pause' | 'resume';

/** What the row's button does: running and waiting downloads pause, stopped ones go on. */
export function downloadAction(status: string): DownloadAction | undefined {
  switch (status) {
    case 'queued':
    case 'connecting':
    case 'downloading':
    case 'retrying':
      return 'pause';
    case 'idle':
    case 'paused':
    case 'failed':
      return 'resume';
    default:
      return undefined; // finished, or being finished
  }
}

/** Seconds as `45s`, `3m 20s` or `2h 5m`. */
export function shortTime(seconds: number): string {
  const s = Math.max(0, Math.round(seconds));
  if (s < 60) return `${s}s`;
  const m = Math.floor(s / 60);
  return m < 60 ? `${m}m ${s % 60}s` : `${Math.floor(m / 60)}h ${m % 60}m`;
}

/** Whether the lists show the same downloads in the same states: then only numbers changed. */
export function sameRows(a: PopupDownload[], b: PopupDownload[]): boolean {
  return a.length === b.length && a.every((d, i) => d.downloadId === b[i]!.downloadId && d.status === b[i]!.status && d.name === b[i]!.name);
}

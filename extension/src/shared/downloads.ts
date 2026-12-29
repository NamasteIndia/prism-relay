import { humanSize } from './media';
import type { DownloadsReply, DownloadsTab, PopupDownload } from './protocol';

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

/** The tab a download belongs in; `active` holds everything that is neither finished nor failed. */
export function tabOf(status: string): DownloadsTab {
  return status === 'failed' || status === 'completed' ? status : 'active';
}

/** The reply as one tab shows it: an app before 1.3.23 sends its first few downloads whatever the tab. */
export function forTab(r: DownloadsReply, tab: DownloadsTab): DownloadsReply {
  return r.counts ? r : { ...r, downloads: r.downloads.filter((d) => tabOf(d.status) === tab) };
}

/** A speed as its number and its unit: `['11.7', 'MB/s']`. */
export function splitSpeed(bytes: number | undefined): [string, string] {
  const [n, unit] = (humanSize(Math.round(bytes ?? 0)) || '0 B').split(' ');
  return [n!, `${unit}/s`];
}

export type FileKind = 'video' | 'audio' | 'image' | 'archive' | 'document' | 'program' | 'other';

const KINDS: [FileKind, RegExp][] = [
  ['video', /^(mp4|m4v|mkv|webm|mov|avi|wmv|flv|ogv|3gp|ts|mpe?g)$/],
  ['audio', /^(mp3|m4a|aac|ogg|oga|opus|flac|wav|wma|aiff?)$/],
  ['image', /^(jpe?g|png|gif|webp|avif|bmp|svg|tiff?|heic|ico|psd)$/],
  ['archive', /^(zip|rar|7z|tar|t?gz|bz2|xz|zst|iso|img|cab)$/],
  ['document', /^(pdf|docx?|xlsx?|pptx?|txt|md|csv|rtf|odt|ods|epub|mobi)$/],
  ['program', /^(exe|msi|msix|appx|apk|dmg|deb|rpm|jar|bat)$/],
];

export function fileKind(name: string): FileKind {
  const ext = /\.([a-z0-9]{1,5})$/i.exec(name)?.[1]?.toLowerCase() ?? '';
  return KINDS.find(([, re]) => re.test(ext))?.[0] ?? 'other';
}

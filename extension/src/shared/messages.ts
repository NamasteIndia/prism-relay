/** Messages between content scripts / popup / options and the background (field `kind`). */
import type { ElementSource, MediaItem } from './media';
import type { BatchKind, ControlRequest, DownloadsTab, VideoStream } from './protocol';
import type { StoredState } from './settings';

export type ConnectionState = 'unknown' | 'connected' | 'app_down' | 'host_missing' | 'error';

export interface ConnectionInfo {
  state: ConnectionState;
  appVersion?: string;
  error?: string;
  errorCode?: string;
  checkedAt?: number;
}

export interface VideoOption {
  id: string;
  label: string;
  detail?: string;
  /** `element` = a source of the hovered <video> itself; `stream` = anything else sniffed in the tab. */
  group: 'element' | 'video' | 'audio' | 'stream';
  /** For app-resolved formats. */
  formatId?: string;
  /** For sniffed streams. */
  stream?: VideoStream;
}

export interface VideoOptionsResult {
  source: 'probe' | 'sniffed';
  /** The page the app read the formats from (the hovered post on a feed); downloads use it. */
  pageUrl?: string;
  title?: string;
  options: VideoOption[];
  notice?: string;
}

export type InternalMessage =
  | { kind: 'bypass'; url?: string; ts: number }
  /** A magnet link was clicked; the reply's `ok` says whether the app took it. */
  | { kind: 'magnet'; url: string }
  | { kind: 'videoOptions'; pageUrl: string; title: string; sources?: ElementSource[]; postUrl?: string }
  | { kind: 'videoDownload'; pageUrl: string; title: string; option: VideoOption }
  | { kind: 'popupState'; tabId: number }
  /** Which version the background script is; ones before 1.3.24 don't know. */
  | { kind: 'version' }
  | { kind: 'refreshStatus' }
  | { kind: 'downloadMedia'; tabId: number; key: string }
  /** The popup's Clear: forget the media found on this tab so far (#234). */
  | { kind: 'clearMedia'; tabId: number }
  | { kind: 'collect'; tabId: number; mode: BatchKind; frameId?: number }
  /** The popup's downloads, and its buttons. The reply to `downloads` is a `DownloadsReply`. */
  | { kind: 'downloads'; tab?: DownloadsTab }
  | { kind: 'controlDownload'; downloadId: string; action: ControlRequest['action'] }
  /** The pictures the page shows, read when the popup asks (the reply is a `PageImage[]`), and one of them to download. */
  | { kind: 'pageImages'; tabId: number }
  | { kind: 'downloadImage'; tabId: number; url: string }
  /** A link pasted into the popup. */
  | { kind: 'addLink'; url: string; tabId: number }
  | { kind: 'setPaused'; paused: boolean }
  | { kind: 'openApp'; page?: 'main' | 'browserIntegration' | 'settings' }
  | { kind: 'syncSettings' }
  | { kind: 'saveSettings'; settings: unknown };

export interface PageImage {
  url: string;
  width: number;
  height: number;
  alt?: string;
}

export interface PopupState {
  connection: ConnectionInfo;
  media: MediaItem[];
  state: StoredState;
  tabUrl?: string;
}

export interface ActionResult {
  ok: boolean;
  error?: string;
  count?: number;
}

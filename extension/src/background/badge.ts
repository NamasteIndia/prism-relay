import { t } from '../shared/i18n';
import { api } from '../shared/api';
import { shortTime } from '../shared/downloads';
import { humanSize } from '../shared/media';
import type { ConnectionInfo } from '../shared/messages';
import type { ActivityReply } from '../shared/protocol';

const action = api.action;
const MEDIA = '#5b6cff';
const DOWNLOADS = '#0f8a5f';
const UPLOADS = '#e5484d';
const PROBLEM = '#e5484d';

/** What downloads and uploads now; `null` while nothing does. */
let activity: ActivityReply | null = null;
/** The badge has room for one number: with both going on, they take turns. */
let uploadsTurn = false;
let problem: string | null = null;

/** Per-tab media count. It covers the global badge, so it steps back while something downloads. */
export function setTabCount(tabId: number, count: number): void {
  if (tabId < 0 || activity) return;
  const text = count > 0 ? (count > 99 ? '99+' : String(count)) : null;
  action.setBadgeText({ tabId, text: text as string }).catch(() => {});
  // A tab's colour can't be taken back in Chromium, so one without a count gets the "!" badge's.
  action.setBadgeBackgroundColor({ tabId, color: text ? MEDIA : PROBLEM }).catch(() => {});
}

export const moves = (a: ActivityReply | null): boolean => !!a && (a.active > 0 || !!a.uploads);

/** How many downloads run (green), or how many torrents upload (red). */
export function activityBadge(a: ActivityReply, uploadsNow: boolean): { text: string; color: string } {
  const uploads = a.uploads ?? 0;
  const up = uploads > 0 && (uploadsNow || !a.active);
  const count = up ? uploads : a.active;
  return { text: count > 99 ? '99+' : String(count), color: up ? UPLOADS : DOWNLOADS };
}

export function activityTitle(a: ActivityReply): string {
  const down = a.active
    ? [
        a.active === 1 ? t('badgeOneDownload') : t('badgeDownloads', String(a.active)),
        // A running download never says 100.
        a.percent == null ? '' : `${Math.min(99, Math.floor(a.percent))}%`,
        a.speed ? `${humanSize(a.speed)}/s` : '',
        a.etaSeconds ? shortTime(a.etaSeconds) : '',
      ]
    : [];
  const up = a.uploads ? [a.uploads === 1 ? t('badgeOneUpload') : t('badgeUploads', String(a.uploads)), a.uploadSpeed ? `${humanSize(a.uploadSpeed)}/s` : ''] : [];
  const lines = [down, up].map((l) => l.filter(Boolean).join(' · ')).filter(Boolean);
  return `Prism Relay — ${lines.join('\n')}`;
}

function paint(): void {
  const badge = activity && activityBadge(activity, uploadsTurn);
  const [text, color, title] = activity && badge
    ? [badge.text, badge.color, activityTitle(activity)]
    : problem
      ? ['!', PROBLEM, `Prism Relay — ${problem}`]
      : ['', '', 'Prism Relay'];
  action.setBadgeText({ text }).catch(() => {});
  if (color) action.setBadgeBackgroundColor({ color }).catch(() => {});
  if (color) action.setBadgeTextColor?.({ color: '#ffffff' })?.catch(() => {});
  action.setTitle({ title }).catch(() => {});
}

/**
 * The running downloads and uploads on the toolbar icon. Returns whether the tabs need a change
 * too: the number appeared or went away, so their own counts leave or come back, or it has the
 * other colour (see activity.ts).
 */
export function showActivity(next: ActivityReply | null): boolean {
  const now = moves(next) ? next : null;
  if (!now && !activity) return false;
  const before = activity && activityBadge(activity, uploadsTurn).color;
  uploadsTurn = !!activity && !uploadsTurn;
  activity = now;
  paint();
  return before !== (now && activityBadge(now, uploadsTurn).color);
}

/** Takes a tab's own text away, so that the number shows on it, in its colour. */
export function clearTabBadge(tabId: number): void {
  action.setBadgeText({ tabId, text: null as unknown as string }).catch(() => {});
  action.setBadgeBackgroundColor({ tabId, color: activity ? activityBadge(activity, uploadsTurn).color : DOWNLOADS }).catch(() => {});
}

/** Global badge: "!" while the app/host is unreachable after a failed hand-off. */
export function showUnreachable(on: boolean, title?: string): void {
  problem = on ? (title ?? t('badgeUnreachable')) : null;
  if (on) activity = null;
  paint();
}

export function reflectConnection(c: ConnectionInfo): void {
  if (c.state === 'connected') showUnreachable(false);
  else if (c.state === 'host_missing') showUnreachable(true, t('badgeMissing'));
}

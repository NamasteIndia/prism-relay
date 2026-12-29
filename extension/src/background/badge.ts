import { t } from '../shared/i18n';
import { api } from '../shared/api';
import { shortTime } from '../shared/downloads';
import { humanSize } from '../shared/media';
import type { ConnectionInfo } from '../shared/messages';
import type { ActivityReply } from '../shared/protocol';

const action = api.action;
const MEDIA = '#5b6cff';
const PROGRESS = '#0f8a5f';
const PROBLEM = '#e5484d';

/** What downloads now; `null` while nothing does. */
let activity: ActivityReply | null = null;
let problem: string | null = null;

/** Per-tab media count. It covers the global badge, so it steps back while something downloads. */
export function setTabCount(tabId: number, count: number): void {
  if (tabId < 0 || activity) return;
  const text = count > 0 ? (count > 99 ? '99+' : String(count)) : null;
  action.setBadgeText({ tabId, text: text as string }).catch(() => {});
  // A tab's colour can't be taken back in Chromium, so one without a count gets the "!" badge's.
  action.setBadgeBackgroundColor({ tabId, color: text ? MEDIA : PROBLEM }).catch(() => {});
}

/** The percentage as a bare number, which the badge shows larger, or an arrow while no size is known. A running download never says 100. */
export function activityText(a: ActivityReply): string {
  return a.percent == null ? '↓' : String(Math.min(99, Math.floor(a.percent)));
}

export function activityTitle(a: ActivityReply): string {
  const parts = [
    a.active === 1 ? t('badgeOneDownload') : t('badgeDownloads', String(a.active)),
    a.percent == null ? '' : `${activityText(a)}%`,
    a.speed ? `${humanSize(a.speed)}/s` : '',
    a.etaSeconds ? shortTime(a.etaSeconds) : '',
  ];
  return `Prism Relay — ${parts.filter(Boolean).join(' · ')}`;
}

function paint(): void {
  const [text, color, title] = activity
    ? [activityText(activity), PROGRESS, activityTitle(activity)]
    : problem
      ? ['!', PROBLEM, `Prism Relay — ${problem}`]
      : ['', '', 'Prism Relay'];
  action.setBadgeText({ text }).catch(() => {});
  if (color) action.setBadgeBackgroundColor({ color }).catch(() => {});
  if (color) action.setBadgeTextColor?.({ color: '#ffffff' })?.catch(() => {});
  action.setTitle({ title }).catch(() => {});
}

/**
 * The running downloads' progress on the toolbar icon. Returns whether it appeared or went away:
 * then the tabs' own counts have to leave or come back (see activity.ts).
 */
export function showActivity(next: ActivityReply | null): boolean {
  const now = next && next.active > 0 ? next : null;
  if (!now && !activity) return false;
  const switched = !now || !activity;
  activity = now;
  paint();
  return switched;
}

/** Takes a tab's own text away, so that the progress shows on it. */
export function clearTabBadge(tabId: number): void {
  action.setBadgeText({ tabId, text: null as unknown as string }).catch(() => {});
  action.setBadgeBackgroundColor({ tabId, color: PROGRESS }).catch(() => {});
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

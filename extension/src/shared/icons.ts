/** Inline SVG icons (drawn for Prism; no third-party icon sets). */

/** The Prism Relay mark: a download arrow whose head is a prism. The stem takes the text colour. */
export function prismMark(size = 18): string {
  return `<svg class="prism-mark" width="${size}" height="${size}" viewBox="2 1.4 28 28" fill="none" aria-hidden="true">
<path d="M16 6.6V14" stroke="currentColor" stroke-width="5.8" stroke-linecap="round"/>
<path d="M12 13H6Q3.4 13 5.1 15L14.7 26.3Q15.3 27 16 27Z" fill="#ff6f7f"/>
<path d="M12 13H20L16 27Z" fill="#6f5cff"/>
<path d="M20 13H26Q28.6 13 26.9 15L17.3 26.3Q16.7 27 16 27Z" fill="#17c3b2"/>
</svg>`;
}

const s = (body: string, size = 16) =>
  `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${body}</svg>`;

export const icons = {
  download: (n?: number) => s('<path d="M12 4v11"/><path d="m7 10.5 5 5 5-5"/><path d="M5 19.5h14"/>', n),
  chevronDown: (n?: number) => s('<path d="m7 10 5 5 5-5"/>', n),
  check: (n?: number) => s('<path d="m5 12.5 4.5 4.5L19 7.5"/>', n),
  link: (n?: number) =>
    s('<path d="M10 14a4.5 4.5 0 0 0 6.4 0l2.8-2.8a4.5 4.5 0 0 0-6.4-6.4L11.6 6"/><path d="M14 10a4.5 4.5 0 0 0-6.4 0l-2.8 2.8a4.5 4.5 0 0 0 6.4 6.4l1.2-1.2"/>', n),
  image: (n?: number) =>
    s('<rect x="3.5" y="4.5" width="17" height="15" rx="3"/><circle cx="9" cy="10" r="1.6"/><path d="m4 17 4.5-4.5 3.5 3.5 2.5-2.5L20 19"/>', n),
  film: (n?: number) =>
    s('<rect x="3.5" y="5" width="17" height="14" rx="3"/><path d="m10.5 9.5 4 2.5-4 2.5z" fill="currentColor"/>', n),
  audio: (n?: number) => s('<path d="M9 17.5V6l10-2v11.5"/><circle cx="6.5" cy="17.5" r="2.5"/><circle cx="16.5" cy="15.5" r="2.5"/>', n),
  stream: (n?: number) => s('<path d="M4 7h16M4 12h16M4 17h10"/><path d="m17 15 3 2-3 2z" fill="currentColor"/>', n),
  gear: (n?: number) =>
    s('<circle cx="12" cy="12" r="3"/><path d="M19.4 13.5a7.6 7.6 0 0 0 0-3l2-1.6-2-3.4-2.4 1a7.6 7.6 0 0 0-2.6-1.5L14 2.5h-4l-.4 2.5A7.6 7.6 0 0 0 7 6.5l-2.4-1-2 3.4 2 1.6a7.6 7.6 0 0 0 0 3l-2 1.6 2 3.4 2.4-1a7.6 7.6 0 0 0 2.6 1.5l.4 2.5h4l.4-2.5a7.6 7.6 0 0 0 2.6-1.5l2.4 1 2-3.4z"/>', n),
  external: (n?: number) => s('<path d="M14 4.5h5.5V10"/><path d="M19.5 4.5 11 13"/><path d="M18 14v4.5a1 1 0 0 1-1 1H5.5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1H10"/>', n),
  alert: (n?: number) => s('<path d="M12 4 2.8 19.5h18.4z"/><path d="M12 10v4.2"/><path d="M12 17.2h.01"/>', n),
  refresh: (n?: number) => s('<path d="M19.5 12a7.5 7.5 0 1 1-2.2-5.3"/><path d="M19.5 4.5v4h-4"/>', n),
  pause: (n?: number) => s('<path d="M8.5 5.5v13M15.5 5.5v13"/>', n),
  play: (n?: number) => s('<path d="M8 5.5v13l10.5-6.5z"/>', n),
  plus: (n?: number) => s('<path d="M12 5v14M5 12h14"/>', n),
  trash: (n?: number) => s('<path d="M4.5 7h15"/><path d="M9.5 7V4.5h5V7"/><path d="m6.5 7 .8 12.5h9.4L17.5 7"/><path d="M10.3 11v5M13.7 11v5"/>', n),
  folder: (n?: number) => s('<path d="M3.5 18V6.5a1 1 0 0 1 1-1h4.6l2 2.5h7.4a1 1 0 0 1 1 1V11"/><path d="M3.5 18.5 6 11h15.5L19 18.5z"/>', n),
  chevronRight: (n?: number) => s('<path d="m10 7 5 5-5 5"/>', n),
  tasks: (n?: number) => s('<path d="m4 7 1.6 1.6L8.4 5.5"/><path d="m4 16 1.6 1.6 2.8-3.1"/><path d="M12 7h8M12 16.5h8"/>', n),
  sniffer: (n?: number) => s('<circle cx="12" cy="12" r="1.8" fill="currentColor"/><path d="M8.3 15.7a5.2 5.2 0 0 1 0-7.4M15.7 8.3a5.2 5.2 0 0 1 0 7.4"/><path d="M5.6 18.4a9 9 0 0 1 0-12.8M18.4 5.6a9 9 0 0 1 0 12.8"/>', n),
  activity: (n?: number) => s('<path d="M3 12.5h4l3-8 4.5 15 2.8-7H21"/>', n),
  file: (n?: number) => s('<path d="M6 3.5h8l4.5 4.5v12.5H6z"/><path d="M14 3.5V8h4.5"/>', n),
  document: (n?: number) => s('<path d="M6 3.5h8l4.5 4.5v12.5H6z"/><path d="M14 3.5V8h4.5"/><path d="M9 12.5h6.5M9 16h4.5"/>', n),
  archive: (n?: number) => s('<rect x="4" y="4.5" width="16" height="15" rx="2.5"/><path d="M12 4.5v2M12 8.5v2"/><rect x="10.3" y="12" width="3.4" height="4" rx="1"/>', n),
  program: (n?: number) => s('<rect x="3.5" y="5" width="17" height="14" rx="2.5"/><path d="M3.5 9h17"/><path d="m8 12 2 2-2 2M12.5 16H16"/>', n),
  computer: (n?: number) => s('<rect x="5" y="5" width="14" height="10" rx="1.8"/><path d="M3 18.5h18"/>', n),
  globe: (n?: number) => s('<circle cx="12" cy="12" r="8.5"/><path d="M3.5 12h17"/><path d="M12 3.5c2.6 2.4 3.8 5.2 3.8 8.5s-1.2 6.1-3.8 8.5c-2.6-2.4-3.8-5.2-3.8-8.5S9.4 5.9 12 3.5z"/>', n),
  code: (n?: number) => s('<path d="m8 7.5-4.5 4.5L8 16.5M16 7.5l4.5 4.5-4.5 4.5M13.5 5l-3 14"/>', n),
  shield: (n?: number) => s('<path d="M12 3.5 5 6v5.5c0 4.3 2.8 7.3 7 9 4.2-1.7 7-4.7 7-9V6z"/><path d="m9 12 2.2 2.2L15.2 10"/>', n),
  close: (n?: number) => s('<path d="m6.5 6.5 11 11M17.5 6.5l-11 11"/>', n),
};

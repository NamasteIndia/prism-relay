// Generates the Prism brand SVGs into assets/brand/.
import { writeFileSync, mkdirSync, readFileSync } from "node:fs";
// Run from anywhere: node assets/brand/_build/brand.mjs
import { join, dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const OUT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
mkdirSync(join(OUT, "tray"), { recursive: true });
const wm = JSON.parse(readFileSync(new URL("./wordmark.json", import.meta.url)));
const svg = (vb, body, w, h) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${vb}"${w ? ` width="${w}" height="${h}"` : ""} fill="none">\n${body}\n</svg>\n`;

// ---- the mark: a download arrow whose head is a prism, 32 grid ------------
const COLORS = ["#ff6f7f", "#6f5cff", "#17c3b2"]; // coral, violet, teal
const INK = "#1a1b34";
const STEM = "M16 6.6V14";
const FACETS = [
  "M12 13H6Q3.4 13 5.1 15L14.7 26.3Q15.3 27 16 27Z",
  "M12 13H20L16 27Z",
  "M20 13H26Q28.6 13 26.9 15L17.3 26.3Q16.7 27 16 27Z",
];
const stemPath = (c) => `<path d="${STEM}" stroke="${c}" stroke-width="5.8" stroke-linecap="round"/>`;
const facets = (c) => FACETS.map((d, i) => `<path d="${d}" fill="${c[i]}"/>`).join("\n  ");
const mark = (stem) => `${stemPath(stem)}
  ${facets(COLORS)}`;
// One colour: the side facets are lighter, so the prism still shows.
const monoMark = (c) => `<path d="M16 6.4V14" stroke="${c}" stroke-width="6" stroke-linecap="round"/>
  <path d="M11.6 13H5.4Q2.8 13 4.5 15L14.5 26.7L15 27Z" fill="${c}" fill-opacity=".6"/>
  <path d="M20.4 13H26.6Q29.2 13 27.5 15L17.5 26.7L17 27Z" fill="${c}" fill-opacity=".6"/>
  <path d="M11.6 13H20.4L16.9 26.8Q16 28.4 15.1 26.8Z" fill="${c}"/>`;

const VIEW = "2 1.4 28 28"; // the mark, centred, without the tile's margin
const logo = (body) => svg(VIEW, `  <title>Prism Relay</title>\n  ${body}`, 64, 64);
writeFileSync(join(OUT, "logo-mark.svg"), logo(mark("#7b7f96"))); // reads on light and dark
writeFileSync(join(OUT, "logo-mark-on-dark.svg"), logo(mark("#ffffff")));
writeFileSync(join(OUT, "logo-mark-mono.svg"), logo(monoMark("currentColor")));

// wordmarks: mark (64) + gap + "Prism Relay" set at 100px, scaled to height 64
function wordmark(ink, stem) {
  const s = 0.46; // 100px font → cap 33.5
  const tx = 64 + 12, ty = 32 + (wm.capHeight * s) / 2;
  const w = Math.ceil(tx + wm.width * s + 2);
  return svg(`0 0 ${w} 64`, `  <title>Prism Relay</title>
  <g transform="scale(${64 / 28}) translate(-2 -1.4)">${mark(stem)}</g>
  <path transform="translate(${tx} ${ty.toFixed(2)}) scale(${s})" fill="${ink}" d="${wm.d}"/>`, w, 64);
}
writeFileSync(join(OUT, "logo-wordmark-dark.svg"), wordmark("#eceef4", "#ffffff")); // for DARK backgrounds
writeFileSync(join(OUT, "logo-wordmark-light.svg"), wordmark("#111318", INK)); // for LIGHT backgrounds

// ---- app icon 1024: the mark on a white tile, with the margin and shadow of desktop icons ---
const TILE = { x: 64, y: 64, w: 896, h: 896, r: 206 };
const tileBg = (id, x1, y1, x2, y2) => `<linearGradient id="${id}" x1="${x1}" y1="${y1}" x2="${x2}" y2="${y2}" gradientUnits="userSpaceOnUse"><stop stop-color="#ffffff"/><stop offset="1" stop-color="#e9ebf7"/></linearGradient>`;
const bigIcon = (art) => `  <title>Prism Relay</title>
  <defs>
    ${tileBg("bg", 232, 64, 792, 960)}
    <filter id="shadow" x="-10%" y="-10%" width="120%" height="130%"><feGaussianBlur stdDeviation="18"/></filter>
  </defs>
  <rect x="${TILE.x}" y="${TILE.y + 18}" width="${TILE.w}" height="${TILE.h}" rx="${TILE.r}" fill="${INK}" opacity=".3" filter="url(#shadow)"/>
  <rect x="${TILE.x}" y="${TILE.y}" width="${TILE.w}" height="${TILE.h}" rx="${TILE.r}" fill="url(#bg)"/>
  <rect x="${TILE.x + 3}" y="${TILE.y + 3}" width="${TILE.w - 6}" height="${TILE.h - 6}" rx="${TILE.r - 3}" stroke="${INK}" stroke-opacity=".12" stroke-width="6"/>
  <g transform="translate(${TILE.x} ${TILE.y}) scale(${TILE.w / 32})">${art}</g>`;
writeFileSync(join(OUT, "app-icon.svg"), svg("0 0 1024 1024", bigIcon(mark(INK)), 1024, 1024));

// ---- small app icon (≤ 32 px), 32 grid: fills the square, edges on whole pixels ------------
const smallStem = `<path d="M16 6.8V15" stroke="${INK}" stroke-width="6" stroke-linecap="round"/>`;
const smallFacets = (c) => `<path d="M12 14H6Q3.4 14 5.1 16L14.7 27.3Q15.3 28 16 28Z" fill="${c[0]}"/>
  <path d="M12 14H20L16 28Z" fill="${c[1]}"/>
  <path d="M20 14H26Q28.6 14 26.9 16L17.3 27.3Q16.7 28 16 28Z" fill="${c[2]}"/>`;
const smallIcon = (art) => `  <title>Prism Relay</title>
  <defs>${tileBg("bg", 6, 0, 26, 32)}</defs>
  <rect width="32" height="32" rx="7.4" fill="url(#bg)"/>
  <rect x=".5" y=".5" width="31" height="31" rx="6.9" stroke="${INK}" stroke-opacity=".16"/>
  ${art}`;
writeFileSync(join(OUT, "app-icon-small.svg"), svg("0 0 32 32", smallIcon(`${smallStem}
  ${smallFacets(COLORS)}`), 32, 32));

// ---- tray icons, 16 grid -----------------------------------------------
const trayGlyph = (c) => `<g transform="scale(.5)">${monoMark(c)}</g>`;
const badges = {
  downloading: (fg) => `<path d="M12.5 10.4v4.1M10.9 13l1.6 1.6 1.6-1.6" stroke="${fg}" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"/>`,
  paused: (fg) => `<path d="M11.6 10.9v3.2M13.4 10.9v3.2" stroke="${fg}" stroke-width="1.3" stroke-linecap="round"/>`,
  error: (fg) => `<path d="M12.5 10.5v2.1" stroke="${fg}" stroke-width="1.4" stroke-linecap="round"/><circle cx="12.5" cy="14.3" r=".8" fill="${fg}"/>`,
};
const palettes = {
  light: { glyph: "#ffffff", downloading: ["#8e8cff", "#0b0c13"], paused: ["#f5b544", "#1a1203"], error: ["#ff6b6b", "#1a0505"] }, // for DARK taskbars
  dark: { glyph: "#1b1d24", downloading: ["#5653ea", "#ffffff"], paused: ["#b26b00", "#ffffff"], error: ["#d0343a", "#ffffff"] },  // for LIGHT taskbars
};
function tray(state, variant) {
  const P = palettes[variant];
  const hasBadge = state !== "idle";
  const glyph = trayGlyph(P.glyph);
  if (!hasBadge) return svg("0 0 16 16", `  ${glyph}`, 16, 16);
  const [bg, fg] = P[state];
  return svg("0 0 16 16", `  <defs><mask id="cut"><rect width="16" height="16" fill="#fff"/><circle cx="12.5" cy="12.5" r="4.6" fill="#000"/></mask></defs>
  <g mask="url(#cut)">${glyph}</g>
  <circle cx="12.5" cy="12.5" r="3.5" fill="${bg}"/>
  ${badges[state](fg)}`, 16, 16);
}
function trayTemplate(state) {
  const glyph = trayGlyph("#000");
  if (state === "idle") return svg("0 0 16 16", `  ${glyph}`, 16, 16);
  // badge is solid black with its glyph knocked out to alpha
  const knock = badges[state]("#000");
  return svg("0 0 16 16", `  <defs>
    <mask id="cut"><rect width="16" height="16" fill="#fff"/><circle cx="12.5" cy="12.5" r="4.6" fill="#000"/></mask>
    <mask id="badge"><circle cx="12.5" cy="12.5" r="3.5" fill="#fff"/>${knock}</mask>
  </defs>
  <g mask="url(#cut)">${glyph}</g>
  <rect width="16" height="16" fill="#000" mask="url(#badge)"/>`, 16, 16);
}
for (const st of ["idle", "downloading", "paused", "error"]) {
  for (const v of ["light", "dark"]) writeFileSync(join(OUT, "tray", `tray-${st}-${v}.svg`), tray(st, v));
  writeFileSync(join(OUT, "tray", `tray-${st}-template.svg`), trayTemplate(st));
}

// ---- icons the app recolours while it runs (app/src-tauri/src/accent.rs) -------------------
// Left half: the icon without its prism. Right half: how much of each facet covers a pixel, as
// red, green and blue. The app puts the accent's three shades there.
mkdirSync(join(OUT, "accent"), { recursive: true });
const MASK = ["#ff0000", "#00ff00", "#0000ff"];
// The middle facet comes first and reaches under the others, so no light seam is left between them.
const maskOf = (y) => `<path d="M11.4 ${y}H20.6L16.4 ${y + 14}H15.6Z" fill="${MASK[1]}"/>`;
const maskFacets = maskOf(13) + facets([MASK[0], "none", MASK[2]]);
const maskSmall = maskOf(14) + smallFacets([MASK[0], "none", MASK[2]]);
const pair = (file, size, base, mask) =>
  writeFileSync(join(OUT, "accent", file), svg(`0 0 ${size * 2} ${size}`, `  ${base}\n  <g transform="translate(${size} 0)">${mask}</g>`, size * 2, size));
pair("app-icon.svg", 1024, bigIcon(stemPath(INK)), `<g transform="translate(${TILE.x} ${TILE.y}) scale(${TILE.w / 32})">${maskFacets}</g>`);
pair("app-icon-small.svg", 32, smallIcon(smallStem), maskSmall);
for (const [variant, glyph, ink] of [["light", "#ffffff", "#1b1d24"], ["dark", "#1b1d24", "#ffffff"]]) {
  pair(`tray-idle-${variant}.svg`, 16, `<g transform="scale(.5)">${stemPath(glyph)}</g>`, `<g transform="scale(.5)">${maskFacets}</g>`);
  const cut = '<mask id="cut" maskUnits="userSpaceOnUse" x="0" y="0" width="16" height="16"><rect width="16" height="16" fill="#fff"/><circle cx="12.5" cy="12.5" r="4.6" fill="#000"/></mask>';
  pair(`tray-downloading-${variant}.svg`, 16,
    `<defs>${cut}</defs><g mask="url(#cut)"><g transform="scale(.5)">${stemPath(glyph)}</g></g><circle cx="12.5" cy="12.5" r="3.5" fill="${glyph}"/>${badges.downloading(ink)}`,
    `<g mask="url(#cut)"><g transform="scale(.5)">${maskFacets}</g></g>`);
}
console.log("brand svgs written");

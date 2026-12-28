/** The Prism Relay mark (assets/brand/logo-mark*.svg): a download arrow whose head is a prism.
 *  The prism takes the accent (`--logo-*` in tokens.css). The stem takes the text colour around it unless `stem` is set. */
export function LogoMark({ size = 22, stem = "currentColor" }: { size?: number; stem?: string }) {
  return (
    <svg width={size} height={size} viewBox="2 1.4 28 28" fill="none" aria-hidden="true" className="logo-mark">
      <path d="M16 6.6V14" stroke={stem} strokeWidth="5.8" strokeLinecap="round" />
      <path d="M12 13H6Q3.4 13 5.1 15L14.7 26.3Q15.3 27 16 27Z" fill="var(--logo-1)" />
      <path d="M12 13H20L16 27Z" fill="var(--logo-2)" />
      <path d="M20 13H26Q28.6 13 26.9 15L17.3 26.3Q16.7 27 16 27Z" fill="var(--logo-3)" />
    </svg>
  );
}

/** Mark on the white rounded brand tile, as in the app icon (the same in both themes). */
export function BrandTile({ size = 28 }: { size?: number }) {
  return (
    <span className="brand-tile" style={{ width: size, height: size, borderRadius: size * 0.23 }}>
      <LogoMark size={Math.round(size * 0.86)} stem="#1a1b34" />
    </span>
  );
}

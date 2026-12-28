//! The logo in the accent colour: the three shades of its prism, and icons recoloured with them.
//! The page does the same with CSS (`--logo-*` in app/src/design/tokens.css): keep them alike.

use crate::settings::Appearance;

pub type Rgb = [u8; 3];

/// The colour each preset gives the logo, the same under both themes. `None` for the default
/// accent (and unknown ones), which keeps the logo's own colours.
fn preset(accent: &str) -> Option<Rgb> {
    Some(match accent {
        "cyan" => [0x16, 0xa9, 0xcc],
        "emerald" => [0x17, 0xad, 0x75],
        "amber" => [0xeb, 0x9f, 0x1f],
        "rose" => [0xdc, 0x3f, 0x6c],
        "graphite" => [0x5a, 0x60, 0x72],
        _ => return None,
    })
}

fn parse_hex(hex: &str) -> Option<Rgb> {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// `share` of `c`, the rest `with`.
fn mix(c: Rgb, share: f64, with: u8) -> Rgb {
    c.map(|v| (f64::from(v) * share + f64::from(with) * (1.0 - share)).round() as u8)
}

/// WCAG relative luminance.
fn luminance(c: Rgb) -> f64 {
    let [r, g, b] = c.map(|v| {
        let v = f64::from(v) / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// A picked colour, moved towards black or white in steps of 5 % until its shades show on the
/// logo's white tile and on dark windows (`logoBase` in app/src/lib/color.ts).
fn visible(c: Rgb) -> Rgb {
    let towards = if luminance(c) > 0.5 { 0 } else { 255 };
    (0..=20)
        .map(|step| mix(c, 1.0 - f64::from(step) * 0.05, towards))
        .find(|m| (0.04..=0.5).contains(&luminance(*m)))
        .unwrap_or(c)
}

/// The accent's colour in the logo, or `None` for the logo's own colours.
pub fn logo_base(a: &Appearance) -> Option<Rgb> {
    if a.accent == "custom" {
        parse_hex(&a.custom_accent).map(visible)
    } else {
        preset(&a.accent)
    }
}

/// The left, middle and right facet of the prism: light, the colour itself, dark.
pub fn icon_shades(base: Rgb) -> [Rgb; 3] {
    [mix(base, 0.62, 255), base, mix(base, 0.72, 0)]
}

/// The facets in the tray, one step lighter on a dark taskbar and darker on a light one.
pub fn tray_shades(base: Rgb, light_taskbar: bool) -> [Rgb; 3] {
    if light_taskbar {
        [base, mix(base, 0.78, 0), mix(base, 0.58, 0)]
    } else {
        [mix(base, 0.45, 255), mix(base, 0.72, 255), base]
    }
}

/// An icon from a picture of twice its width (assets/brand/_build): on the left the icon without
/// its prism, on the right how much of each facet covers a pixel, as red, green and blue.
/// RGBA in and out.
pub fn recolour(rgba: &[u8], width: usize, shades: [Rgb; 3]) -> Vec<u8> {
    let half = width / 2;
    let mut out = Vec::with_capacity(rgba.len() / 2);
    for row in rgba.chunks_exact(width * 4) {
        let (base, mask) = row.split_at(half * 4);
        let (base, mask) = (base.as_chunks::<4>().0, mask.as_chunks::<4>().0);
        for (b, m) in base.iter().zip(mask) {
            let cover = [0, 1, 2].map(|i| f64::from(m[i]) * f64::from(m[3]) / 65025.0);
            let facets = cover.iter().sum::<f64>().min(1.0);
            let under = f64::from(b[3]) / 255.0 * (1.0 - facets);
            let alpha = under + facets;
            for ch in 0..3 {
                let colour: f64 = (0..3).map(|i| cover[i] * f64::from(shades[i][ch])).sum();
                let v = if alpha > 0.0 {
                    (colour + under * f64::from(b[ch])) / alpha
                } else {
                    0.0
                };
                out.push(v.round().clamp(0.0, 255.0) as u8);
            }
            out.push((alpha * 255.0).round() as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(accent: &str, custom: &str) -> Appearance {
        Appearance {
            accent: accent.into(),
            custom_accent: custom.into(),
            ..Default::default()
        }
    }

    #[test]
    fn default_and_unknown_accents_keep_the_logo() {
        assert_eq!(logo_base(&with("prism", "#ff0000")), None);
        assert_eq!(logo_base(&with("", "")), None);
        assert_eq!(logo_base(&with("custom", "red")), None);
        assert_eq!(logo_base(&with("cyan", "")), Some([0x16, 0xa9, 0xcc]));
    }

    /// The same colours as in app/src/lib/color.test.ts.
    #[test]
    fn picked_colours_stay_visible() {
        for (hex, base) in [
            ("#6461f2", [0x64, 0x61, 0xf2]),
            ("#ffffff", [0xb3, 0xb3, 0xb3]),
            ("#000000", [0x40, 0x40, 0x40]),
            ("#ffff00", [0xbf, 0xbf, 0x00]),
        ] {
            assert_eq!(logo_base(&with("custom", hex)), Some(base), "{hex}");
        }
    }

    #[test]
    fn recolours_the_facets_only() {
        let shades = [[10, 20, 30], [40, 50, 60], [70, 80, 90]];
        #[rustfmt::skip]
        let row = [
            // base: opaque white, clear, half black; mask: none, middle facet, none
            255, 255, 255, 255,  0, 0, 0, 0,    0, 0, 0, 128,
            0, 0, 0, 0,          0, 255, 0, 255, 0, 0, 0, 0,
        ];
        assert_eq!(
            recolour(&row, 6, shades),
            [255, 255, 255, 255, 40, 50, 60, 255, 0, 0, 0, 128]
        );
        // A pixel half covered by the first facet, over white.
        let edge = [255, 255, 255, 255, 255, 0, 0, 51];
        assert_eq!(recolour(&edge, 2, shades), [206, 208, 210, 255]);
    }
}

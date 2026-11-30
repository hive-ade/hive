//! WCAG 2.2 contrast (28.6), ported from `src/contrast.ts` so the theme file's checks (30.5b,
//! `docs/spike/themes.md` §5.3) run in the service: the ratio between two colours and whether
//! text in one colour on the other passes level AA. Both sides are tested on the same vectors
//! (`contrast_vectors.json`), so they give the same results.

/// An opaque sRGB colour, each channel 0 to 255.
pub type Rgb = [u8; 3];

/// AA's minimum for normal text (WCAG 1.4.3); large text and non-text marks need 3 (1.4.11).
pub const AA_TEXT: f64 = 4.5;
pub const AA_LARGE: f64 = 3.0;

/// `#rgb`, `#rrggbb` or `#rrggbbaa` (surrounding white space ignored) as its channels and alpha
/// (0 to 1); `None` for anything else.
pub fn parse_hex(hex: &str) -> Option<(Rgb, f64)> {
    let digits = hex
        .trim_matches(js_space)
        .strip_prefix('#')
        .filter(|d| matches!(d.len(), 3 | 6 | 8) && d.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let full: String = if digits.len() == 3 {
        digits.chars().flat_map(|d| [d, d]).collect()
    } else {
        digits.to_owned()
    };
    let byte = |i: usize| u8::from_str_radix(&full[i..i + 2], 16).unwrap_or_default();
    let alpha = if full.len() == 8 {
        f64::from(byte(6)) / 255.0
    } else {
        1.0
    };
    Some(([byte(0), byte(2), byte(4)], alpha))
}

/// What JavaScript's `String.prototype.trim` removes: Unicode's white space but U+0085, and the
/// byte order mark.
fn js_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

/// `top` at `alpha` over the opaque `bottom`, as the browser composites it.
pub fn over(top: Rgb, alpha: f64, bottom: Rgb) -> Rgb {
    let mix =
        |i: usize| (f64::from(top[i]) * alpha + f64::from(bottom[i]) * (1.0 - alpha)).round() as u8;
    [mix(0), mix(1), mix(2)]
}

/// `rgb` as `#rrggbb`.
pub fn to_hex(rgb: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

/// WCAG's relative luminance, 0 (black) to 1 (white).
pub fn luminance(rgb: Rgb) -> f64 {
    let linear = |channel: u8| {
        let c = f64::from(channel) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2])
}

/// The contrast ratio of two colours, 1 (the same) to 21 (black on white), either order.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    let (light, dark) = if a >= b { (a, b) } else { (b, a) };
    (light + 0.05) / (dark + 0.05)
}

/// The ratio of `text` (translucent: composited over `background` first) on the opaque
/// `background`; `None` when the background is translucent, which cannot be judged.
pub fn ratio(text: (Rgb, f64), background: (Rgb, f64)) -> Option<f64> {
    (background.1 == 1.0).then(|| contrast(over(text.0, text.1, background.0), background.0))
}

/// Whether `text` (a hex colour, translucent ones composited over `background`) on the opaque
/// `background` passes AA: 4.5, or 3 for `large` text and non-text marks. A colour that is not
/// hex never passes, so a typo in a theme is caught rather than waved through.
pub fn passes_aa(text: &str, background: &str, large: bool) -> bool {
    let (Some(fg), Some(bg)) = (parse_hex(text), parse_hex(background)) else {
        return false;
    };
    ratio(fg, bg).is_some_and(|r| r >= if large { AA_LARGE } else { AA_TEXT })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_colours_parse_in_their_three_forms_and_nothing_else() {
        assert_eq!(parse_hex("#fff"), Some(([255, 255, 255], 1.0)));
        assert_eq!(parse_hex(" #282C33 "), Some(([40, 44, 51], 1.0)));
        assert_eq!(parse_hex("\u{feff}#282c33\n"), Some(([40, 44, 51], 1.0)));
        assert_eq!(
            parse_hex("#85beff40"),
            Some(([133, 190, 255], 64.0 / 255.0))
        );
        for bad in [
            "",
            "#",
            "#ff",
            "#ffff",
            "#fffff",
            "#fffffff",
            "282c33",
            "#gggggg",
            "red",
            "#ff\u{85}",
            "\u{85}#fff",
            "#ｆｆｆ",
        ] {
            assert_eq!(parse_hex(bad), None, "{bad:?}");
        }
        assert_eq!(to_hex([40, 44, 51]), "#282c33");
        assert_eq!(to_hex([0, 10, 255]), "#000aff");
    }

    #[test]
    fn luminance_and_contrast_follow_wcag_2_2() {
        assert_eq!(luminance([0, 0, 0]), 0.0);
        assert_eq!(luminance([255, 255, 255]), 1.0);
        let close = |a: f64, b: f64| (a - b).abs() < 1e-4;
        assert!(close(luminance([255, 0, 0]), 0.2126));
        assert!(close(luminance([0, 255, 0]), 0.7152));
        assert!(close(luminance([0, 0, 255]), 0.0722));
        // The linear part ends at 0.04045 (10/255 is under it, 11/255 over).
        assert!((luminance([10, 10, 10]) - 10.0 / 255.0 / 12.92).abs() < 1e-12);
        let curve = ((11.0 / 255.0 + 0.055) / 1.055f64).powf(2.4);
        assert!((luminance([11, 11, 11]) - curve).abs() < 1e-12);
        assert_eq!(contrast([0, 0, 0], [255, 255, 255]), 21.0);
        assert_eq!(contrast([255, 255, 255], [0, 0, 0]), 21.0);
        assert_eq!(contrast([40, 44, 51], [40, 44, 51]), 1.0);
        assert!((contrast([118, 118, 118], [255, 255, 255]) - 4.54).abs() < 0.005);
    }

    #[test]
    fn a_translucent_colour_is_composited_over_what_is_under_it() {
        assert_eq!(over([255, 255, 255], 1.0, [0, 0, 0]), [255, 255, 255]);
        assert_eq!(over([255, 255, 255], 0.0, [0, 0, 0]), [0, 0, 0]);
        assert_eq!(over([255, 0, 100], 0.5, [0, 255, 0]), [128, 128, 50]);
        assert_eq!(ratio(([0, 0, 0], 1.0), ([255, 255, 255], 1.0)), Some(21.0));
        assert_eq!(ratio(([0, 0, 0], 1.0), ([255, 255, 255], 0.5)), None);
    }

    #[test]
    fn aa_is_4_5_for_text_and_3_for_large_text_and_marks_at_its_ends() {
        assert_eq!(AA_TEXT, 4.5);
        assert_eq!(AA_LARGE, 3.0);
        assert!(passes_aa("#767676", "#ffffff", false));
        assert!(!passes_aa("#777777", "#ffffff", false));
        assert!(passes_aa("#777777", "#ffffff", true));
        assert!(passes_aa("#949494", "#ffffff", true));
        assert!(!passes_aa("#959595", "#ffffff", true));
        // Exactly at the threshold passes: black on the darkest grey whose ratio reaches it.
        for need in [AA_TEXT, AA_LARGE] {
            let at = (0..=255u8)
                .find(|&c| contrast([c, c, c], [0, 0, 0]) >= need)
                .unwrap();
            let large = need == AA_LARGE;
            assert!(passes_aa("#000", &to_hex([at, at, at]), large));
            assert!(!passes_aa("#000", &to_hex([at - 1, at - 1, at - 1]), large));
        }
        assert!(!passes_aa("#00000080", "#ffffff", false));
        assert!(passes_aa("#000000ff", "#ffffff", false));
        assert!(!passes_aa("black", "#ffffff", false));
        assert!(!passes_aa("#000000", "white", false));
        assert!(!passes_aa("#000000", "#ffffff80", false));
    }

    /// The vectors `src/contrast.test.ts` checks the TypeScript function on: the same inputs give
    /// the same answers here.
    #[test]
    fn the_shared_vectors_give_the_typescript_results() {
        #[derive(serde::Deserialize)]
        struct Vector {
            text: String,
            background: String,
            large: bool,
            passes: bool,
            ratio: Option<f64>,
        }
        let vectors: Vec<Vector> =
            serde_json::from_str(include_str!("contrast_vectors.json")).unwrap();
        assert!(vectors.len() >= 20);
        for v in vectors {
            let label = format!("{} on {}", v.text, v.background);
            assert_eq!(
                passes_aa(&v.text, &v.background, v.large),
                v.passes,
                "{label}"
            );
            let got = parse_hex(&v.text)
                .zip(parse_hex(&v.background))
                .and_then(|(fg, bg)| ratio(fg, bg));
            match (got, v.ratio) {
                (Some(got), Some(want)) => assert!((got - want).abs() < 1e-9, "{label}"),
                (got, want) => assert_eq!(got, want, "{label}"),
            }
        }
    }
}

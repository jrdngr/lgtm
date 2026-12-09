//! The space colors: 16 hues, each at 5 shades. A space's color is one index: the hue, plus
//! `HUES` times the shade's place in `SHADES`, so the first 16 are the hues at their own shade.
//! Shades move lightness in OKLCH, so a step looks the same on every hue.

/// The hues, also the sidebar badges': the first row, then the second.
const HUES: [u32; 16] = [
    0x3f9e98, 0x5a9a52, 0xd27a45, 0x5b86e5, 0xa066d3, 0xc95a7a, 0xb59a3c, 0x4f9ac9, //
    0xc9574a, 0x8fa63a, 0x3fa57a, 0x7a72d9, 0xc05db8, 0xa97a52, 0x6f8aa6, 0x8c8c8c,
];

/// Colors in a row of the picker.
pub const ROW: usize = 8;

/// The shades, by their place in an index: the hue's own first, then darker to brighter.
const SHADES: [i8; 5] = [0, -2, -1, 1, 2];

/// The shades darkest first, as the slider shows them.
pub const STEPS: [i8; 5] = [-2, -1, 0, 1, 2];

/// How far a shade step moves OKLCH lightness.
const STEP: f32 = 0.065;

/// How many space colors there are, every hue at every shade.
pub const COUNT: usize = HUES.len() * SHADES.len();

/// How many hues there are.
pub const HUE_COUNT: usize = HUES.len();

/// The index of `hue` at `shade`.
pub fn index(hue: usize, shade: i8) -> usize {
    let place = SHADES.iter().position(|s| *s == shade).unwrap_or(0);
    hue % HUES.len() + place * HUES.len()
}

/// The hue and shade of color `index`.
pub fn parts(index: usize) -> (usize, i8) {
    let index = index % COUNT;
    (index % HUES.len(), SHADES[index / HUES.len()])
}

pub fn space_color(index: usize) -> u32 {
    let (hue, shade) = parts(index);
    shaded(HUES[hue], shade)
}

/// The least OKLCH lightness a space color has as text, so labels stay readable on the dark
/// ground.
const TEXT_LIGHTNESS: f32 = 0.66;

/// Color `index` for text: its own, raised to `TEXT_LIGHTNESS` when darker.
pub fn space_text(index: usize) -> u32 {
    let rgb = space_color(index);
    let (l, c, h) = to_oklch(rgb);
    if l >= TEXT_LIGHTNESS {
        return rgb;
    }
    in_gamut(TEXT_LIGHTNESS, c, h)
}

/// `rgb` with its lightness moved `shade` steps.
fn shaded(rgb: u32, shade: i8) -> u32 {
    if shade == 0 {
        return rgb;
    }
    let (l, c, h) = to_oklch(rgb);
    // Darker shades lose a little chroma so they don't read as more saturated.
    let c = c * (1. - 0.08 * (-shade).max(0) as f32);
    in_gamut(l + shade as f32 * STEP, c, h)
}

/// The OKLCH color, its chroma cut until it's in sRGB.
fn in_gamut(l: f32, mut c: f32, h: f32) -> u32 {
    loop {
        let rgb = from_oklch(l, c, h);
        if c <= 0. || rgb.iter().all(|v| (-1e-4..=1. + 1e-4).contains(v)) {
            return pack(rgb);
        }
        c -= 0.002;
    }
}

fn to_linear(c: u32) -> f32 {
    let c = c as f32 / 255.;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn to_srgb(c: f32) -> u32 {
    let c = c.clamp(0., 1.);
    let c = if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * c.powf(1. / 2.4) - 0.055
    };
    (c * 255.).round() as u32
}

fn pack([r, g, b]: [f32; 3]) -> u32 {
    (to_srgb(r) << 16) | (to_srgb(g) << 8) | to_srgb(b)
}

fn to_oklch(rgb: u32) -> (f32, f32, f32) {
    let (r, g, b) = (
        to_linear(rgb >> 16 & 0xff),
        to_linear(rgb >> 8 & 0xff),
        to_linear(rgb & 0xff),
    );
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    let ll = 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s;
    let a = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
    let bb = 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s;
    (ll, a.hypot(bb), bb.atan2(a))
}

fn from_oklch(l: f32, c: f32, h: f32) -> [f32; 3] {
    let (a, b) = (c * h.cos(), c * h.sin());
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_,
        -1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_38 * s_,
        -0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_hues_keep_their_index_and_color() {
        for (hue, &rgb) in HUES.iter().enumerate() {
            assert_eq!(index(hue, 0), hue);
            assert_eq!(space_color(hue), rgb);
        }
    }

    #[test]
    fn text_is_never_darker_than_the_floor_and_light_colors_keep_their_own() {
        for i in 0..COUNT {
            let l = to_oklch(space_text(i)).0;
            assert!(l >= TEXT_LIGHTNESS - 0.01, "{i}: {l}");
            if to_oklch(space_color(i)).0 >= TEXT_LIGHTNESS {
                assert_eq!(space_text(i), space_color(i));
            }
        }
    }

    #[test]
    fn an_index_holds_its_hue_and_shade() {
        for hue in 0..HUE_COUNT {
            for shade in STEPS {
                assert_eq!(parts(index(hue, shade)), (hue, shade));
            }
        }
    }

    #[test]
    fn each_step_brightens_every_hue_by_about_the_same_lightness() {
        for &rgb in &HUES {
            let ls: Vec<f32> = STEPS.iter().map(|&s| to_oklch(shaded(rgb, s)).0).collect();
            for pair in ls.windows(2) {
                assert!((pair[1] - pair[0] - STEP).abs() < 0.01, "{rgb:06x}: {ls:?}");
            }
        }
    }
}

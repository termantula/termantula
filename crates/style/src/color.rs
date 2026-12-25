//! Colour functions beyond `rgb()` and `hsl()`: `hwb()`, `lab()`, `lch()`,
//! `oklab()`, `oklch()`, `color()` and `color-mix()`. Each colour is
//! worked out as sRGB, which is what terminals show; one outside it has
//! each channel clipped to it.
//!
//! See <https://www.w3.org/TR/css-color-4/> and
//! <https://www.w3.org/TR/css-color-5/#color-mix>

use cssparser::{Parser, Token};

use crate::selector::Error;
use crate::values::{Color, Rgba, parse_alpha, parse_color, parse_hue};

/// Whether `name` is a colour function this module parses.
pub(crate) fn is_color_function(name: &str) -> bool {
    ["hwb", "lab", "lch", "oklab", "oklch", "color", "color-mix"]
        .iter()
        .any(|function| name.eq_ignore_ascii_case(function))
}

/// Parses the inside of the colour function `name`.
pub(crate) fn parse_color_function(name: &str, input: &mut Parser) -> Result<Color, Error> {
    let name = name.to_ascii_lowercase();
    let color = match name.as_str() {
        "color-mix" => return parse_color_mix(input),
        "color" => {
            let space = parse_space(input)?;
            if !space.is_rgb_or_xyz() {
                return Err(input.new_error_for_next_token());
            }
            let coordinates = [
                component(input, 1.0)?,
                component(input, 1.0)?,
                component(input, 1.0)?,
            ];
            from_space(space, coordinates)
        }
        "hwb" => {
            let hue = parse_hue(input)?;
            let coordinates = [hue, component(input, 100.0)?, component(input, 100.0)?];
            from_space(Space::Hwb, coordinates)
        }
        "lab" => {
            let lightness = component(input, 100.0)?.clamp(0.0, 100.0);
            let coordinates = [
                lightness,
                component(input, 125.0)?,
                component(input, 125.0)?,
            ];
            from_space(Space::Lab, coordinates)
        }
        "lch" => {
            let lightness = component(input, 100.0)?.clamp(0.0, 100.0);
            let chroma = component(input, 150.0)?.max(0.0);
            let coordinates = [lightness, chroma, parse_hue(input)?];
            from_space(Space::Lch, coordinates)
        }
        "oklab" => {
            let lightness = component(input, 1.0)?.clamp(0.0, 1.0);
            let coordinates = [lightness, component(input, 0.4)?, component(input, 0.4)?];
            from_space(Space::Oklab, coordinates)
        }
        "oklch" => {
            let lightness = component(input, 1.0)?.clamp(0.0, 1.0);
            let chroma = component(input, 0.4)?.max(0.0);
            let coordinates = [lightness, chroma, parse_hue(input)?];
            from_space(Space::Oklch, coordinates)
        }
        _ => return Err(input.new_error_for_next_token()),
    };
    let alpha = parse_alpha(input, false)?;
    input.expect_exhausted()?;
    Ok(Color::Rgba(to_rgba(color, alpha)))
}

/// Parses one of a colour's components: a number, a percentage of
/// `hundred_percent`, or `none` (0).
fn component(input: &mut Parser, hundred_percent: f32) -> Result<f32, Error> {
    match input.next()?.clone() {
        Token::Number { value, .. } => Ok(value),
        Token::Percentage { unit_value, .. } => Ok(unit_value * hundred_percent),
        Token::Ident(name) if name.eq_ignore_ascii_case("none") => Ok(0.0),
        _ => Err(input.new_error_for_next_token()),
    }
}

/// Parses the inside of `color-mix(in oklch, red 40%, blue)`: the two
/// colours are mixed in a colour space, as much of each as its percentage
/// says (half each without them). A colour that depends on the element,
/// such as `currentcolor`, can't be mixed here, so makes the value invalid.
fn parse_color_mix(input: &mut Parser) -> Result<Color, Error> {
    input.expect_ident_matching("in")?;
    let space = parse_space(input)?;
    let mut hue_method = HueMethod::Shorter;
    if space.hue_index().is_some()
        && let Ok(method) = input.try_parse(parse_hue_method)
    {
        hue_method = method;
    }
    input.expect_comma()?;
    let (first, first_percent) = parse_mix_color(input)?;
    input.expect_comma()?;
    let (second, second_percent) = parse_mix_color(input)?;
    input.expect_exhausted()?;

    // https://www.w3.org/TR/css-color-5/#color-mix-percent-norm
    let (first_percent, second_percent) = match (first_percent, second_percent) {
        (None, None) => (0.5, 0.5),
        (Some(first), None) => (first, 1.0 - first),
        (None, Some(second)) => (1.0 - second, second),
        (Some(first), Some(second)) => (first, second),
    };
    let total = first_percent + second_percent;
    if !(0.0..=1.0).contains(&first_percent)
        || !(0.0..=1.0).contains(&second_percent)
        || total <= 0.0
    {
        return Err(input.new_error_for_next_token());
    }
    let (first_part, second_part) = (first_percent / total, second_percent / total);

    let mut a = to_space(space, from_rgba(first));
    let mut b = to_space(space, from_rgba(second));
    let (alpha_a, alpha_b) = (
        f32::from(first.alpha) / 255.0,
        f32::from(second.alpha) / 255.0,
    );
    let hue = space.hue_index();
    if let Some(hue) = hue {
        // A grey has no hue: it takes the other colour's.
        match (space.is_grey(a), space.is_grey(b)) {
            (true, false) => a[hue] = b[hue],
            (false, true) => b[hue] = a[hue],
            _ => {}
        }
        (a[hue], b[hue]) = hue_method.fix(a[hue], b[hue]);
    }
    // Mix with each colour's channels multiplied by its alpha, so a clear
    // colour's channels count for less.
    let alpha = alpha_a * first_part + alpha_b * second_part;
    let mut mixed = [0.0; 3];
    for (index, channel) in mixed.iter_mut().enumerate() {
        *channel = if Some(index) == hue {
            a[index] * first_part + b[index] * second_part
        } else if alpha > 0.0 {
            (a[index] * alpha_a * first_part + b[index] * alpha_b * second_part) / alpha
        } else {
            a[index] * first_part + b[index] * second_part
        };
    }
    // Percentages that add up to less than 100% make the mix clearer.
    let alpha = alpha * total.min(1.0);
    Ok(Color::Rgba(to_rgba(from_space(space, mixed), alpha)))
}

/// Parses a colour in `color-mix()`, with its percentage (0 to 1) before or
/// after it, if it has one.
fn parse_mix_color(input: &mut Parser) -> Result<(Rgba, Option<f32>), Error> {
    let mut percent = input.try_parse(|input| input.expect_percentage()).ok();
    let color = match parse_color(input)? {
        Color::Rgba(color) => color,
        Color::CurrentColor => return Err(input.new_error_for_next_token()),
    };
    if percent.is_none() {
        percent = input.try_parse(|input| input.expect_percentage()).ok();
    }
    Ok((color, percent))
}

/// How hues are mixed: which way round the colour wheel.
/// See <https://www.w3.org/TR/css-color-4/#hue-interpolation>
#[derive(Debug, Clone, Copy)]
enum HueMethod {
    Shorter,
    Longer,
    Increasing,
    Decreasing,
}

/// Parses `shorter hue`, `longer hue`, `increasing hue` or `decreasing hue`.
fn parse_hue_method(input: &mut Parser) -> Result<HueMethod, Error> {
    let method = match input.expect_ident()?.to_ascii_lowercase().as_str() {
        "shorter" => HueMethod::Shorter,
        "longer" => HueMethod::Longer,
        "increasing" => HueMethod::Increasing,
        "decreasing" => HueMethod::Decreasing,
        _ => return Err(input.new_error_for_next_token()),
    };
    input.expect_ident_matching("hue")?;
    Ok(method)
}

impl HueMethod {
    /// The two hues, in degrees, with 360 added to one if need be, so that
    /// going from one to the other goes the right way round.
    fn fix(self, a: f32, b: f32) -> (f32, f32) {
        let (mut a, mut b) = (a.rem_euclid(360.0), b.rem_euclid(360.0));
        let difference = b - a;
        match self {
            HueMethod::Shorter if difference > 180.0 => a += 360.0,
            HueMethod::Shorter if difference < -180.0 => b += 360.0,
            HueMethod::Longer if 0.0 < difference && difference < 180.0 => a += 360.0,
            HueMethod::Longer if -180.0 < difference && difference <= 0.0 => b += 360.0,
            HueMethod::Increasing if b < a => b += 360.0,
            HueMethod::Decreasing if a < b => a += 360.0,
            _ => {}
        }
        (a, b)
    }
}

/// A colour space colours can be given in or mixed in.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Space {
    Srgb,
    SrgbLinear,
    DisplayP3,
    A98Rgb,
    ProphotoRgb,
    Rec2020,
    XyzD50,
    XyzD65,
    Hsl,
    Hwb,
    Lab,
    Lch,
    Oklab,
    Oklch,
}

/// Parses a colour space's name.
fn parse_space(input: &mut Parser) -> Result<Space, Error> {
    let space = match input.expect_ident()?.to_ascii_lowercase().as_str() {
        "srgb" => Space::Srgb,
        "srgb-linear" => Space::SrgbLinear,
        "display-p3" => Space::DisplayP3,
        "a98-rgb" => Space::A98Rgb,
        "prophoto-rgb" => Space::ProphotoRgb,
        "rec2020" => Space::Rec2020,
        "xyz-d50" => Space::XyzD50,
        "xyz" | "xyz-d65" => Space::XyzD65,
        "hsl" => Space::Hsl,
        "hwb" => Space::Hwb,
        "lab" => Space::Lab,
        "lch" => Space::Lch,
        "oklab" => Space::Oklab,
        "oklch" => Space::Oklch,
        _ => return Err(input.new_error_for_next_token()),
    };
    Ok(space)
}

impl Space {
    /// Whether `color()` takes it: an RGB or XYZ space.
    fn is_rgb_or_xyz(self) -> bool {
        !matches!(
            self,
            Space::Hsl | Space::Hwb | Space::Lab | Space::Lch | Space::Oklab | Space::Oklch
        )
    }

    /// Which of its coordinates is a hue, if one is.
    fn hue_index(self) -> Option<usize> {
        match self {
            Space::Hsl | Space::Hwb => Some(0),
            Space::Lch | Space::Oklch => Some(2),
            _ => None,
        }
    }

    /// Whether a colour with these coordinates is a grey, whose hue means
    /// nothing.
    fn is_grey(self, coordinates: [f32; 3]) -> bool {
        match self {
            Space::Hsl => coordinates[1].abs() < 1e-3,
            Space::Hwb => coordinates[1] + coordinates[2] >= 100.0 - 1e-3,
            Space::Lch => coordinates[1] < 1e-2,
            Space::Oklch => coordinates[1] < 1e-4,
            _ => false,
        }
    }
}

/// A colour as sRGB channels from 0 to 1, which may be beyond them for a
/// colour sRGB can't show.
type Srgb = [f32; 3];

/// A 3×3 matrix, row by row.
type Matrix = [[f32; 3]; 3];

fn multiply(matrix: &Matrix, vector: [f32; 3]) -> [f32; 3] {
    matrix.map(|row| row[0] * vector[0] + row[1] * vector[1] + row[2] * vector[2])
}

/// The inverse of `matrix`, which the colour spaces' matrices all have.
fn invert(m: &Matrix) -> Matrix {
    let cofactor = |row: usize, column: usize| {
        let (r1, r2) = ((row + 1) % 3, (row + 2) % 3);
        let (c1, c2) = ((column + 1) % 3, (column + 2) % 3);
        m[r1][c1] * m[r2][c2] - m[r1][c2] * m[r2][c1]
    };
    let determinant =
        m[0][0] * cofactor(0, 0) + m[0][1] * cofactor(0, 1) + m[0][2] * cofactor(0, 2);
    let mut inverse = [[0.0; 3]; 3];
    for (row, values) in inverse.iter_mut().enumerate() {
        for (column, value) in values.iter_mut().enumerate() {
            // The adjugate is the cofactors, transposed.
            *value = cofactor(column, row) / determinant;
        }
    }
    inverse
}

// The matrices from linear RGB to XYZ, from the specification's sample
// code. See https://www.w3.org/TR/css-color-4/#color-conversion-code

const SRGB_TO_XYZ: Matrix = [
    [0.412_390_8, 0.357_584_33, 0.180_480_8],
    [0.212_639, 0.715_168_7, 0.072_192_32],
    [0.019_330_82, 0.119_194_78, 0.950_532_15],
];
const DISPLAY_P3_TO_XYZ: Matrix = [
    [0.486_570_95, 0.265_667_7, 0.198_217_29],
    [0.228_974_56, 0.691_738_5, 0.079_286_91],
    [0.0, 0.045_113_38, 1.043_944_4],
];
const A98_TO_XYZ: Matrix = [
    [0.576_669_04, 0.185_558_24, 0.188_228_65],
    [0.297_344_98, 0.627_363_55, 0.075_291_46],
    [0.027_031_36, 0.070_688_85, 0.991_337_55],
];
/// To XYZ with a D50 white point.
const PROPHOTO_TO_XYZ_D50: Matrix = [
    [0.797_766_6, 0.135_181_3, 0.031_347_73],
    [0.288_074_83, 0.711_835_2, 0.000_089_936_94],
    [0.0, 0.0, 0.825_104_6],
];
const REC2020_TO_XYZ: Matrix = [
    [0.636_958, 0.144_616_9, 0.168_880_98],
    [0.262_700_2, 0.677_998_07, 0.059_301_72],
    [0.0, 0.028_072_69, 1.060_985_1],
];
/// From XYZ with a D50 white point to XYZ with a D65 one.
const D50_TO_D65: Matrix = [
    [0.955_473_4, -0.023_098_455, 0.063_259_244],
    [-0.028_369_71, 1.009_995_4, 0.021_041_442],
    [0.012_314_015, -0.020_507_65, 1.330_365_9],
];
/// The D50 white point, as XYZ.
const D50_WHITE: [f32; 3] = [0.3457 / 0.3585, 1.0, (1.0 - 0.3457 - 0.3585) / 0.3585];

/// sRGB's (and Display P3's) transfer function: from a channel as stored to
/// how much light it is.
fn srgb_to_linear(value: f32) -> f32 {
    let magnitude = value.abs();
    if magnitude <= 0.04045 {
        value / 12.92
    } else {
        value.signum() * ((magnitude + 0.055) / 1.055).powf(2.4)
    }
}

/// The inverse of [`srgb_to_linear`].
fn linear_to_srgb(value: f32) -> f32 {
    let magnitude = value.abs();
    if magnitude <= 0.003_130_8 {
        value * 12.92
    } else {
        value.signum() * (1.055 * magnitude.powf(1.0 / 2.4) - 0.055)
    }
}

const REC2020_ALPHA: f32 = 1.099_296_8;
const REC2020_BETA: f32 = 0.018_053_97;

/// Rec. 2020's transfer function.
fn rec2020_to_linear(value: f32) -> f32 {
    let magnitude = value.abs();
    if magnitude < REC2020_BETA * 4.5 {
        value / 4.5
    } else {
        value.signum() * ((magnitude + REC2020_ALPHA - 1.0) / REC2020_ALPHA).powf(1.0 / 0.45)
    }
}

fn linear_to_rec2020(value: f32) -> f32 {
    let magnitude = value.abs();
    if magnitude < REC2020_BETA {
        value * 4.5
    } else {
        value.signum() * (REC2020_ALPHA * magnitude.powf(0.45) - (REC2020_ALPHA - 1.0))
    }
}

/// ProPhoto RGB's transfer function.
fn prophoto_to_linear(value: f32) -> f32 {
    let magnitude = value.abs();
    if magnitude <= 16.0 / 512.0 {
        value / 16.0
    } else {
        value.signum() * magnitude.powf(1.8)
    }
}

fn linear_to_prophoto(value: f32) -> f32 {
    let magnitude = value.abs();
    if magnitude >= 1.0 / 512.0 {
        value.signum() * magnitude.powf(1.0 / 1.8)
    } else {
        value * 16.0
    }
}

/// The colour with `coordinates` in `space`, as sRGB.
fn from_space(space: Space, coordinates: [f32; 3]) -> Srgb {
    let linear =
        |to_xyz: &Matrix, transfer: fn(f32) -> f32| multiply(to_xyz, coordinates.map(transfer));
    let xyz_d65 = match space {
        Space::Srgb => return coordinates,
        Space::Hsl => return hsl_to_srgb(coordinates),
        Space::Hwb => return hwb_to_srgb(coordinates),
        Space::SrgbLinear => multiply(&SRGB_TO_XYZ, coordinates),
        Space::DisplayP3 => linear(&DISPLAY_P3_TO_XYZ, srgb_to_linear),
        Space::A98Rgb => linear(&A98_TO_XYZ, |value| {
            value.signum() * value.abs().powf(563.0 / 256.0)
        }),
        Space::ProphotoRgb => multiply(
            &D50_TO_D65,
            linear(&PROPHOTO_TO_XYZ_D50, prophoto_to_linear),
        ),
        Space::Rec2020 => linear(&REC2020_TO_XYZ, rec2020_to_linear),
        Space::XyzD65 => coordinates,
        Space::XyzD50 => multiply(&D50_TO_D65, coordinates),
        Space::Lab => multiply(&D50_TO_D65, lab_to_xyz_d50(coordinates)),
        Space::Lch => multiply(&D50_TO_D65, lab_to_xyz_d50(lch_to_lab(coordinates))),
        Space::Oklab => return oklab_to_srgb(coordinates),
        Space::Oklch => return oklab_to_srgb(lch_to_lab(coordinates)),
    };
    multiply(&invert(&SRGB_TO_XYZ), xyz_d65).map(linear_to_srgb)
}

/// An sRGB colour's coordinates in `space`.
fn to_space(space: Space, srgb: Srgb) -> [f32; 3] {
    let xyz_d65 = multiply(&SRGB_TO_XYZ, srgb.map(srgb_to_linear));
    let rgb = |to_xyz: &Matrix, transfer: fn(f32) -> f32| {
        multiply(&invert(to_xyz), xyz_d65).map(transfer)
    };
    let xyz_d50 = || multiply(&invert(&D50_TO_D65), xyz_d65);
    match space {
        Space::Srgb => srgb,
        Space::Hsl => srgb_to_hsl(srgb),
        Space::Hwb => srgb_to_hwb(srgb),
        Space::SrgbLinear => srgb.map(srgb_to_linear),
        Space::DisplayP3 => rgb(&DISPLAY_P3_TO_XYZ, linear_to_srgb),
        Space::A98Rgb => rgb(&A98_TO_XYZ, |value| {
            value.signum() * value.abs().powf(256.0 / 563.0)
        }),
        Space::ProphotoRgb => {
            multiply(&invert(&PROPHOTO_TO_XYZ_D50), xyz_d50()).map(linear_to_prophoto)
        }
        Space::Rec2020 => rgb(&REC2020_TO_XYZ, linear_to_rec2020),
        Space::XyzD65 => xyz_d65,
        Space::XyzD50 => xyz_d50(),
        Space::Lab => xyz_d50_to_lab(xyz_d50()),
        Space::Lch => lab_to_lch(xyz_d50_to_lab(xyz_d50())),
        Space::Oklab => srgb_to_oklab(srgb),
        Space::Oklch => lab_to_lch(srgb_to_oklab(srgb)),
    }
}

/// CIE Lab's constants: κ and ε.
const KAPPA: f32 = 24389.0 / 27.0;
const EPSILON: f32 = 216.0 / 24389.0;

fn lab_to_xyz_d50([lightness, a, b]: [f32; 3]) -> [f32; 3] {
    let f1 = (lightness + 16.0) / 116.0;
    let f0 = a / 500.0 + f1;
    let f2 = f1 - b / 200.0;
    let x = if f0.powi(3) > EPSILON {
        f0.powi(3)
    } else {
        (116.0 * f0 - 16.0) / KAPPA
    };
    let y = if lightness > KAPPA * EPSILON {
        f1.powi(3)
    } else {
        lightness / KAPPA
    };
    let z = if f2.powi(3) > EPSILON {
        f2.powi(3)
    } else {
        (116.0 * f2 - 16.0) / KAPPA
    };
    [x * D50_WHITE[0], y * D50_WHITE[1], z * D50_WHITE[2]]
}

fn xyz_d50_to_lab(xyz: [f32; 3]) -> [f32; 3] {
    let f = |index: usize| {
        let value = xyz[index] / D50_WHITE[index];
        if value > EPSILON {
            value.cbrt()
        } else {
            (KAPPA * value + 16.0) / 116.0
        }
    };
    let (f0, f1, f2) = (f(0), f(1), f(2));
    [116.0 * f1 - 16.0, 500.0 * (f0 - f1), 200.0 * (f1 - f2)]
}

/// From lightness, chroma and hue (in degrees) to lightness, a and b: for
/// both LCH and OkLCh.
fn lch_to_lab([lightness, chroma, hue]: [f32; 3]) -> [f32; 3] {
    let hue = hue.to_radians();
    [lightness, chroma * hue.cos(), chroma * hue.sin()]
}

fn lab_to_lch([lightness, a, b]: [f32; 3]) -> [f32; 3] {
    let hue = b.atan2(a).to_degrees().rem_euclid(360.0);
    [lightness, a.hypot(b), hue]
}

/// From Oklab to sRGB. See <https://bottosson.github.io/posts/oklab/>
fn oklab_to_srgb([lightness, a, b]: [f32; 3]) -> Srgb {
    let l = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
    .map(linear_to_srgb)
}

fn srgb_to_oklab(srgb: Srgb) -> [f32; 3] {
    let [r, g, b] = srgb.map(srgb_to_linear);
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// From hue (degrees), saturation and lightness (0 to 100) to sRGB.
/// See <https://www.w3.org/TR/css-color-4/#hsl-to-rgb>
fn hsl_to_srgb([hue, saturation, lightness]: [f32; 3]) -> Srgb {
    let hue = hue.rem_euclid(360.0);
    let (saturation, lightness) = (saturation / 100.0, lightness / 100.0);
    let channel = |n: f32| {
        let k = (n + hue / 30.0) % 12.0;
        let a = saturation * lightness.min(1.0 - lightness);
        lightness - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    };
    [channel(0.0), channel(8.0), channel(4.0)]
}

fn srgb_to_hsl([red, green, blue]: Srgb) -> [f32; 3] {
    let max = red.max(green).max(blue);
    let min = red.min(green).min(blue);
    let lightness = (max + min) / 2.0;
    let difference = max - min;
    if difference == 0.0 {
        return [0.0, 0.0, lightness * 100.0];
    }
    let saturation = if lightness == 0.0 || lightness == 1.0 {
        0.0
    } else {
        (max - lightness) / lightness.min(1.0 - lightness)
    };
    let hue = if max == red {
        (green - blue) / difference + if green < blue { 6.0 } else { 0.0 }
    } else if max == green {
        (blue - red) / difference + 2.0
    } else {
        (red - green) / difference + 4.0
    };
    [hue * 60.0, saturation * 100.0, lightness * 100.0]
}

/// From hue (degrees), whiteness and blackness (0 to 100) to sRGB.
/// See <https://www.w3.org/TR/css-color-4/#hwb-to-rgb>
fn hwb_to_srgb([hue, whiteness, blackness]: [f32; 3]) -> Srgb {
    let (whiteness, blackness) = (whiteness / 100.0, blackness / 100.0);
    if whiteness + blackness >= 1.0 {
        let grey = whiteness / (whiteness + blackness);
        return [grey; 3];
    }
    hsl_to_srgb([hue, 100.0, 50.0]).map(|value| value * (1.0 - whiteness - blackness) + whiteness)
}

fn srgb_to_hwb(srgb: Srgb) -> [f32; 3] {
    let [hue, _, _] = srgb_to_hsl(srgb);
    let [red, green, blue] = srgb;
    [
        hue,
        red.min(green).min(blue) * 100.0,
        (1.0 - red.max(green).max(blue)) * 100.0,
    ]
}

fn from_rgba(color: Rgba) -> Srgb {
    [color.red, color.green, color.blue].map(|channel| f32::from(channel) / 255.0)
}

/// An sRGB colour and an alpha from 0 to 1 as 8-bit channels, with each
/// channel clipped to what sRGB can show.
fn to_rgba(srgb: Srgb, alpha: f32) -> Rgba {
    let byte = |value: f32| {
        if value.is_nan() {
            0
        } else {
            (value.clamp(0.0, 1.0) * 255.0).round() as u8
        }
    };
    let [red, green, blue] = srgb.map(byte);
    Rgba {
        red,
        green,
        blue,
        alpha: byte(alpha),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The colour `css` comes to, as red, green, blue and alpha bytes.
    fn rgba(css: &str) -> Option<[u8; 4]> {
        let mut input = Parser::new(css);
        match input.parse_entirely(parse_color) {
            Ok(Color::Rgba(color)) => Some([color.red, color.green, color.blue, color.alpha]),
            _ => None,
        }
    }

    #[test]
    fn colours_come_to_what_chromium_draws() {
        // What Chromium draws each colour as, in an sRGB canvas.
        let expected = [
            ("hwb(120 20% 30%)", [51, 179, 51, 255]),
            ("hwb(0 60% 60%)", [128, 128, 128, 255]),
            ("hwb(200deg 10 40 / 50%)", [26, 112, 153, 128]),
            ("lab(50% 40 30)", [187, 88, 70, 255]),
            ("lab(80 -20 10)", [164, 209, 179, 255]),
            ("lab(29.2345% 39.3825 20.0664)", [125, 35, 41, 255]),
            ("lch(60% 40 200)", [0, 163, 167, 255]),
            ("lch(70 30 90deg)", [186, 170, 116, 255]),
            ("oklab(0.6 0.1 -0.05)", [168, 102, 156, 255]),
            ("oklab(70% -0.1 0.1)", [119, 178, 83, 255]),
            ("oklch(0.7 0.1 30)", [213, 134, 121, 255]),
            ("oklch(60% 0.12 250)", [66, 132, 197, 255]),
            ("oklch(0.5 none 0)", [99, 99, 99, 255]),
            // As Chromium draws it opaque: its canvas loses precision in a
            // colour this clear.
            ("oklch(0.8 0.05 140 / 0.25)", [173, 198, 168, 64]),
            ("color(srgb 0.2 0.4 0.6)", [51, 102, 153, 255]),
            ("color(srgb-linear 0.2 0.4 0.6)", [124, 170, 203, 255]),
            ("color(display-p3 0.3 0.5 0.4)", [57, 129, 100, 255]),
            ("color(rec2020 0.4 0.5 0.3)", [100, 142, 84, 255]),
            ("color(a98-rgb 0.4 0.5 0.3)", [89, 128, 72, 255]),
            ("color(prophoto-rgb 0.4 0.5 0.3)", [107, 151, 83, 255]),
            ("color(xyz 0.2 0.3 0.4)", [0, 167, 164, 255]),
            ("color(xyz-d50 0.2 0.3 0.4)", [0, 168, 189, 255]),
            ("color-mix(in srgb, red, blue)", [128, 0, 128, 255]),
            ("color-mix(in srgb, red 30%, blue)", [77, 0, 179, 255]),
            (
                "color-mix(in oklab, #336699, #ffcc00)",
                [153, 156, 124, 255],
            ),
            (
                "color-mix(in oklch, #336699 25%, #ffcc00)",
                [147, 201, 85, 255],
            ),
            ("color-mix(in hsl, red, lime)", [255, 255, 0, 255]),
            ("color-mix(in hsl longer hue, red, lime)", [0, 0, 255, 255]),
            ("color-mix(in lab, white, black)", [119, 119, 119, 255]),
            (
                "color-mix(in srgb-linear, white, black)",
                [188, 188, 188, 255],
            ),
            ("color-mix(in oklch, white, #336699)", [151, 177, 205, 255]),
            ("color-mix(in srgb, red 20%, blue 20%)", [128, 0, 128, 102]),
            ("color-mix(in srgb, transparent, blue)", [0, 0, 255, 128]),
            ("color-mix(in hwb, #808080, #00ff00)", [64, 192, 64, 255]),
            ("color-mix(in xyz, red, blue)", [188, 0, 188, 255]),
            ("color-mix(in lch, red, blue)", [245, 0, 134, 255]),
        ];
        for (css, expected) in expected {
            let actual = rgba(css).unwrap_or_else(|| panic!("{css} didn't parse"));
            let close = actual
                .iter()
                .zip(expected)
                .all(|(&actual, expected)| actual.abs_diff(expected) <= 1);
            assert!(close, "{css}: {actual:?}, not {expected:?}");
        }
    }

    #[test]
    fn what_isnt_a_colour_is_an_error() {
        for css in [
            "lab(50% 40)",
            "oklch(0.5 0.1 30 0.5)",
            "color(hsl 1 2 3)",
            "color(no-such-space 0 0 0)",
            "hwb(10, 20%, 30%)",
            "color-mix(srgb, red, blue)",
            "color-mix(in srgb, red, blue, lime)",
            "color-mix(in srgb, currentcolor, blue)",
            "color-mix(in srgb, red 0%, blue 0%)",
            "color-mix(in srgb, red 120%, blue)",
        ] {
            assert_eq!(rgba(css), None, "{css}");
        }
    }
}

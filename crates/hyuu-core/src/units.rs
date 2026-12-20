//! Height units. Heights are stored in centimetres; feet + inches is a display
//! and input choice only.

use serde::{Deserialize, Serialize};

pub const CM_PER_INCH: f64 = 2.54;
pub const INCHES_PER_FOOT: f64 = 12.0;

/// Smallest and largest height the program accepts, in cm (1 cm to 1 km).
/// Wide on purpose so fantasy races (tiny folk, giants) fit; the editor's
/// slider covers [`SLIDER_MIN_HEIGHT_CM`]..[`SLIDER_MAX_HEIGHT_CM`] and
/// anything else can be typed.
pub const MIN_HEIGHT_CM: f64 = 1.0;
pub const MAX_HEIGHT_CM: f64 = 100_000.0;
pub const SLIDER_MIN_HEIGHT_CM: f64 = 20.0;
pub const SLIDER_MAX_HEIGHT_CM: f64 = 400.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeightUnit {
    Cm,
    FtIn,
}

pub fn ft_in_to_cm(feet: f64, inches: f64) -> f64 {
    (feet * INCHES_PER_FOOT + inches) * CM_PER_INCH
}

/// Converts to whole feet plus inches rounded to 0.1 in (never shows 12.0 in).
pub fn cm_to_ft_in(cm: f64) -> (u32, f64) {
    let total_tenths = (cm / CM_PER_INCH * 10.0).round() as i64;
    let total_tenths = total_tenths.max(0) as u64;
    let feet = total_tenths / 120;
    let inches = (total_tenths % 120) as f64 / 10.0;
    (feet as u32, inches)
}

pub fn format_height(cm: f64, unit: HeightUnit) -> String {
    match unit {
        HeightUnit::Cm => format!("{:.1} cm", cm),
        HeightUnit::FtIn => {
            let (ft, inch) = cm_to_ft_in(cm);
            if inch.fract() == 0.0 {
                format!("{ft} ft {} in", inch as u32)
            } else {
                format!("{ft} ft {inch:.1} in")
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum HeightParseError {
    #[error("enter a height like \"175 cm\", \"175\", \"5 ft 9 in\" or 5'9\"")]
    Unreadable,
    #[error("height must be between {min} cm and {max} cm (got {got:.1} cm)")]
    OutOfRange { got: f64, min: f64, max: f64 },
}

/// Parses what someone types into the height field.
///
/// Accepted: `175`, `175.3`, `175 cm`, `1.75 m`, `5'9"`, `5' 9`, `5 ft 9 in`,
/// `5ft9`, `5 ft`, `69 in`, `69"`. A bare number is centimetres unless
/// `default_unit` is [`HeightUnit::FtIn`], in which case it is feet.
pub fn parse_height(input: &str, default_unit: HeightUnit) -> Result<f64, HeightParseError> {
    let s = input.trim().to_ascii_lowercase().replace(['\u{2019}', '\u{2032}'], "'").replace(['\u{201d}', '\u{2033}'], "\"");
    if s.is_empty() {
        return Err(HeightParseError::Unreadable);
    }
    let cm = parse_inner(&s, default_unit).ok_or(HeightParseError::Unreadable)?;
    if !cm.is_finite() || !(MIN_HEIGHT_CM..=MAX_HEIGHT_CM).contains(&cm) {
        return Err(HeightParseError::OutOfRange { got: cm, min: MIN_HEIGHT_CM, max: MAX_HEIGHT_CM });
    }
    Ok(cm)
}

fn parse_inner(s: &str, default_unit: HeightUnit) -> Option<f64> {
    // Split into (number, unit) tokens: "5 ft 9 in" -> [(5,"ft"), (9,"in")].
    let mut tokens: Vec<(f64, String)> = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let start = i;
        while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.' || chars[i] == ',') {
            i += 1;
        }
        if start == i {
            return None;
        }
        let num: f64 = chars[start..i].iter().collect::<String>().replace(',', ".").parse().ok()?;
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        let ustart = i;
        while i < chars.len() && !chars[i].is_ascii_digit() && !chars[i].is_whitespace() && chars[i] != '.' {
            i += 1;
        }
        let unit: String = chars[ustart..i].iter().collect();
        tokens.push((num, unit));
    }

    let unit_of = |u: &str| -> Option<&'static str> {
        match u {
            "" => Some(""),
            "cm" | "cms" | "centimeter" | "centimeters" | "centimetre" | "centimetres" => Some("cm"),
            "m" | "meter" | "meters" | "metre" | "metres" => Some("m"),
            "'" | "ft" | "feet" | "foot" => Some("ft"),
            "\"" | "''" | "in" | "inch" | "inches" => Some("in"),
            _ => None,
        }
    };

    match tokens.as_slice() {
        [(n, u)] => match unit_of(u)? {
            "cm" => Some(*n),
            "m" => Some(n * 100.0),
            "ft" => Some(ft_in_to_cm(*n, 0.0)),
            "in" => Some(n * CM_PER_INCH),
            "" => Some(match default_unit {
                HeightUnit::Cm => *n,
                HeightUnit::FtIn => ft_in_to_cm(*n, 0.0),
            }),
            _ => None,
        },
        [(f, fu), (inch, iu)] => {
            let fu = unit_of(fu)?;
            let iu = unit_of(iu)?;
            if fu == "ft" && (iu == "in" || iu.is_empty()) && *inch < INCHES_PER_FOOT {
                Some(ft_in_to_cm(*f, *inch))
            } else {
                None
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ft_in_round_trip_is_stable() {
        for tenths in 200..=4000 {
            let cm = tenths as f64 / 10.0;
            let (ft, inch) = cm_to_ft_in(cm);
            let back = ft_in_to_cm(ft as f64, inch);
            // Inches are shown to 0.1 in, so the round trip is within half of 0.254 cm.
            assert!((back - cm).abs() <= 0.127 + 1e-9, "{cm} -> {ft}'{inch} -> {back}");
            assert!(inch < 12.0);
        }
    }

    #[test]
    fn formats() {
        assert_eq!(format_height(175.26, HeightUnit::FtIn), "5 ft 9 in");
        assert_eq!(format_height(175.26, HeightUnit::Cm), "175.3 cm");
        assert_eq!(format_height(182.88, HeightUnit::FtIn), "6 ft 0 in");
    }

    #[test]
    fn parses_common_inputs() {
        let cm = HeightUnit::Cm;
        let close = |a: f64, b: f64| (a - b).abs() < 1e-6;
        assert!(close(parse_height("175", cm).unwrap(), 175.0));
        assert!(close(parse_height("175.3 cm", cm).unwrap(), 175.3));
        assert!(close(parse_height("1.75 m", cm).unwrap(), 175.0));
        assert!(close(parse_height("5'9\"", cm).unwrap(), 175.26));
        assert!(close(parse_height("5' 9", cm).unwrap(), 175.26));
        assert!(close(parse_height("5 ft 9 in", cm).unwrap(), 175.26));
        assert!(close(parse_height("5ft9", cm).unwrap(), 175.26));
        assert!(close(parse_height("6 ft", cm).unwrap(), 182.88));
        assert!(close(parse_height("69 in", cm).unwrap(), 175.26));
        assert!(close(parse_height("5’9”", cm).unwrap(), 175.26));
        assert!(close(parse_height("6", HeightUnit::FtIn).unwrap(), 182.88));
        assert!(close(parse_height("175,5", cm).unwrap(), 175.5));
    }

    #[test]
    fn rejects_bad_inputs() {
        assert_eq!(parse_height("", HeightUnit::Cm), Err(HeightParseError::Unreadable));
        assert_eq!(parse_height("tall", HeightUnit::Cm), Err(HeightParseError::Unreadable));
        assert_eq!(parse_height("5 ft 13 in", HeightUnit::Cm), Err(HeightParseError::Unreadable));
        assert!(matches!(parse_height("0.5", HeightUnit::Cm), Err(HeightParseError::OutOfRange { .. })));
        assert!(matches!(parse_height("200000 cm", HeightUnit::Cm), Err(HeightParseError::OutOfRange { .. })));
    }
}

fn exponential(v: f64) -> String {
    let text = format!("{v:e}");
    match text.split_once('e') {
        Some((mantissa, exp)) if !exp.starts_with('-') => format!("{mantissa}e+{exp}"),
        _ => text,
    }
}

pub(super) fn format_result(value: f64, digits: usize, integers: bool) -> String {
    if integers && value.abs() < super::INTEGER_LIMIT && value.fract() == 0.0 {
        return format_number(value, 16);
    }
    format_number(value, digits)
}

pub fn format_number(value: f64, digits: usize) -> String {
    if value == 0.0 {
        return "0".to_owned();
    }
    let rounded = if digits >= 17 {
        value
    } else {
        format!("{:.*e}", digits.saturating_sub(1), value)
            .parse()
            .unwrap_or(value)
    };
    let abs = rounded.abs();
    if abs >= 1e21 || abs < 1e-6 {
        exponential(rounded)
    } else {
        rounded.to_string()
    }
}

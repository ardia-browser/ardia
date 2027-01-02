use super::INTEGER_LIMIT;

pub(super) fn literal(text: &str) -> bool {
    let (mantissa, exponent) = text.split_once(['e', 'E']).unwrap_or((text, "0"));
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{whole}{fraction}");
    let significant = digits.trim_end_matches('0').trim_start_matches('0');
    if significant.is_empty() {
        return true;
    }
    let Ok(exponent) = exponent.parse::<i64>() else {
        return false;
    };
    let trailing_zeros = digits.len() - digits.trim_end_matches('0').len();
    let shift = exponent
        .checked_sub(fraction.len() as i64)
        .and_then(|shift| shift.checked_add(trailing_zeros as i64))
        .and_then(|shift| u32::try_from(shift).ok());
    let (Some(shift), Ok(significant)) = (shift, significant.parse::<u64>()) else {
        return false;
    };
    10u64
        .checked_pow(shift)
        .and_then(|scale| significant.checked_mul(scale))
        .is_some_and(|n| n <= INTEGER_LIMIT as u64)
}

pub(super) fn sum(a: f64, b: f64, total: f64) -> bool {
    let b_part = total - a;
    (a - (total - b_part)) + (b - b_part) == 0.0 && total.fract() == 0.0
}

pub(super) fn operation(op: char, a: f64, b: f64, result: f64) -> bool {
    let exact = match op {
        '/' => result.mul_add(b, -a) == 0.0,
        '%' => true,
        _ => a.mul_add(b, -result) == 0.0,
    };
    exact && result.is_finite() && result.fract() == 0.0
}

pub(super) fn power(base: f64, exponent: f64, result: f64) -> bool {
    if base.fract() != 0.0 || base.abs() > INTEGER_LIMIT || exponent.fract() != 0.0 {
        return false;
    }
    let Ok(exponent) = u32::try_from(exponent as i64) else {
        return false;
    };
    (base as i128)
        .checked_pow(exponent)
        .is_some_and(|n| n as f64 == result && result as i128 == n)
}

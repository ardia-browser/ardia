use serde_json::Value;

const EXACT_INTEGERS: f64 = 9_007_199_254_740_992.0;

pub fn number(n: f64) -> Value {
    if n.is_finite() && n.fract() == 0.0 && n.abs() < EXACT_INTEGERS {
        Value::from(n as i64)
    } else {
        serde_json::Number::from_f64(n).map_or(Value::Null, Value::Number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_numbers_print_without_a_fraction() {
        assert_eq!(number(210.0).to_string(), "210");
        assert_eq!(number(-0.0).to_string(), "0");
        assert_eq!(number(0.6).to_string(), "0.6");
        assert_eq!(number(f64::NAN), Value::Null);
    }
}

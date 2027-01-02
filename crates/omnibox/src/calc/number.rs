use std::cmp::Ordering;
use std::ops::{Add, Div, Mul, Neg, Rem, Sub};

use super::format_number;

const PLAIN_DIGITS: u32 = 21;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Ratio {
    num: i128,
    den: i128,
}

fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

impl Ratio {
    fn new(num: i128, den: i128) -> Option<Self> {
        if den == 0 {
            return None;
        }
        let shared = i128::try_from(gcd(num.unsigned_abs(), den.unsigned_abs())).ok()?;
        Some(Self {
            num: (num / shared).checked_mul(den.signum())?,
            den: (den / shared).checked_mul(den.signum())?,
        })
    }

    fn parse(text: &str) -> Option<Self> {
        let (mantissa, exponent) = text.split_once(['e', 'E']).unwrap_or((text, "0"));
        let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        if !fraction.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let digits: i128 = format!("{whole}{fraction}").parse().ok()?;
        let places = i32::try_from(fraction.len()).ok()?;
        let shift = exponent.parse::<i32>().ok()?.checked_sub(places)?;
        let scale = 10_i128.checked_pow(shift.unsigned_abs())?;
        if shift < 0 {
            Self::new(digits, scale)
        } else {
            Self::new(digits.checked_mul(scale)?, 1)
        }
    }

    fn neg(self) -> Option<Self> {
        Self::new(self.num.checked_neg()?, self.den)
    }

    fn add(self, rhs: Self) -> Option<Self> {
        let shared = i128::try_from(gcd(self.den.unsigned_abs(), rhs.den.unsigned_abs())).ok()?;
        let scale = rhs.den / shared;
        let left = self.num.checked_mul(scale)?;
        let right = rhs.num.checked_mul(self.den / shared)?;
        Self::new(left.checked_add(right)?, self.den.checked_mul(scale)?)
    }

    fn sub(self, rhs: Self) -> Option<Self> {
        self.add(rhs.neg()?)
    }

    fn mul(self, rhs: Self) -> Option<Self> {
        let left = Self::new(self.num, rhs.den)?;
        let right = Self::new(rhs.num, self.den)?;
        Self::new(
            left.num.checked_mul(right.num)?,
            left.den.checked_mul(right.den)?,
        )
    }

    fn div(self, rhs: Self) -> Option<Self> {
        self.mul(Self::new(rhs.den, rhs.num)?)
    }

    fn rem(self, rhs: Self) -> Option<Self> {
        let quotient = self.div(rhs)?;
        let whole = Self::new(quotient.num / quotient.den, 1)?;
        self.sub(rhs.mul(whole)?)
    }

    fn pow(self, exponent: Self) -> Option<Self> {
        if exponent.den != 1 {
            return None;
        }
        let base = if exponent.num < 0 {
            Self::new(self.den, self.num)?
        } else {
            self
        };
        let times = u32::try_from(exponent.num.unsigned_abs()).ok()?;
        Self::new(base.num.checked_pow(times)?, base.den.checked_pow(times)?)
    }

    fn order(self, rhs: Self) -> Ordering {
        let rest = self.num.rem_euclid(self.den);
        let rhs_rest = rhs.num.rem_euclid(rhs.den);
        let whole = self.num.div_euclid(self.den);
        whole.cmp(&rhs.num.div_euclid(rhs.den)).then_with(|| {
            if rest == 0 || rhs_rest == 0 {
                return rest.cmp(&rhs_rest);
            }
            let inverse = |num, den| Self { num, den };
            inverse(rhs.den, rhs_rest).order(inverse(self.den, rest))
        })
    }

    fn to_f64(self) -> f64 {
        let den = self.den.unsigned_abs();
        let mut quotient = self.num.unsigned_abs() / den;
        let mut rest = self.num.unsigned_abs() % den;
        let mut halvings = 0;
        while rest != 0 && quotient < 1 << 60 {
            rest *= 2;
            quotient = quotient * 2 + rest / den;
            rest %= den;
            halvings += 1;
        }
        let nearest = (quotient | u128::from(rest != 0)) as f64;
        nearest * 0.5_f64.powi(halvings) * self.num.signum() as f64
    }

    fn nearest_whole(self) -> i128 {
        let rest = (self.num % self.den).abs();
        let away = if rest >= self.den - rest {
            self.num.signum()
        } else {
            0
        };
        self.num / self.den + away
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Number {
    Exact(Ratio),
    Rounded(f64),
}

impl Number {
    pub(super) fn parse(text: &str) -> Option<Self> {
        Ratio::parse(text)
            .map(Self::Exact)
            .or_else(|| text.parse().ok().map(Self::Rounded))
    }

    pub(super) fn decimal(value: f64) -> Self {
        Self::parse(&value.to_string()).unwrap_or(Self::Rounded(value))
    }

    pub(super) fn to_f64(self) -> f64 {
        match self {
            Self::Exact(ratio) => ratio.to_f64(),
            Self::Rounded(value) => value,
        }
    }

    fn combine(
        self,
        rhs: Self,
        exact: fn(Ratio, Ratio) -> Option<Ratio>,
        rounded: fn(f64, f64) -> f64,
    ) -> Self {
        if let (Self::Exact(a), Self::Exact(b)) = (self, rhs)
            && let Some(ratio) = exact(a, b)
        {
            return Self::Exact(ratio);
        }
        Self::Rounded(rounded(self.to_f64(), rhs.to_f64()))
    }

    pub(super) fn pow(self, exponent: Self) -> Self {
        self.combine(exponent, Ratio::pow, f64::powf)
    }

    pub(super) fn floor(self) -> Self {
        match self {
            Self::Exact(Ratio { num, den }) => Self::Exact(Ratio {
                num: num.div_euclid(den),
                den: 1,
            }),
            Self::Rounded(value) => Self::Rounded(value.floor()),
        }
    }

    pub(super) fn factorial(self) -> Self {
        let n = self.to_f64();
        if self.floor() != self || !(0.0..=170.0).contains(&n) {
            return Self::Rounded(f64::NAN);
        }
        (2..=n as i32).fold(1.into(), |product, k| product * k.into())
    }

    pub(super) fn abs(self) -> Self {
        if self.to_f64() < 0.0 { -self } else { self }
    }

    fn comparable(self) -> Self {
        match self {
            Self::Rounded(value) if value.fract() == 0.0 && value.abs() < 1e38 => {
                Self::Exact(Ratio {
                    num: value as i128,
                    den: 1,
                })
            }
            Self::Rounded(value) => Self::decimal(value),
            Self::Exact(_) => self,
        }
    }

    fn at_most(self, rhs: Self) -> bool {
        match (self.comparable(), rhs.comparable()) {
            (Self::Exact(a), Self::Exact(b)) => a.order(b).is_le(),
            (a, b) => a.to_f64() <= b.to_f64(),
        }
    }

    pub(super) fn min(self, rhs: Self) -> Self {
        if self.at_most(rhs) || rhs.to_f64().is_nan() {
            self
        } else {
            rhs
        }
    }

    pub(super) fn max(self, rhs: Self) -> Self {
        if rhs.at_most(self) || rhs.to_f64().is_nan() {
            self
        } else {
            rhs
        }
    }

    pub(super) fn display(self, digits: u32) -> String {
        if let Self::Exact(ratio) = self {
            let whole = ratio.nearest_whole();
            let plain = 10_u128.pow(digits)..10_u128.pow(PLAIN_DIGITS);
            if plain.contains(&whole.unsigned_abs()) {
                return whole.to_string();
            }
        }
        format_number(self.to_f64(), digits as usize)
    }
}

impl From<i32> for Number {
    fn from(value: i32) -> Self {
        Self::Exact(Ratio {
            num: value.into(),
            den: 1,
        })
    }
}

impl Neg for Number {
    type Output = Self;

    fn neg(self) -> Self {
        match self {
            Self::Exact(ratio) => ratio
                .neg()
                .map_or_else(|| Self::Rounded(-self.to_f64()), Self::Exact),
            Self::Rounded(value) => Self::Rounded(-value),
        }
    }
}

macro_rules! operators {
    ($($operator:ident::$method:ident)+) => {
        $(impl $operator for Number {
            type Output = Self;

            fn $method(self, rhs: Self) -> Self {
                self.combine(rhs, Ratio::$method, $operator::$method)
            }
        })+
    };
}

operators!(Add::add Sub::sub Mul::mul Div::div Rem::rem);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratio_parse_rejects_non_digit_fractional_parts() {
        assert_eq!(Ratio::parse(".-2"), None);
        assert_eq!(Ratio::parse(".+5"), None);
        assert_eq!(Ratio::parse("1.-2"), None);
        assert_eq!(Ratio::parse("1.+2"), None);
        assert_eq!(Ratio::parse(".25"), Ratio::new(1, 4));
        assert_eq!(Ratio::parse("-0.25"), Ratio::new(-1, 4));
    }
}

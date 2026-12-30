use std::cmp::Ordering;
use std::fmt;
use std::ops::{Add, Div, Mul, Neg, Sub};

/// Exact reduced rational number (num / den, with den > 0) for Axiom 1 discrete time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rational {
    num: i64,
    den: i64,
}

impl Rational {
    pub const ZERO: Self = Self { num: 0, den: 1 };
    pub const ONE: Self = Self { num: 1, den: 1 };

    pub fn new(num: i64, den: i64) -> Result<Self, &'static str> {
        if den == 0 {
            return Err("denominator cannot be zero");
        }
        Self::from_i128(i128::from(num), i128::from(den))
    }

    pub fn from_i128(mut num: i128, mut den: i128) -> Result<Self, &'static str> {
        if den == 0 {
            return Err("denominator cannot be zero");
        }
        if den < 0 {
            num = -num;
            den = -den;
        }
        if num == 0 {
            return Ok(Self::ZERO);
        }
        let g = gcd_u128(num.unsigned_abs(), den.unsigned_abs()) as i128;
        let rn = num / g;
        let rd = den / g;
        let rn64 = i64::try_from(rn).map_err(|_| "rational numerator overflow")?;
        let rd64 = i64::try_from(rd).map_err(|_| "rational denominator overflow")?;
        Ok(Self {
            num: rn64,
            den: rd64,
        })
    }

    pub const fn from_int(n: i64) -> Self {
        Self { num: n, den: 1 }
    }

    /// Parse exact rational from fraction ("3/8"), decimal ("0.25"), or integer ("2").
    pub fn parse_str(s: &str) -> Result<Self, &'static str> {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return Err("empty rational string");
        }
        if let Some((a, b)) = trimmed.split_once('/') {
            let num: i64 = a.trim().parse().map_err(|_| "invalid rational numerator")?;
            let den: i64 = b.trim().parse().map_err(|_| "invalid rational denominator")?;
            return Self::new(num, den);
        }
        if let Some((int_s, frac_s)) = trimmed.split_once('.') {
            let neg = int_s.starts_with('-');
            let int_clean = int_s.trim_start_matches(['-', '+']);
            let int_val: i128 = if int_clean.is_empty() {
                0
            } else {
                int_clean.parse().map_err(|_| "invalid decimal integer part")?
            };
            if frac_s.is_empty() || !frac_s.bytes().all(|b| b.is_ascii_digit()) {
                return Err("invalid decimal fractional part");
            }
            let frac_len = u32::try_from(frac_s.len()).map_err(|_| "decimal too long")?;
            let den = 10_i128.checked_pow(frac_len).ok_or("decimal denominator overflow")?;
            let frac_val: i128 = frac_s.parse().map_err(|_| "invalid decimal fraction")?;
            let mag = int_val
                .checked_mul(den)
                .and_then(|v| v.checked_add(frac_val))
                .ok_or("decimal numerator overflow")?;
            let signed = if neg { -mag } else { mag };
            return Self::from_i128(signed, den);
        }
        let int_val: i64 = trimmed.parse().map_err(|_| "invalid integer rational")?;
        Ok(Self::from_int(int_val))
    }

    pub const fn num(self) -> i64 {
        self.num
    }

    pub const fn den(self) -> i64 {
        self.den
    }

    pub const fn is_zero(self) -> bool {
        self.num == 0
    }

    pub const fn is_positive(self) -> bool {
        self.num > 0
    }

    pub const fn is_non_negative(self) -> bool {
        self.num >= 0
    }

    pub fn abs(self) -> Self {
        Self {
            num: self.num.abs(),
            den: self.den,
        }
    }

    pub fn to_f64(self) -> f64 {
        (self.num as f64) / (self.den as f64)
    }

    /// Exact Rational GCD via common denominator scaling (Chapter 1, Remark 1).
    pub fn gcd_slice(values: &[Self]) -> Option<Self> {
        let mut iter = values.iter().copied().filter(|r| !r.is_zero());
        let first = iter.next()?;
        let mut num_gcd = first.num.unsigned_abs() as u128;
        let mut den_lcm = first.den as u128;

        for r in iter {
            num_gcd = gcd_u128(num_gcd, r.num.unsigned_abs() as u128);
            den_lcm = lcm_u128(den_lcm, r.den as u128)?;
        }

        Self::from_i128(num_gcd as i128, den_lcm as i128).ok()
    }
}

pub fn gcd_u128(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

pub fn lcm_u128(a: u128, b: u128) -> Option<u128> {
    if a == 0 || b == 0 {
        return Some(0);
    }
    let g = gcd_u128(a, b);
    (a / g).checked_mul(b)
}

impl Ord for Rational {
    fn cmp(&self, other: &Self) -> Ordering {
        let lhs = i128::from(self.num) * i128::from(other.den);
        let rhs = i128::from(other.num) * i128::from(self.den);
        lhs.cmp(&rhs)
    }
}

impl PartialOrd for Rational {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Add for Rational {
    type Output = Self;
    fn add(self, rhs: Self) -> Self::Output {
        let num = i128::from(self.num) * i128::from(rhs.den)
            + i128::from(rhs.num) * i128::from(self.den);
        let den = i128::from(self.den) * i128::from(rhs.den);
        Self::from_i128(num, den).expect("rational addition overflow")
    }
}

impl Sub for Rational {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self::Output {
        let num = i128::from(self.num) * i128::from(rhs.den)
            - i128::from(rhs.num) * i128::from(self.den);
        let den = i128::from(self.den) * i128::from(rhs.den);
        Self::from_i128(num, den).expect("rational subtraction overflow")
    }
}

impl Mul for Rational {
    type Output = Self;
    fn mul(self, rhs: Self) -> Self::Output {
        let num = i128::from(self.num) * i128::from(rhs.num);
        let den = i128::from(self.den) * i128::from(rhs.den);
        Self::from_i128(num, den).expect("rational multiplication overflow")
    }
}

impl Div for Rational {
    type Output = Self;
    fn div(self, rhs: Self) -> Self::Output {
        assert!(!rhs.is_zero(), "division by zero rational");
        let num = i128::from(self.num) * i128::from(rhs.den);
        let den = i128::from(self.den) * i128::from(rhs.num);
        Self::from_i128(num, den).expect("rational division overflow")
    }
}

impl Neg for Rational {
    type Output = Self;
    fn neg(self) -> Self::Output {
        Self {
            num: -self.num,
            den: self.den,
        }
    }
}

impl fmt::Display for Rational {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.den == 1 {
            write!(f, "{}", self.num)
        } else {
            write!(f, "{}/{}", self.num, self.den)
        }
    }
}

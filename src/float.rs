use crate::mem::Word72;
use std::{
    fmt,
    ops::{Neg, Range},
    str::FromStr,
};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) enum SpeedCoFloatError {
    ExponentOverflow(i32),
    InvalidDecimalFraction(u64),
    InvalidDecimalExponent(i16),
    InvalidDecimalFormat,
    DivisionByZero,
}

/// Floating point representation as described on page 8, modeled as closely as possible.
/// Uses Word72 as underlying storage and is limited to it's capacity.
/// See IntermediateFloat for a larger representation that can accommodate arithmetic results.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) struct SpeedCoFloat(Word72);

impl From<Word72> for SpeedCoFloat {
    fn from(word: Word72) -> Self {
        Self(word)
    }
}

impl From<SpeedCoFloat> for Word72 {
    fn from(float: SpeedCoFloat) -> Self {
        float.0
    }
}

impl SpeedCoFloat {
    const FRACTION_SIGN: u32 = 71;
    const FRACTION: Range<u32> = 36..71;
    const EXPONENT_SIGN: u32 = 35;
    const EXPONENT: Range<u32> = 18..35;
    const FRACTION_BITS: u32 = 35;
    // The denominator scale for the fraction part
    const FRACTION_SCALE: u128 = 1 << Self::FRACTION_BITS;

    fn fraction_sign(&self) -> bool {
        self.0
            .get_bit(Self::FRACTION_SIGN)
            .expect("Fraction sign bit out of bounds")
    }

    fn fraction_magnitude(&self) -> u128 {
        self.0
            .get_bits(Self::FRACTION)
            .expect("Fraction bits out of bounds")
    }

    fn fraction(&self) -> i64 {
        let magnitude = self.fraction_magnitude() as i64;
        if self.fraction_sign() {
            -magnitude
        } else {
            magnitude
        }
    }

    fn exponent_sign(&self) -> bool {
        self.0
            .get_bit(Self::EXPONENT_SIGN)
            .expect("Exponent sign bit out of bounds")
    }

    fn exponent_magnitude(&self) -> u128 {
        self.0
            .get_bits(Self::EXPONENT)
            .expect("Exponent bits out of bounds")
    }

    fn exponent(&self) -> i32 {
        let magnitude = self.exponent_magnitude() as i32;
        if self.exponent_sign() {
            -magnitude
        } else {
            magnitude
        }
    }

    fn is_zero(&self) -> bool {
        self.fraction_magnitude() == 0
    }

    /// A normalized float requires 0.5 <= |F| < 1.0 OR F == 0
    /// In other words, the most significant bit of the fraction must be set
    /// or the fraction must be zero.
    /// See manual page 8
    fn is_normalized(&self) -> bool {
        self.is_zero() || self.fraction_magnitude() & (1 << 34) != 0
    }

    #[must_use]
    fn abs(mut self) -> Self {
        self.0
            .clear_bit(Self::FRACTION_SIGN)
            .expect("Fraction sign bit out of bounds");
        self
    }

    /// Constructs an IntermediateFloat, normalizes it and returns it.
    fn normalized_parts(self) -> IntermediateFloat {
        let mut value = IntermediateFloat::from(self);
        value.normalize();
        value
    }

    /// Multiplication as described on page 10 of the manual.
    pub(crate) fn checked_mul(self, rhs: Self) -> Result<Self, SpeedCoFloatError> {
        let a = self.normalized_parts();
        let b = rhs.normalized_parts();

        // "Two computations are performed:
        // In one, the frac tional part at A is multiplied by the fractional
        // part at B"
        let product = a.magnitude * b.magnitude;

        // In the other, the exponent at A is added to the exponent at B.
        let exponent_sum = a.exponent + b.exponent;

        // The result of multiplying the fractional parts is widened, we use the
        // simulated AC and MQ registers, which is 70 bits wide.
        let product_scale = Self::FRACTION_SCALE * Self::FRACTION_SCALE;

        // The absolute value of the product of the fractional parts is then
        // checked.
        let (fraction, exponent) = if product >= product_scale / 2 {
            // If this absolute value is equal to or greater than
            // one-half, the product of the fractional parts is then the
            // fractional part of the product, and the sum of the exponents is
            // the exponent of the product.
            (product, exponent_sum)
        } else {
            // If, on the other hand, the
            // absolute value of the product of the fractional parts is less
            // than one-half, the fractional part of the product is obtained by
            // doubling the product of the fractional parts, and the exponent of
            // the product is formed by reducing the sum of the exponents by one
            (product * 2, exponent_sum - 1)
        };

        Self::try_from(IntermediateFloat {
            sign: a.sign ^ b.sign,
            magnitude: fraction >> Self::FRACTION_BITS, // Undo the widening from multiplication, retaining AC
            exponent,
        })
    }

    /// Addition as described on page 9 of the manual
    pub(crate) fn checked_add(self, rhs: Self) -> Result<Self, SpeedCoFloatError> {
        let mut a = self.normalized_parts();
        let mut b = rhs.normalized_parts();

        // In the case where the two operands are exactly equal and of opposite
        // sign, plus zero is stored as the fractional part of the result, and
        // the decimal equivalent of the stored exponent of the result becomes
        // minus 235.
        // This is to avoid precision loss when using 0 in arithematic operations.
        if a.magnitude == b.magnitude && a.exponent == b.exponent && a.sign != b.sign {
            return Self::try_from(IntermediateFloat {
                sign: false,
                magnitude: 0,
                exponent: -235,
            });
        }

        // The exponent at A is compared with the exponent at B. If these
        // exponents are not equal, the fractional part associated with the
        // smaller exponent is shifted to the right as many binary places as are
        // necessary to make the two exponents equal.
        while a.exponent != b.exponent {
            if a.exponent < b.exponent {
                a.magnitude >>= 1;
                a.exponent += 1;
            } else {
                b.magnitude >>= 1;
                b.exponent += 1;
            }
        }

        // The fractional parts are then added algebraically.
        let frac_sum = a.fraction() + b.fraction();

        Self::try_from(IntermediateFloat {
            sign: frac_sum.is_negative(),
            magnitude: frac_sum.unsigned_abs(),
            exponent: a.exponent,
        })
    }

    /// Subtraction as described on page 10 of the manual.
    pub(crate) fn checked_sub(self, rhs: Self) -> Result<Self, SpeedCoFloatError> {
        // The manual states that negation is implemented exactly the same as
        // addition, so we just use addition
        self.checked_add(-rhs)
    }

    /// Division as described on page 10 of the manual
    pub(crate) fn checked_div(self, rhs: Self) -> Result<Self, SpeedCoFloatError> {
        if rhs.is_zero() {
            return Err(SpeedCoFloatError::DivisionByZero);
        }

        let a = self.normalized_parts();
        let b = rhs.normalized_parts();

        // Manual: "...one-half of the fractional part at A is divided by the
        // fractional part at B to obtain a 35-bit rounded quotient"
        // rounded quotient -> div_round
        let dividend = (a.magnitude << Self::FRACTION_BITS) / 2;
        let quotient = div_round(dividend, b.magnitude);

        // manual: "...In the other, the exponent at B is subtracted
        // from the exponent at A"
        let exponent_diff = a.exponent - b.exponent;

        // manual: "...The absolute value of the quotient of the fractional
        // parts is then checked.
        let (quotient, exponent) = if quotient < Self::FRACTION_SCALE / 2 {
            // If this absolute value is less than one-half,
            // the fractional part of the quotient is taken as twice the quotient of
            // the fractional parts, and the difference of the exponents is the
            // exponent of the quotient."
            (quotient * 2, exponent_diff)
        } else {
            // If, on the other hand, the
            // absolute value of the quotient of the fractional parts is greater
            // than or equal to one-half, the fractional part of the quotient is
            // taken as the quotient of the fractional parts, and the exponent
            // of the quotient is formed by increasing the difference of
            // the exponents by one.
            (quotient, exponent_diff + 1)
        };

        Self::try_from(IntermediateFloat {
            sign: a.sign ^ b.sign,
            magnitude: quotient,
            exponent,
        })
    }

    /// A potential decimal to float conversion routine. This would have been
    /// part of the original SpeedCo source, but we don't have access to it.
    /// What we do have is the 701 manual, which gives details about the
    /// arithmetic hardware available. Importantly, we have the AC and MQ
    /// registers which are documented as accommodating overflow during
    /// multiplication and division. This is the simplest algorithm for
    /// converting decimal fractions to binary floats I could come up with It
    /// does appear that the 701 would have been capable of performing this
    /// operation, with the possible exception of the while loops, which may
    /// have utilized a lookup table or at least a partial one in the original
    /// implementation.
    pub(crate) fn from_decimal(
        sign: bool,
        mut digits: u64,
        mut exponent: i16,
    ) -> Result<Self, SpeedCoFloatError> {
        const SCALE: u64 = 10_000_000_000;

        if digits >= SCALE {
            return Err(SpeedCoFloatError::InvalidDecimalFraction(digits));
        }

        // Manual: "In this connection the programmer should not attempt to
        // print any quantity whose decimal exponent is larger, in absolute
        // value, than 236"
        if exponent.unsigned_abs() > 236 {
            return Err(SpeedCoFloatError::InvalidDecimalExponent(exponent));
        }

        // Manual page 10: hints that 0 may have been stored with an exponent of
        // -235. This avoids magnitude loss during exponent alignment when
        // adding 0 to small values. Without this, "0.0" + 0.01" would lose
        // value, ending up with a decimal representation roughly equal to 0.
        // This is called "exact cancellation"
        if digits == 0 {
            return Self::try_from(IntermediateFloat {
                sign,
                magnitude: 0,
                exponent: -235,
            });
        }

        while digits < SCALE / 10 {
            digits *= 10;
            exponent -= 1;
        }

        let ac = u128::from(digits); // Accumulator (AC) register
        let divisor = u128::from(SCALE);
        let mq = divisor / 2; // Multiplicand quotient (MQ) register
        let dividend = (ac << Self::FRACTION_BITS) | mq; // Combined AC and MQ registers available to long shift

        let mut value = Self::try_from(IntermediateFloat {
            sign,
            magnitude: dividend / divisor,
            exponent: 0,
        })?;

        // Use exact binary ten
        let ten = Self::try_from(IntermediateFloat {
            sign: false,
            magnitude: 10 * Self::FRACTION_SCALE,
            exponent: 0,
        })?;

        // These while loops may exceed the computation budget of the 701. It's
        // possible, maybe even likely, that the original SpeedCo implementation
        // used a lookup table for powers of 10 here. However, every power of 10
        // up to 236 would have used up a substantial amount of memory, so it's
        // possible there was some kind of trickery, maybe using a partial
        // lookup table followed by a smaller amount of computation.

        while exponent > 0 {
            value = value.checked_mul(ten)?;
            exponent -= 1;
        }

        while exponent < 0 {
            value = value.checked_div(ten)?;
            exponent += 1;
        }

        Ok(value)
    }

    pub(crate) fn to_decimal(self) -> Result<(bool, u64, i16), SpeedCoFloatError> {
        const SCALE: u128 = 10_000_000_000;
        if self.is_zero() {
            return Ok((self.fraction_sign(), 0, 0));
        }

        let ten = Self::try_from(IntermediateFloat {
            sign: false,
            magnitude: 10 * Self::FRACTION_SCALE,
            exponent: 0,
        })?;
        let mut value = self.abs();
        let mut exponent = 0;

        while value.exponent() > 0 {
            value = value.checked_div(ten)?;
            exponent += 1;
            if exponent > 236 {
                return Err(SpeedCoFloatError::ExponentOverflow(exponent));
            }
        }

        let mut denominator = Self::FRACTION_SCALE << -value.exponent();

        while value.fraction_magnitude() * 10 < denominator {
            value = value.checked_mul(ten)?;
            exponent -= 1;
            denominator = Self::FRACTION_SCALE << -value.exponent();

            if exponent < -237 {
                return Err(SpeedCoFloatError::ExponentOverflow(exponent));
            }
        }

        let mut digits = div_round(value.fraction_magnitude() * SCALE, denominator);
        if digits == SCALE {
            digits /= 10;
            exponent += 1;
        }

        if exponent.abs() > 236 {
            return Err(SpeedCoFloatError::ExponentOverflow(exponent));
        }

        Ok((self.fraction_sign(), digits as u64, exponent as i16))
    }
}

impl fmt::Display for SpeedCoFloat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Ok((sign, mut digits, exponent)) = self.to_decimal() else {
            return write!(f, "<unrepresentable float>");
        };
        let sign = if sign { "-" } else { "" };
        const PRECISION: i16 = 10;
        if digits == 0 || exponent <= -PRECISION {
            return write!(f, "{sign}0.0");
        }
        if exponent >= PRECISION {
            let zeros = (exponent - PRECISION) as usize;
            return write!(f, "{sign}{digits}{:0<zeros$}.0", "");
        }

        if exponent < 0 {
            digits /= 10u64.pow((-exponent) as u32);
        }
        let mut width = (PRECISION - exponent.max(0)) as usize;
        while width > 1 && digits % 10 == 0 {
            digits /= 10;
            width -= 1;
        }
        let divisor = 10u64.pow(width as u32);
        let integer = digits / divisor;
        let fraction = digits % divisor;
        write!(f, "{sign}{integer}.{fraction:0width$}")
    }
}

impl Neg for SpeedCoFloat {
    type Output = Self;

    fn neg(mut self) -> Self {
        self.0
            .toggle_bit(Self::FRACTION_SIGN)
            .expect("Fraction sign bit out of bounds");
        self
    }
}

// Implementation for "packing" out intermediate representation into a `SpeedCoFloat`
impl TryFrom<IntermediateFloat> for SpeedCoFloat {
    type Error = SpeedCoFloatError;

    fn try_from(mut value: IntermediateFloat) -> Result<Self, Self::Error> {
        value.normalize();
        let exponent_magnitude = u128::from(value.exponent.unsigned_abs());
        if exponent_magnitude >= 1 << 17 {
            return Err(SpeedCoFloatError::ExponentOverflow(value.exponent));
        }
        let mut w = Word72::default();
        if value.sign {
            w.set_bit(Self::FRACTION_SIGN)
                .expect("Fraction sign bit out of bounds");
        }
        w.set_bits(Self::FRACTION, value.magnitude)
            .expect("Fraction bits out of bounds");
        if value.exponent.is_negative() {
            w.set_bit(Self::EXPONENT_SIGN)
                .expect("Exponent sign bit out of bounds");
        }
        w.set_bits(Self::EXPONENT, exponent_magnitude)
            .expect("Exponent bits out of bounds");
        Ok(Self::from(w))
    }
}

impl FromStr for SpeedCoFloat {
    type Err = SpeedCoFloatError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let sign = s.starts_with('-');
        let unsigned = s.strip_prefix(['+', '-']).unwrap_or(s);
        let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
        let whole = whole.trim_start_matches('0');
        let digits = format!("{whole}{fraction}");
        assert!(digits.len() <= 10);
        let padded = format!("{digits:0<10}")
            .parse()
            .map_err(|_| SpeedCoFloatError::InvalidDecimalFormat)?;
        SpeedCoFloat::from_decimal(sign, padded, whole.len() as i16)
    }
}

/// An intermediate struct to accommodate artithmetic operations on SpeedCoFloat whose
/// results would exceed the capacity of at Word72.
///
/// The 701 supported this using the Accumulator and Multiplier Quoutient registers
/// (AC and MQ). Here, we attempt to simulate that behavior in arithmetic using
/// Rust's native integer types.
///
/// Note that the magnitude has an implied binary point 35 bits from the right.
#[derive(Debug, Clone, PartialEq)]
pub struct IntermediateFloat {
    sign: bool,
    magnitude: u128,
    exponent: i32,
}

impl From<SpeedCoFloat> for IntermediateFloat {
    fn from(value: SpeedCoFloat) -> Self {
        Self {
            sign: value.fraction_sign(),
            magnitude: value.fraction_magnitude(),
            exponent: value.exponent(),
        }
    }
}

impl IntermediateFloat {
    /// From the manual page 9:
    /// ...if this absolute value falls outside this range, however,
    /// the fractional part itself is shifted to the left or right as
    /// necessary to restore it to this range, and the exponent is modified accordingly
    ///
    /// This normalizes the fractoin by shifting and adjusting the exponent, however
    /// the resulting exponent may still be out of range for a SpeedCoFloat. Bounds
    /// are checked during conversion (SpeedCoFloat::try_from)
    fn normalize(&mut self) {
        if self.magnitude == 0 {
            return;
        }
        // Shift left and decrement exponent until normalized
        while self.magnitude < (1 << 34) {
            self.magnitude <<= 1;
            self.exponent -= 1;
        }
        // Shift right and increment exponent until normalized
        while self.magnitude >= (1 << 35) {
            self.magnitude >>= 1;
            self.exponent += 1;
        }
    }

    /// Convenience function for obtaining the signed fractional part
    fn fraction(&self) -> i128 {
        let magnitude = self.magnitude as i128;
        if self.sign { -magnitude } else { magnitude }
    }
}

/// Rounded division. The SpeedCo explicitly states this is needed for division,
/// whereas native Rust integer division truncates the remainder
fn div_round(a: u128, b: u128) -> u128 {
    (a + b / 2) / b
}

#[expect(
    clippy::unusual_byte_groupings,
    reason = "Follows byte grouping from the Speedco manual"
)]
#[cfg(test)]
mod tests {
    use super::*;

    fn ifloat(sign: bool, magnitude: u128, exponent: i32) -> IntermediateFloat {
        IntermediateFloat {
            sign,
            magnitude,
            exponent,
        }
    }

    fn decimal(input: &str) -> SpeedCoFloat {
        SpeedCoFloat::from_str(input).unwrap()
    }

    #[test]
    fn test_to_decimal() {
        for (sign, digits, exponent) in [
            (false, 1_250_000_000, 2),
            (true, 7_500_000_000, -2),
            (true, 0, 0),
        ] {
            let float = SpeedCoFloat::from_decimal(sign, digits, exponent).unwrap();
            assert_eq!(float.to_decimal().unwrap(), (sign, digits, exponent));
        }
    }

    #[test]
    fn test_display() {
        for (exponent, expected) in [
            (2, "-12.34567899"),
            (0, "-0.1234567899"),
            (-1, "-0.0123456789"),
            (-9, "-0.0000000001"),
            (-10, "-0.0"),
        ] {
            let value = SpeedCoFloat::from_decimal(true, 1_234_567_899, exponent).unwrap();
            assert_eq!(value.to_string(), expected);
        }
    }

    #[test]
    fn test_decimal_literals() {
        for (input, sign, digits, exponent) in [
            ("+0012.50", false, 1_250_000_000, 2),
            ("-0.0075", true, 7_500_000_000, -2),
            ("-0.0", true, 0, 0),
        ] {
            assert_eq!(
                decimal(input),
                SpeedCoFloat::from_decimal(sign, digits, exponent).unwrap()
            );
        }
    }

    #[test]
    fn test_decimal_one() {
        let one = decimal("1");

        // Manual page 8: "It is important to note that because of the intrinsic
        // error involved in conversion from the decimal floating-point form to
        // the binary floating-point form, the programmer should not expect an
        // exact correspondence between his decimal input and the resulting
        // binary numbers stored in the machine. For example, the
        // floating-decimal number with fractional part +.1 and exponent part +1
        // (which is a floating-decimal representation of the integer 1) happens
        // to result in the stored binary number 1 + 2^-34."
        assert_eq!(one.fraction(), 1 + (1 << 34));
        assert_eq!(one.exponent(), 1);
    }

    #[test]
    fn test_checked_add() {
        for (a, b, sum) in [
            ("0.5", "0.25", "0.75"),
            ("0.25", "0.5", "0.75"),
            ("0.5", "-0.25", "0.25"),
            ("-0.5", "0.25", "-0.25"),
            ("-0.5", "-0.25", "-0.75"),
            ("0.25", "0.25", "0.5"),
            ("0.75", "-0.5", "0.25"),
        ] {
            assert_eq!(decimal(a).checked_add(decimal(b)), Ok(decimal(sum)),);
        }
    }

    #[test]
    fn test_add_zero_uh_oh() {
        assert_eq!(
            decimal("0").checked_add(decimal("0.01")),
            Ok(decimal("0.01"))
        );
    }

    #[test]
    fn test_checked_sub() {
        for (a, b, difference) in [
            ("0.5", "0.25", "0.25"),
            ("0.25", "0.5", "-0.25"),
            ("0.5", "-0.25", "0.75"),
            ("-0.5", "0.25", "-0.75"),
            ("-0.5", "-0.25", "-0.25"),
            ("0.25", "-0.25", "0.5"),
            ("0.75", "0.5", "0.25"),
            ("0.5", "0", "0.5"),
            ("0", "0.5", "-0.5"),
            ("0.01", "0", "0.01"),
        ] {
            assert_eq!(
                decimal(a).checked_sub(decimal(b)),
                Ok(decimal(difference)),
                "{a} - {b}"
            );
        }
    }

    #[test]
    fn test_checked_mul() {
        for (a, b, product) in [
            ("0.5", "0.75", "0.375"),
            ("0.75", "0.75", "0.5625"),
            ("-0.75", "0.75", "-0.5625"),
            ("-0.75", "-0.75", "0.5625"),
            ("5", "0.5", "2.5"),
            ("0", "-1", "-0"),
        ] {
            assert_eq!(
                decimal(a).checked_mul(decimal(b)),
                Ok(decimal(product)),
                "{a} × {b}"
            );
        }
    }

    #[test]
    fn test_checked_div() {
        for (a, b, quotient) in [
            ("0.375", "0.5", "0.75"),
            ("0.5625", "0.75", "0.75"),
            ("0.5625", "-0.75", "-0.75"),
            ("-0.5625", "-0.75", "0.75"),
            ("2.5", "0.5", "5"),
            ("0", "-0.5", "-0"),
        ] {
            assert_eq!(
                decimal(a).checked_div(decimal(b)),
                Ok(decimal(quotient)),
                "{a} / {b}"
            );
        }
        for zero in ["0", "-0"] {
            assert_eq!(
                decimal("0.5").checked_div(decimal(zero)),
                Err(SpeedCoFloatError::DivisionByZero)
            );
        }
    }

    #[test]
    fn test_packing() {
        let cases: [(IntermediateFloat, u128); _] = [
            (
                // Zero
                ifloat(false, 0, 0),
                0b_0_00000000000000000000000000000000000_0_00000000000000000_000000000000000000,
            ),
            (
                // Negative zero
                ifloat(true, 0, 0),
                0b_1_00000000000000000000000000000000000_0_00000000000000000_000000000000000000,
            ),
            (
                // 1
                ifloat(false, 1 << 34, 1),
                0b_0_10000000000000000000000000000000000_0_00000000000000001_000000000000000000,
            ),
            (
                // -0.25
                ifloat(true, 1 << 34, -1),
                0b_1_10000000000000000000000000000000000_1_00000000000000001_000000000000000000,
            ),
            (
                // Max fraction and max exponent
                ifloat(false, (1 << 35) - 1, (1 << 17) - 1),
                0b_0_11111111111111111111111111111111111_0_11111111111111111_000000000000000000,
            ),
            (
                // Maximum negative exponent
                ifloat(false, 1 << 34, -((1 << 17) - 1)),
                0b_0_10000000000000000000000000000000000_1_11111111111111111_000000000000000000,
            ),
            (
                // Normalized 1.5 x 2^2 -> 0.75 x 2^3
                ifloat(false, 3 << 34, 2),
                0b_0_11000000000000000000000000000000000_0_00000000000000011_000000000000000000,
            ),
        ];
        for (input, expected) in cases {
            let packed = SpeedCoFloat::try_from(input).unwrap();
            assert_eq!(u128::from(packed.0), expected);
        }
    }

    #[test]
    fn test_packing_exp_overflow() {
        let cases: [(IntermediateFloat, i32); _] = [
            // Positive exponent overflow
            (ifloat(false, 1 << 34, 1 << 17), 1 << 17), // forgot -1 !
            // Negative exponent overflow
            (ifloat(false, 1 << 34, -(1 << 17)), -(1 << 17)),
            // Overflow after normalization
            (ifloat(false, 1 << 35, 131071), 131072),
        ];
        for (input, expected) in cases {
            assert_eq!(
                SpeedCoFloat::try_from(input.clone()),
                Err(SpeedCoFloatError::ExponentOverflow(expected))
            );
        }
    }

    #[test]
    fn test_normalize() {
        let cases = [
            // Zero
            (ifloat(false, 0, 0), ifloat(false, 0, 0)),
            // Negative 0
            (ifloat(true, 0, 0), ifloat(true, 0, 0)),
            // Already normalized
            (ifloat(false, 1 << 34, 1), ifloat(false, 1 << 34, 1)),
            // 0.25 x 2^2 -> 0.5 x 2^1
            (ifloat(false, 1 << 33, 2), ifloat(false, 1 << 34, 1)),
            // -0.125 x 2^3 -> -0.5 x 2^1
            (ifloat(true, 1 << 32, 3), ifloat(true, 1 << 34, 1)),
            // 1.0 x 2^0 -> 0.5 x 2^1
            (ifloat(false, 1 << 35, 0), ifloat(false, 1 << 34, 1)),
            // -2.0 x 2^0 -> -0.5 x 2^2
            (ifloat(true, 1 << 36, 0), ifloat(true, 1 << 34, 2)),
            // 1.5 x 2^2 -> 0.75 x 2^3
            (ifloat(false, 3 << 34, 2), ifloat(false, 3 << 33, 3)),
        ];
        for (mut input, expected) in cases {
            input.normalize();
            assert_eq!(input, expected);
        }
    }

    #[test]
    fn test_abs() {
        let cases: [(u128, u128); _] = [
            (
                // 1 to 1
                0b_0_10000000000000000000000000000000000_0_00000000000000001_000000000000000000,
                0b_0_10000000000000000000000000000000000_0_00000000000000001_000000000000000000,
            ),
            (
                // -1 to 1
                0b_1_10000000000000000000000000000000000_0_00000000000000001_000000000000000000,
                0b_0_10000000000000000000000000000000000_0_00000000000000001_000000000000000000,
            ),
            (Word72::MAX, Word72::MAX >> 1),
        ];
        for (input, expected) in cases {
            let word = Word72::try_from(input).unwrap();
            let float = SpeedCoFloat::from(word);
            assert_eq!(
                Word72::from(float.abs()),
                Word72::try_from(expected).unwrap()
            );
        }
    }

    #[test]
    fn test_negate() {
        let cases: [(u128, u128); _] = [
            (
                // 1 to -1
                0b_0_10000000000000000000000000000000000_0_00000000000000001_000000000000000000,
                0b_1_10000000000000000000000000000000000_0_00000000000000001_000000000000000000,
            ),
            (
                // -1 to 1
                0b_1_10000000000000000000000000000000000_0_00000000000000001_000000000000000000,
                0b_0_10000000000000000000000000000000000_0_00000000000000001_000000000000000000,
            ),
            (
                // 0 to -0
                0b_0_00000000000000000000000000000000000_0_00000000000000000_000000000000000000,
                0b_1_00000000000000000000000000000000000_0_00000000000000000_000000000000000000,
            ),
            (
                // all bits set
                Word72::MAX,
                Word72::MAX >> 1,
            ),
        ];
        for (input, expected) in cases {
            let word = Word72::try_from(input).unwrap();
            let float = SpeedCoFloat::from(word);
            assert_eq!(Word72::from(-float), Word72::try_from(expected).unwrap());
        }
    }

    #[test]
    fn test_normalized() {
        let cases: [(u128, bool); _] = [
            (
                0b_0_00000000000000000000000000000000000_0_00000000000000000_000000000000000000,
                true,
            ),
            (
                0b_0_10000000000000000000000000000000000_0_00000000000000001_000000000000000000,
                true,
            ),
            (
                0b_0_01000000000000000000000000000000000_0_00000000000000001_000000000000000000,
                false,
            ),
            // Zero fraction with exponent -235 (manual pages 9-10)
            (
                0b_0_00000000000000000000000000000000000_1_00000000011101011_000000000000000000,
                true,
            ),
        ];
        for (input, expected) in cases {
            let w = Word72::try_from(input).unwrap();
            let float = SpeedCoFloat::from(w);
            assert_eq!(float.is_normalized(), expected);
        }
    }

    #[test]
    fn test_signed_component_extraction() {
        let cases: [(u128, i64, i32); _] = [
            (
                0b_0_11111111111111111111111111111111111_1_11111111111111111_000000000000000000,
                (1 << 35) - 1,
                -((1 << 17) - 1),
            ),
            (
                0b_1_11111111111111111111111111111111111_0_11111111111111111_000000000000000000,
                -((1 << 35) - 1),
                (1 << 17) - 1,
            ),
            (
                0b_1_00000000000000000000000000000000000_1_00000000000000000_000000000000000000,
                0,
                0,
            ),
        ];

        for (input, expected_fraction, expected_exponent) in cases {
            let w = Word72::try_from(input).unwrap();
            let float = SpeedCoFloat::from(w);
            assert_eq!(float.fraction(), expected_fraction);
            assert_eq!(float.exponent(), expected_exponent);
        }
    }

    #[test]
    fn test_sign_extraction() {
        let cases = [
            (
                // f                                     e
                0b_0_10000000000000000000000000000000000_0_00000000000000001_000000000000000000,
                false,
                false,
            ),
            (
                0b_0_10000000000000000000000000000000000_1_00000000000000001_000000000000000000,
                false,
                true,
            ),
            (
                0b_1_10000000000000000000000000000000000_1_00000000000000001_000000000000000000,
                true,
                true,
            ),
            (
                0b_1_10000000000000000000000000000000000_0_00000000000000001_000000000000000000,
                true,
                false,
            ),
        ];
        for (case, expected_frac_sign, expected_exp_sign) in cases {
            let w = Word72::try_from(case).unwrap();
            let float = SpeedCoFloat::from(w);
            assert_eq!(float.fraction_sign(), expected_frac_sign);
            assert_eq!(float.exponent_sign(), expected_exp_sign);
        }
    }

    #[test]
    fn test_magnitude_extraction() {
        // case, expected fraction, expected exponent
        let cases: [(u128, u128, u128); _] = [
            // 0
            (
                0b_0_00000000000000000000000000000000000_0_00000000000000000_000000000000000000,
                0,
                0,
            ),
            // 0.5
            (
                0b_0_10000000000000000000000000000000000_0_00000000000000000_000000000000000000,
                1 << 34,
                0,
            ),
            // 1
            (
                0b_0_10000000000000000000000000000000000_0_00000000000000001_000000000000000000,
                1 << 34,
                1,
            ),
            // 3
            (
                0b_0_11000000000000000000000000000000000_0_00000000000000010_000000000000000000,
                3 << 33,
                2,
            ),
            // 5
            (
                0b_0_10100000000000000000000000000000000_0_00000000000000011_000000000000000000,
                5 << 32,
                3,
            ),
            // Converted decimal 1 from manual page 8
            (
                0b_0_10000000000000000000000000000000001_0_00000000000000001_000000000000000000,
                (1 << 34) + 1,
                1,
            ),
            // Max fraction
            (
                0b_0_11111111111111111111111111111111111_0_00000000000000000_000000000000000000,
                (1 << 35) - 1,
                0,
            ),
            // Max exponent
            (
                0b_0_10000000000000000000000000000000000_0_11111111111111111_000000000000000000,
                1 << 34,
                (1 << 17) - 1,
            ),
        ];
        for (case, expected_frac_mag, expected_exp_sign) in cases {
            let w = Word72::try_from(case).unwrap();
            let float = SpeedCoFloat::from(w);
            assert_eq!(float.fraction_magnitude(), expected_frac_mag);
            assert_eq!(float.exponent_magnitude(), expected_exp_sign);
        }
    }
}

use crate::mem::Word72;
use std::ops::{Neg, Range};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) enum SpeedCoFloatError {
    ExponentOverflow(i32),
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
        // TODO: These while loops could be optimized. Check out .leading_zeros()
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
}

#[expect(
    clippy::unusual_byte_groupings,
    reason = "Follows byte grouping from the Speedco manual"
)]
#[cfg(test)]
mod tests {
    use super::*;

    // Helper to create an IntermediateFloat for testing
    fn ifloat(sign: bool, magnitude: u128, exponent: i32) -> IntermediateFloat {
        IntermediateFloat {
            sign,
            magnitude,
            exponent,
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

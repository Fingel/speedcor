use std::error::Error;
use std::fmt::Display;
use std::ops::Range;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Word72Error {
    Overflow { value: u128, width: u32 },
    BitIndexOutOfBounds(u32),
    InvalidBitRange(Range<u32>),
}

impl Display for Word72Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Overflow { value, width } => {
                write!(f, "Value {value} cannot be represented in {width} bits")
            }
            Self::BitIndexOutOfBounds(index) => {
                write!(
                    f,
                    "Bit index {} is out of bounds for Word72 (0..{})",
                    index,
                    Word72::BITS,
                )
            }
            Self::InvalidBitRange(range) => {
                write!(
                    f,
                    "Range {} -> {} is not vald for Word72 with bit size {}",
                    range.start,
                    range.end,
                    Word72::BITS
                )
            }
        }
    }
}

impl Error for Word72Error {}

type Result<T> = std::result::Result<T, Word72Error>;

/// Speedco uses 72-bit words, which is 2x the IBM 701's 36 bit words
/// A single word is the basis of both speedco's floating point numbers
/// as well as instruction codes.
#[repr(transparent)]
#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
pub(crate) struct Word72(u128);

impl Word72 {
    pub(crate) const BITS: u32 = 72;
    pub(crate) const MIN: u128 = 0;
    pub(crate) const MAX: u128 = (1 << Self::BITS) - 1;

    pub(crate) fn get_bit(self, index: u32) -> Result<bool> {
        Self::check_index(index)?;
        Ok((self.0 >> index) & 0x1 == 1)
    }

    pub(crate) fn set_bit(&mut self, index: u32) -> Result<()> {
        Self::check_index(index)?;
        self.0 |= 1 << index;
        Ok(())
    }

    pub(crate) fn clear_bit(&mut self, index: u32) -> Result<()> {
        Self::check_index(index)?;
        self.0 &= !(1 << index);
        Ok(())
    }

    pub(crate) fn toggle_bit(&mut self, index: u32) -> Result<()> {
        Self::check_index(index)?;
        self.0 ^= 1 << index;
        Ok(())
    }

    pub(crate) fn get_bits(self, range: Range<u32>) -> Result<u128> {
        Self::check_range(&range)?;
        let mask = (1 << (range.end - range.start)) - 1;
        Ok((self.0 >> range.start) & mask)
    }

    pub(crate) fn set_bits(&mut self, range: Range<u32>, value: u128) -> Result<()> {
        Self::check_range(&range)?;
        let width = range.end - range.start;
        let max = (1u128 << width) - 1;
        if value > max {
            return Err(Word72Error::Overflow { value, width });
        }
        self.0 &= !(max << range.start);
        self.0 |= value << range.start;
        Ok(())
    }

    fn check_index(index: u32) -> Result<()> {
        if index >= Self::BITS {
            return Err(Word72Error::BitIndexOutOfBounds(index));
        }
        Ok(())
    }

    fn check_range(range: &Range<u32>) -> Result<()> {
        if range.start >= range.end || range.end > Self::BITS {
            return Err(Word72Error::InvalidBitRange(range.clone()));
        }
        Ok(())
    }
}

impl TryFrom<u128> for Word72 {
    type Error = Word72Error;

    fn try_from(bits: u128) -> Result<Self> {
        if bits > Self::MAX {
            return Err(Word72Error::Overflow {
                value: bits,
                width: Self::BITS,
            });
        }
        Ok(Self(bits))
    }
}

impl From<Word72> for u128 {
    fn from(word: Word72) -> Self {
        word.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_word72_try_from() {
        assert_eq!(Word72::try_from(Word72::MIN), Ok(Word72(Word72::MIN)));
        assert!(Word72::try_from((1 << 72) - 1).is_ok());
        assert!(Word72::try_from(4722366482869645213695).is_ok());
        assert!(Word72::try_from(1 << 72).is_err());
        assert!(Word72::try_from(4722366482869645213696).is_err());
        assert_eq!(
            Word72::try_from(u128::MAX),
            Err(Word72Error::Overflow {
                value: u128::MAX,
                width: Word72::BITS
            })
        );
    }

    #[test]
    fn test_word72_round_trip() {
        assert_eq!(
            u128::from(Word72::try_from(Word72::MAX).unwrap()),
            Word72::MAX
        );
        assert_eq!(
            u128::from(Word72::try_from(Word72::MIN).unwrap()),
            Word72::MIN
        );
    }

    #[test]
    fn test_word72_get_bit() {
        let w = Word72::try_from(0b010).unwrap();
        assert_eq!(w.get_bit(0), Ok(false));
        assert_eq!(w.get_bit(1), Ok(true));
        assert_eq!(w.get_bit(2), Ok(false));
        assert_eq!(w.get_bit(Word72::BITS - 1), Ok(false));

        assert_eq!(
            w.get_bit(Word72::BITS),
            Err(Word72Error::BitIndexOutOfBounds(Word72::BITS))
        );
    }

    #[test]
    fn test_word72_set_bit() {
        let mut w = Word72::default();
        assert_eq!(w.get_bit(0), Ok(false));
        assert_eq!(u128::from(w), 0);

        w.set_bit(0).unwrap();
        assert_eq!(w.get_bit(0), Ok(true));
        assert_eq!(u128::from(w), 1);
    }

    #[test]
    fn test_word72_clear_bit() {
        let mut w = Word72::try_from(0b11).unwrap();
        assert_eq!(w.get_bit(1), Ok(true));
        assert_eq!(u128::from(w), 0b11);

        w.clear_bit(1).unwrap();
        assert_eq!(w.get_bit(1), Ok(false));
        assert_eq!(u128::from(w), 0b01);
    }

    #[test]
    fn test_word72_toggle_bit() {
        let mut w = Word72::try_from(0b11).unwrap();
        assert_eq!(w.get_bit(1), Ok(true));
        assert_eq!(u128::from(w), 0b11);

        w.toggle_bit(1).unwrap();
        assert_eq!(w.get_bit(1), Ok(false));
        assert_eq!(u128::from(w), 0b01);

        w.toggle_bit(1).unwrap();
        assert_eq!(w.get_bit(1), Ok(true));
        assert_eq!(u128::from(w), 0b11);
    }

    #[test]
    #[expect(
        clippy::reversed_empty_ranges,
        reason = "Test that reversed ranges result in an error"
    )]
    fn test_word72_get_bits() {
        let w = Word72::try_from(0b0110).unwrap();
        assert_eq!(w.get_bits(1..3).unwrap(), 0b11);
        assert_eq!(w.get_bits(0..2).unwrap(), 0b10);
        assert_eq!(w.get_bits(2..4).unwrap(), 0b01);
        assert_eq!(w.get_bits(0..1).unwrap(), 0b0);

        let w = Word72::try_from(Word72::MAX).unwrap();
        assert_eq!(w.get_bits(71..72).unwrap(), 1);
        assert_eq!(w.get_bits(0..72).unwrap(), Word72::MAX);
        assert!(w.get_bits(0..0).is_err());
        assert!(w.get_bits(72..72).is_err());
        assert!(w.get_bits(0..73).is_err());
        assert!(w.get_bits(72..73).is_err());
        assert!(w.get_bits(73..73).is_err());
        assert!(w.get_bits(3..1).is_err()); // reversed/empty range
    }

    #[test]
    fn test_word72_set_bits() {
        let cases = [
            // Initial   Range Value  Expected
            (0b00000000, 2..5, 0b101, 0b00010100),
            (0b11111111, 2..5, 0b000, 0b11100011),
            (0b11011011, 2..5, 0b101, 0b11010111),
            (0b11011011, 2..5, 0b111, 0b11011111),
            (0b11011011, 2..5, 0b110, 0b11011011), // initial same as expected
            (0b0, 0..1, 0b1, 0b1),
            (0b0, 71..72, 0b1, 1u128 << 71),
            (0b0, 0..72, Word72::MAX, Word72::MAX),
            (Word72::MAX, 0..72, 0b0, 0b0),
            (Word72::MAX, 0..1, 0b0, Word72::MAX - 1),
        ];
        for (initial, range, value, expected) in cases {
            let mut w = Word72::try_from(initial).unwrap();
            w.set_bits(range.clone(), value).unwrap();
            assert_eq!(
                u128::from(w),
                expected,
                "initial={initial:b}, range={range:?}, value={value:b}"
            );
            assert_eq!(w.get_bits(range).unwrap(), value);
        }
    }

    #[test]
    fn test_word72_set_bits_range_overflow() {
        let cases = [
            // Range, value, valid
            (0..1, 2, false),
            (2..5, 7, true),
            (2..5, 8, false),
            (0..72, 1u128 << 72, false),
            (0..72, u128::MAX, false),
        ];
        for (range, value, valid) in cases {
            let mut w = Word72::default();
            let width = range.end - range.start;
            let result = w.set_bits(range, value);

            if valid {
                assert!(result.is_ok());
            } else {
                assert_eq!(result, Err(Word72Error::Overflow { value, width }));
                assert_eq!(w, Word72::default());
            }
        }
    }

    #[test]
    #[expect(
        clippy::reversed_empty_ranges,
        reason = "Test that reversed ranges result in an error"
    )]
    fn test_word72_set_bits_invalid_range() {
        let cases = [0..0, 72..72, 0..73, 72..73, 73..73, 3..1];
        for range in cases {
            let mut w = Word72::try_from(Word72::MAX).unwrap();
            assert_eq!(
                w.set_bits(range.clone(), 0b0),
                Err(Word72Error::InvalidBitRange(range))
            );
            assert_eq!(u128::from(w), Word72::MAX);
        }
    }
}

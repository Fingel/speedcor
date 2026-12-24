use std::error::Error;
use std::fmt::Display;
use std::ops::Range;

#[derive(Debug, PartialEq, Eq)]
enum Word72Error {
    Overflow(u128),
    BitIndexOutOfBounds(u32),
    InvalidBitRange(Range<u32>),
}

impl Display for Word72Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Overflow(value) => {
                write!(
                    f,
                    "Value {} exceeds the maximum representable value for Word72 of {}",
                    value,
                    Word72::MAX,
                )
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
struct Word72(u128);

impl Word72 {
    const BITS: u32 = 72;
    const MIN: u128 = 0;
    const MAX: u128 = (1 << Self::BITS) - 1;

    fn get_bit(self, index: u32) -> Result<bool> {
        Self::check_index(index)?;
        Ok((self.0 >> index) & 0x1 == 1)
    }

    fn set_bit(&mut self, index: u32) -> Result<()> {
        Self::check_index(index)?;
        self.0 |= 1 << index;
        Ok(())
    }

    fn clear_bit(&mut self, index: u32) -> Result<()> {
        Self::check_index(index)?;
        self.0 &= !(1 << index);
        Ok(())
    }

    fn toggle_bit(&mut self, index: u32) -> Result<()> {
        Self::check_index(index)?;
        self.0 ^= 1 << index;
        Ok(())
    }

    fn get_bits(self, range: Range<u32>) -> Result<u128> {
        Self::check_range(&range)?;
        let mask = (1 << (range.end - range.start)) - 1;
        Ok((self.0 >> range.start) & mask)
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
            return Err(Word72Error::Overflow(bits));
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
            Err(Word72Error::Overflow(u128::MAX))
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
        let w = Word72::try_from(2).unwrap();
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
        let mut w = Word72::try_from(3).unwrap();
        assert_eq!(w.get_bit(1), Ok(true));
        assert_eq!(u128::from(w), 3);

        w.clear_bit(1).unwrap();
        assert_eq!(w.get_bit(1), Ok(false));
        assert_eq!(u128::from(w), 1);
    }

    #[test]
    fn test_word72_toggle_bit() {
        let mut w = Word72::try_from(3).unwrap();
        assert_eq!(w.get_bit(1), Ok(true));
        assert_eq!(u128::from(w), 3);

        w.toggle_bit(1).unwrap();
        assert_eq!(w.get_bit(1), Ok(false));
        assert_eq!(u128::from(w), 1);

        w.toggle_bit(1).unwrap();
        assert_eq!(w.get_bit(1), Ok(true));
        assert_eq!(u128::from(w), 3);
    }

    #[test]
    #[expect(
        clippy::reversed_empty_ranges,
        reason = "Test that reversed ranges result in an error"
    )]
    fn test_word72_get_bits() {
        let w = Word72::try_from(6).unwrap(); // 0 1 1 0
        assert_eq!(w.get_bits(1..3).unwrap(), 3);
        assert_eq!(w.get_bits(0..2).unwrap(), 2);
        assert_eq!(w.get_bits(2..4).unwrap(), 1);
        assert_eq!(w.get_bits(0..1).unwrap(), 0);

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
}

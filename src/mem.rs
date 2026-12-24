use std::error::Error;
use std::fmt::Display;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
struct Word72Overflow(u128);

impl Display for Word72Overflow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Value {} exceeds the maximum representable value for Word72 of {}",
            self.0,
            Word72::MAX,
        )
    }
}

impl Error for Word72Overflow {}

/// Speedco uses 72-bit words (Page 7)
#[repr(transparent)]
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
struct Word72(u128);

impl Word72 {
    const BITS: u32 = 72;
    const MIN: u128 = 0;
    const MAX: u128 = (1 << Self::BITS) - 1;
}

impl TryFrom<u128> for Word72 {
    type Error = Word72Overflow;

    fn try_from(bits: u128) -> Result<Self, Self::Error> {
        if bits > Self::MAX {
            return Err(Word72Overflow(bits));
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
        assert_eq!(Word72::try_from(u128::MAX), Err(Word72Overflow(u128::MAX)));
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
}

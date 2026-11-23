//! Role wrapper for the blocklist fields.

use core::fmt;

/// A blocklist entry: a vocabulary code the object forbids.
///
/// `Banner.btype`, `Banner.battr`, `Video.battr`, `Audio.battr` and
/// `Native.battr` are blocklists in `OpenRTB`, while `Bid.attr` is a positive
/// list over the same `AdCOM` creative-attributes vocabulary. The wrapper makes
/// the two roles different types, so a blocked code cannot be written into a
/// positive field.
///
/// The role is applied only by [`Blocked::new`]; there is deliberately no
/// `From` implementation, so an implicit conversion cannot apply it by accident.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Blocked<T>(T);

impl<T> Blocked<T> {
    /// Wraps a vocabulary code as blocked.
    pub(crate) const fn new(blocked: T) -> Self {
        Self(blocked)
    }

    /// Returns the vocabulary code this blocklist forbids.
    pub(crate) const fn code(&self) -> T
    where
        T: Copy,
    {
        self.0
    }
}

impl<T: fmt::Display> fmt::Display for Blocked<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::string::ToString;

    use super::Blocked;
    use crate::code::{BannerAdType, CreativeAttribute};

    #[test]
    fn a_blocked_code_displays_its_wire_value() {
        assert_eq!(Blocked::new(BannerAdType::IFRAME).to_string(), "4");
        assert_eq!(Blocked::new(CreativeAttribute::AUDIO_AUTOPLAY).to_string(), "1");
    }

    #[test]
    fn code_returns_the_wrapped_entry() {
        let blocked = Blocked::new(CreativeAttribute::AUDIO_USER_INITIATED);

        assert_eq!(blocked.code(), CreativeAttribute::AUDIO_USER_INITIATED);
    }
}

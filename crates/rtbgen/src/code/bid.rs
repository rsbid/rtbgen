//! Codes of the bid response.

use core::fmt;

/// The reason a bidder returned no bid: `BidResponse.nbr`.
///
/// The type carries the three standard reasons this crate emits. The numeric
/// values are the `OpenRTB` 2.6 ones; a parser must reject a value it does not
/// know, which is why the deliberately invalid values live in `degrade`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Nbr(Reason);

/// The closed set of `nbr` reasons.
///
/// `Nbr` is a newtype over this enum rather than a bare number: a value the
/// crate cannot name does not exist, so [`Nbr::name`] needs no wildcard arm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reason {
    /// `0`: unknown error.
    Unknown,
    /// `2`: invalid request.
    InvalidRequest,
    /// `3`: known web spider.
    KnownSpider,
}

impl Nbr {
    /// `0`: unknown error.
    pub const UNKNOWN: Self = Self(Reason::Unknown);

    /// `2`: invalid request.
    pub const INVALID_REQUEST: Self = Self(Reason::InvalidRequest);

    /// `3`: known web spider.
    pub const KNOWN_SPIDER: Self = Self(Reason::KnownSpider);

    /// Every reason this crate emits.
    pub const ALL: [Self; 3] = [Self::UNKNOWN, Self::INVALID_REQUEST, Self::KNOWN_SPIDER];

    /// The stable name used by the corpus manifest and the command line.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self.0 {
            Reason::Unknown => "unknown",
            Reason::InvalidRequest => "invalid_request",
            Reason::KnownSpider => "known_spider",
        }
    }

    /// The `OpenRTB` wire code of the reason.
    const fn code(self) -> u16 {
        match self.0 {
            Reason::Unknown => 0,
            Reason::InvalidRequest => 2,
            Reason::KnownSpider => 3,
        }
    }

    /// Parses the exact `snake_case` name of a reason.
    ///
    /// # Errors
    ///
    /// Returns [`UnknownNbr`] when `name` is not one of [`Nbr::ALL`]'s names.
    pub fn from_name(name: &str) -> Result<Self, UnknownNbr> {
        Self::ALL.into_iter().find(|reason| reason.name() == name).ok_or(UnknownNbr)
    }
}

/// The error returned by [`Nbr::from_name`] for an unknown name.
#[derive(Debug, Clone, Copy)]
pub struct UnknownNbr;

impl fmt::Display for UnknownNbr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("unknown nbr reason; expected one of:")?;

        let mut names = Nbr::ALL.iter();
        if let Some(first) = names.next() {
            write!(f, " {first}")?;
        }
        for reason in names {
            write!(f, ", {}", reason.name())?;
        }

        Ok(())
    }
}

impl core::error::Error for UnknownNbr {}

impl fmt::Display for Nbr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.code())
    }
}

/// The media type of a bid: `Bid.mtype`.
///
/// Values `1..=4` are the `OpenRTB` 2.6 codes. A bid carries the type of the
/// impression it answers, so the generator derives this value from the request
/// rather than exposing it as a knob.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MType(u16);

impl MType {
    /// `1`: banner.
    pub(crate) const BANNER: Self = Self(1);

    /// `2`: video.
    pub(crate) const VIDEO: Self = Self(2);

    /// `3`: audio.
    pub(crate) const AUDIO: Self = Self(3);

    /// `4`: native.
    pub(crate) const NATIVE: Self = Self(4);

    /// Returns a code that does not match this media type.
    pub(crate) const fn mismatched(self) -> Self {
        match self.0 {
            1 => Self::VIDEO,
            2 => Self::NATIVE,
            _ => Self::BANNER,
        }
    }
}

impl fmt::Display for MType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The media rating of a creative: `Bid.qagmediarating`.
///
/// Values `1..=3` are the `OpenRTB` codes; `1` is suitable for all audiences.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct QagMediaRating(u16);

impl QagMediaRating {
    /// `1`: suitable for all audiences.
    pub(crate) const ALL_AUDIENCES: Self = Self(1);
}

impl fmt::Display for QagMediaRating {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The position of a bid inside an ad pod: `Bid.slotinpod`.
///
/// These are the `OpenRTB` 2.6 codes. The values are carried by the model and
/// written only under 2.6. The generator does not emit the field because the
/// request model has no pod fields; `0` means "any ad in the pod", not "not in
/// a pod".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SlotInPod(u16);

impl fmt::Display for SlotInPod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A creative attribute of a bid: an element of `Bid.attr`.
///
/// Values `1..=23` come from `AdCOM`'s creative-attributes list. Unlike
/// [`BlockedCreativeAttribute`](crate::code::BlockedCreativeAttribute), this is
/// the positive list of attributes the bid carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CreativeAttribute(u16);

impl CreativeAttribute {
    /// `1`: audio ad that starts playing automatically.
    pub(crate) const AUDIO_AUTOPLAY: Self = Self(1);

    /// `2`: audio ad that starts only after the user initiates playback.
    pub(crate) const AUDIO_USER_INITIATED: Self = Self(2);

    /// `3`: expandable ad that expands without user interaction.
    pub(crate) const EXPANDABLE_AUTOMATIC: Self = Self(3);

    /// `6`: in-banner video that starts playing automatically.
    pub(crate) const IN_BANNER_VIDEO_AUTOPLAY: Self = Self(6);

    /// `12`: text-only creative.
    pub(crate) const TEXT_ONLY: Self = Self(12);

    /// `15`: the creative provides an audio on/off control.
    pub(crate) const AUDIO_ON_OFF_BUTTON: Self = Self(15);

    /// `16`: the creative provides a skip control.
    pub(crate) const SKIP_BUTTON: Self = Self(16);

    /// `18`: responsive, sizeless or fluid creative.
    pub(crate) const RESPONSIVE: Self = Self(18);

    /// Returns the numeric code shared with `BlockedCreativeAttribute`.
    pub(crate) const fn value(self) -> u16 {
        self.0
    }
}

impl fmt::Display for CreativeAttribute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::string::ToString;

    use super::{CreativeAttribute, MType, Nbr, QagMediaRating, SlotInPod};

    #[test]
    fn codes_render_as_their_numeric_values() {
        assert_eq!(Nbr::UNKNOWN.to_string(), "0");
        assert_eq!(Nbr::INVALID_REQUEST.to_string(), "2");
        assert_eq!(Nbr::KNOWN_SPIDER.to_string(), "3");
        assert_eq!(MType::BANNER.to_string(), "1");
        assert_eq!(MType::NATIVE.to_string(), "4");
        assert_eq!(QagMediaRating::ALL_AUDIENCES.to_string(), "1");
        assert_eq!(SlotInPod::default().to_string(), "0");
        assert_eq!(CreativeAttribute::AUDIO_AUTOPLAY.to_string(), "1");
    }

    #[test]
    fn every_nbr_has_a_stable_name() {
        assert_eq!(Nbr::UNKNOWN.name(), "unknown");
        assert_eq!(Nbr::INVALID_REQUEST.name(), "invalid_request");
        assert_eq!(Nbr::KNOWN_SPIDER.name(), "known_spider");
    }

    #[test]
    fn every_nbr_round_trips_through_its_name_set() {
        for reason in Nbr::ALL {
            assert_ne!(reason.name(), "");
            assert!(
                matches!(Nbr::from_name(reason.name()), Ok(parsed) if parsed == reason),
                "{} did not round-trip",
                reason.name()
            );
        }
    }
}

use core::fmt;

/// A response shape that `rtbgen` can generate from a bid request.
///
/// A response profile is always applied to a request: [`crate::Request::respond`]
/// checks that the request can carry it. `NoBid` is the exception that fits
/// every request, because it only names a reason and carries no impression.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseProfile {
    /// A banner bid on a banner impression.
    BannerBid,
    /// A video bid on a video impression; the `adm` is a VAST stub.
    VideoBid,
    /// A native bid on a native impression; the `adm` is native JSON.
    NativeBid,
    /// A bid on a private-marketplace deal.
    DealBid,
    /// Bids split across several seats.
    MultiSeat,
    /// A no-bid response with an `nbr` reason and no `seatbid`.
    NoBid,
    /// Every field the revision allows.
    MaximalResponse,
}

impl ResponseProfile {
    /// Every response profile, in the order used by `--list-profiles` and the corpus.
    pub const ALL: [Self; 7] = [
        Self::BannerBid,
        Self::VideoBid,
        Self::NativeBid,
        Self::DealBid,
        Self::MultiSeat,
        Self::NoBid,
        Self::MaximalResponse,
    ];

    /// The `snake_case` name accepted by [`ResponseProfile::from_name`].
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::BannerBid => "banner_bid",
            Self::VideoBid => "video_bid",
            Self::NativeBid => "native_bid",
            Self::DealBid => "deal_bid",
            Self::MultiSeat => "multi_seat",
            Self::NoBid => "no_bid",
            Self::MaximalResponse => "maximal_response",
        }
    }

    /// A short description of the shape, used by `--list-profiles`.
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::BannerBid => "a banner bid on a banner impression",
            Self::VideoBid => "a video bid with a VAST stub",
            Self::NativeBid => "a native bid with a native JSON adm",
            Self::DealBid => "a bid on a private-marketplace deal",
            Self::MultiSeat => "bids split across several seats",
            Self::NoBid => "a no-bid response with an nbr reason",
            Self::MaximalResponse => "every response field the revision allows",
        }
    }

    /// Parses the exact `snake_case` name of a response profile.
    ///
    /// # Errors
    ///
    /// Returns [`UnknownResponseProfile`] when `name` is not one of
    /// [`ResponseProfile::ALL`]'s names.
    pub fn from_name(name: &str) -> Result<Self, UnknownResponseProfile> {
        Self::ALL.into_iter().find(|profile| profile.name() == name).ok_or(UnknownResponseProfile)
    }
}

impl fmt::Display for ResponseProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The error returned by [`ResponseProfile::from_name`] for an unknown name.
#[derive(Debug, Clone, Copy)]
pub struct UnknownResponseProfile;

impl fmt::Display for UnknownResponseProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("unknown response profile; expected one of:")?;

        let mut names = ResponseProfile::ALL.iter();
        if let Some(first) = names.next() {
            write!(f, " {first}")?;
        }
        for profile in names {
            write!(f, ", {profile}")?;
        }

        Ok(())
    }
}

impl core::error::Error for UnknownResponseProfile {}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::{ResponseProfile, UnknownResponseProfile};

    #[test]
    fn every_profile_round_trips_through_its_name() {
        for profile in ResponseProfile::ALL {
            assert!(matches!(
                ResponseProfile::from_name(profile.name()),
                Ok(found) if found == profile
            ));
        }
    }

    #[test]
    fn names_are_unique_snake_case() {
        let mut names = std::vec::Vec::new();
        for profile in ResponseProfile::ALL {
            let name = profile.name();
            assert!(
                name.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'_'),
                "{name} is not snake_case"
            );
            assert!(names.iter().all(|seen| *seen != name), "{name} is a duplicate");
            names.push(name);
        }
    }

    #[test]
    fn every_profile_describes_its_shape() {
        let mut descriptions = std::vec::Vec::new();
        for profile in ResponseProfile::ALL {
            let description = profile.description();
            assert_ne!(description, "", "{} has no description", profile.name());
            assert!(
                descriptions.iter().all(|seen| *seen != description),
                "{} duplicates a description",
                profile.name()
            );
            descriptions.push(description);
        }
    }

    #[test]
    fn unknown_names_are_rejected() {
        assert!(matches!(ResponseProfile::from_name("BannerBid"), Err(UnknownResponseProfile)));
        assert!(matches!(ResponseProfile::from_name("banner-bid"), Err(UnknownResponseProfile)));
        assert!(matches!(ResponseProfile::from_name(""), Err(UnknownResponseProfile)));
    }

    #[test]
    fn the_error_lists_every_name() {
        let message = std::format!("{UnknownResponseProfile}");

        for profile in ResponseProfile::ALL {
            assert!(message.contains(profile.name()), "{message} does not list {}", profile.name());
        }
    }
}

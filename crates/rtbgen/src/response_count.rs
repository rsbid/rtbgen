/// The number of seats a bid response carries.
///
/// The value is clamped to `1..=3`. The generator never emits an empty seat,
/// so a response with fewer bids than the requested seat count uses fewer
/// seats; the knob is an upper bound, not a promise to pad the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeatCount(u8);

impl SeatCount {
    /// The largest number of seats a response can carry.
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "the wire cap is 3, which fits u8"
    )]
    pub const MAX: Self = Self(crate::wire::MAX_SEATS as u8);

    /// Builds a count, clamping it into `1..=3`.
    #[must_use]
    pub const fn new(count: u8) -> Self {
        let maximum = Self::MAX.0;
        Self(if count < 1 {
            1
        } else if count > maximum {
            maximum
        } else {
            count
        })
    }

    /// Returns the clamped count.
    #[must_use]
    pub const fn count(self) -> u8 {
        self.0
    }
}

/// The maximum number of bids in one seat.
///
/// The value is clamped to `1..=3`. The response as a whole never carries more
/// bids than the request has impressions, so a larger product of
/// [`SeatCount`] and `BidsPerSeat` is clipped to the impressions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BidsPerSeat(u8);

impl BidsPerSeat {
    /// The largest number of bids in one seat.
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "the wire cap is 3, which fits u8"
    )]
    pub const MAX: Self = Self(crate::wire::MAX_BIDS_PER_SEAT as u8);

    /// Builds a count, clamping it into `1..=3`.
    #[must_use]
    pub const fn new(count: u8) -> Self {
        let maximum = Self::MAX.0;
        Self(if count < 1 {
            1
        } else if count > maximum {
            maximum
        } else {
            count
        })
    }

    /// Returns the clamped count.
    #[must_use]
    pub const fn count(self) -> u8 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::{BidsPerSeat, SeatCount};

    #[test]
    fn counts_inside_the_range_are_kept() {
        for count in 1..=SeatCount::MAX.count() {
            assert_eq!(SeatCount::new(count).count(), count);
            assert_eq!(BidsPerSeat::new(count).count(), count);
        }
    }

    #[test]
    fn counts_are_clamped_instead_of_rejected() {
        assert_eq!(SeatCount::new(0).count(), 1);
        assert_eq!(SeatCount::new(u8::MAX).count(), 3);
        assert_eq!(BidsPerSeat::new(0).count(), 1);
        assert_eq!(BidsPerSeat::new(u8::MAX).count(), 3);
    }
}

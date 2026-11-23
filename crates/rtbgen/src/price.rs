use crate::cpm::Cpm;
use crate::money::Money;

/// The price of one bid, in cost-per-mille.
///
/// The value is a [`Cpm`] amount, so it shares the fixed 10⁻⁴ scale and the
/// single parse point with [`Floor`](crate::Floor). A price is never negative:
/// the deliberately negative value a parser must reject belongs to
/// `degrade`, not to this type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Price(Cpm);

impl Price {
    /// Builds a price from a CPM amount.
    ///
    /// This is the response-side parse point and delegates to [`Cpm::new`]:
    /// the float is converted to an integer on this line and never reaches the
    /// wire model.
    #[must_use]
    pub fn cpm(cpm: f64) -> Self {
        Self::with_amount(Cpm::new(cpm))
    }

    /// Builds a price from an amount that is already typed.
    ///
    /// [`Price::cpm`] delegates here, so a caller that holds a [`Cpm`] never
    /// passes through a float.
    #[must_use]
    pub const fn with_amount(amount: Cpm) -> Self {
        Self(amount)
    }

    /// Builds a price from the fixed-scale representation, for the corpus.
    #[must_use]
    pub(crate) const fn from_scaled(scaled: i64) -> Self {
        Self(Cpm::from_scaled(scaled))
    }

    /// Returns the amount; round-trips with [`Price::with_amount`].
    #[must_use]
    pub const fn amount(self) -> Cpm {
        self.0
    }

    /// Returns the fixed-scale amount.
    #[must_use]
    pub(crate) const fn money(self) -> Money {
        self.0.money()
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::string::ToString;

    use super::Price;
    use crate::cpm::Cpm;

    #[test]
    fn price_is_a_cpm_amount() {
        assert_eq!(Price::cpm(1.5).money().to_string(), "1.5");
        assert_eq!(Price::from_scaled(25_000).money().to_string(), "2.5");
    }

    #[test]
    fn the_amount_round_trips_through_cpm() {
        let cpm = Cpm::new(2.0);

        assert_eq!(Price::with_amount(cpm).amount(), cpm);
        assert_eq!(Price::from_scaled(20_000).amount(), cpm);
    }

    #[test]
    fn invalid_cpm_is_zero() {
        assert_eq!(Price::cpm(f64::NAN).money().to_string(), "0.0");
        assert_eq!(Price::cpm(-1.0).money().to_string(), "0.0");
    }
}

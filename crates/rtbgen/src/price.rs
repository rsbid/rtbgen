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
        Self(Cpm::new(cpm))
    }

    /// Builds a price from the fixed-scale representation, for the corpus.
    #[must_use]
    pub(crate) const fn from_scaled(scaled: i64) -> Self {
        Self(Cpm::from_scaled(scaled))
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

    #[test]
    fn price_is_a_cpm_amount() {
        assert_eq!(Price::cpm(1.5).money().to_string(), "1.5");
        assert_eq!(Price::from_scaled(25_000).money().to_string(), "2.5");
    }

    #[test]
    fn invalid_cpm_is_zero() {
        assert_eq!(Price::cpm(f64::NAN).money().to_string(), "0.0");
        assert_eq!(Price::cpm(-1.0).money().to_string(), "0.0");
    }
}

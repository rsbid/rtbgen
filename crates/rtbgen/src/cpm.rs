//! The shared money amount used by bid floors and bid prices.

use crate::money::Money;

/// A non-negative amount in cost-per-mille, with a fixed 10⁻⁴ scale.
///
/// This is the one money type behind [`Floor`](crate::Floor) and
/// [`Price`](crate::Price). [`Cpm::new`] is the only place where a caller's
/// `f64` becomes money: the amount is converted to the fixed scale immediately
/// and never reaches the wire model or the writer. A caller that already holds
/// a `Cpm` passes it to [`Floor::with_amount`](crate::Floor::with_amount) or
/// [`Price::with_amount`](crate::Price::with_amount), and reads it back with
/// [`Floor::amount`](crate::Floor::amount) or
/// [`Price::amount`](crate::Price::amount).
///
/// `NaN` and negative values collapse to zero, positive infinity and amounts
/// above one million CPM clamp to the maximum, and the result is rounded half
/// up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Cpm(Money);

impl Cpm {
    /// Builds an amount from a CPM value.
    ///
    /// `1.50` is written as `1.5`, `2.0` as `2.0`, and `0.0001` as `0.0001`;
    /// trailing zeros beyond one fractional digit are trimmed.
    #[must_use]
    pub fn new(cpm: f64) -> Self {
        Self(Money::from_cpm(cpm))
    }

    /// Builds an amount from the fixed-scale representation, for the corpus.
    #[must_use]
    pub(crate) const fn from_scaled(scaled: i64) -> Self {
        Self(Money::from_scaled(scaled))
    }

    /// Returns the fixed-scale amount.
    #[must_use]
    pub(crate) const fn money(self) -> Money {
        self.0
    }

    /// Returns the scaled integer representation; used by the money tests.
    #[cfg(test)]
    #[must_use]
    pub(crate) const fn scaled(self) -> i64 {
        self.0.scaled()
    }
}

#[cfg(test)]
mod tests {
    use super::Cpm;

    #[test]
    fn cpm_is_converted_once_at_the_boundary() {
        assert_eq!(Cpm::new(1.5).scaled(), 15_000);
        assert_eq!(Cpm::new(2.0).scaled(), 20_000);
        assert_eq!(Cpm::new(0.0001).scaled(), 1);
    }

    #[test]
    fn invalid_cpm_does_not_panic() {
        assert_eq!(Cpm::new(f64::NAN).scaled(), 0);
        assert_eq!(Cpm::new(-2.0).scaled(), 0);
        assert_eq!(Cpm::new(f64::NEG_INFINITY).scaled(), 0);
    }

    #[test]
    fn amounts_above_the_cap_clamp() {
        assert_eq!(Cpm::new(f64::MAX).scaled(), 10_000_000_000);
        assert_eq!(Cpm::new(f64::INFINITY).scaled(), 10_000_000_000);
    }
}

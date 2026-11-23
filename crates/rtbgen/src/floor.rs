use crate::cpm::Cpm;
use crate::currency::Currency;
use crate::money::Money;

/// A `bidfloor` with its currency.
///
/// The floor is a knob: [`crate::RequestBuilder::floor`] writes it onto every
/// impression of the request, whatever the profile chose on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Floor {
    cpm: Cpm,
    currency: Currency,
}

impl Floor {
    /// Builds a floor from a CPM amount and its currency.
    ///
    /// The amount goes through [`Cpm::new`], the shared parse point: `NaN`
    /// and negative values become `0`, positive infinity and amounts above one
    /// million CPM clamp to the maximum, and the result is rounded half up. No
    /// float reaches the wire model.
    #[must_use]
    pub fn cpm(cpm: f64, currency: Currency) -> Self {
        Self::with_amount(Cpm::new(cpm), currency)
    }

    /// Builds a floor from an amount that is already typed.
    ///
    /// [`Floor::cpm`] delegates here, so a caller that holds a [`Cpm`] never
    /// passes through a float.
    #[must_use]
    pub const fn with_amount(amount: Cpm, currency: Currency) -> Self {
        Self { cpm: amount, currency }
    }

    /// Builds a floor from the fixed-scale representation, for the corpus.
    #[must_use]
    pub(crate) const fn from_scaled(scaled: i64, currency: Currency) -> Self {
        Self { cpm: Cpm::from_scaled(scaled), currency }
    }

    /// Returns the amount; round-trips with [`Floor::with_amount`].
    #[must_use]
    pub const fn amount(self) -> Cpm {
        self.cpm
    }

    /// Returns the fixed-scale amount.
    #[must_use]
    pub(crate) const fn money(self) -> Money {
        self.cpm.money()
    }

    /// Returns the currency.
    #[must_use]
    pub(crate) const fn currency(self) -> Currency {
        self.currency
    }
}

#[cfg(test)]
mod tests {
    use super::Floor;
    use crate::cpm::Cpm;
    use crate::currency::Currency;

    #[test]
    fn cpm_is_converted_once_at_the_boundary() {
        let floor = Floor::cpm(1.5, Currency::USD);

        assert_eq!(floor.money().scaled(), 15_000);
        assert_eq!(floor.currency(), Currency::USD);
    }

    #[test]
    fn invalid_cpm_does_not_panic() {
        assert_eq!(Floor::cpm(f64::NAN, Currency::EUR).money().scaled(), 0);
        assert_eq!(Floor::cpm(-2.0, Currency::EUR).money().scaled(), 0);
    }

    #[test]
    fn the_amount_round_trips_through_cpm() {
        let cpm = Cpm::new(1.5);
        let floor = Floor::with_amount(cpm, Currency::USD);

        assert_eq!(floor.amount(), cpm);
        assert_eq!(floor.amount(), Floor::cpm(1.5, Currency::EUR).amount());
    }

    #[test]
    fn zero_is_a_real_floor() {
        let floor = Floor::cpm(0.0, Currency::GBP);

        assert_eq!(floor.money().scaled(), 0);
        assert_eq!(floor.currency(), Currency::GBP);
    }
}

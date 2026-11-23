use core::fmt;

#[cfg(feature = "alloc")]
use alloc::string::String;

use crate::code::Nbr;
use crate::degrade::{DegradeRate, ResponseMutation};
use crate::floor::Floor;
use crate::generate::{self, GeneratedResponse, ResponseConfig};
use crate::price::Price;
use crate::profile::Profile;
use crate::request::Request;
use crate::response_count::{BidsPerSeat, SeatCount};
use crate::response_profile::ResponseProfile;
use crate::rng::RngEntropy;
use crate::seed::Seed;
use crate::version::SpecVersion;
use crate::wire::ResponseModel;

/// The error returned when a response profile cannot answer a request.
///
/// The check happens in [`Request::respond`] and [`pair`], so a
/// [`ResponseBuilder`] only exists for a compatible pair and its `build()` stays
/// infallible.
#[derive(Debug, Clone, Copy)]
pub struct IncompatibleResponse {
    profile: ResponseProfile,
    reason: &'static str,
}

impl IncompatibleResponse {
    pub(crate) const fn new(profile: ResponseProfile, reason: &'static str) -> Self {
        Self { profile, reason }
    }

    /// Returns the response profile that was requested.
    #[must_use]
    pub const fn profile(self) -> ResponseProfile {
        self.profile
    }

    /// Returns the sentence that says why the profile does not fit the request.
    #[must_use]
    pub const fn reason(self) -> &'static str {
        self.reason
    }
}

impl fmt::Display for IncompatibleResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cannot build a `{}` response: {}", self.profile, self.reason)
    }
}

impl core::error::Error for IncompatibleResponse {}

/// The error returned when a price knob would bid below a floor.
///
/// A response knob widens the request, it never contradicts it: a bid below the
/// floor of an impression the profile can bid on is one the exchange must
/// reject. That defect stays reachable through [`ResponseBuilder::degrade`]
/// only, never through [`ResponseBuilder::price`].
#[derive(Debug, Clone, Copy)]
pub struct PriceBelowFloor {
    price: Price,
    floor: Floor,
}

impl PriceBelowFloor {
    pub(crate) const fn new(price: Price, floor: Floor) -> Self {
        Self { price, floor }
    }

    /// Returns the price the caller asked for.
    #[must_use]
    pub const fn price(self) -> Price {
        self.price
    }

    /// Returns the smallest floor the response would have to respect.
    #[must_use]
    pub const fn floor(self) -> Floor {
        self.floor
    }
}

impl fmt::Display for PriceBelowFloor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let price = self.price.money();
        let floor = self.floor.amount().money();

        write!(f, "price {price} is below the {floor} {} floor", self.floor.currency())
    }
}

impl core::error::Error for PriceBelowFloor {}

/// A generated `OpenRTB` bid response.
///
/// Build it with [`Request::respond`] or [`pair`]; the response is always a
/// function of a request, so its id, impression ids, deal ids, currency and
/// media type are consistent with the request by construction. The writer is
/// pure, so the same request, response profile and seeds produce the same
/// bytes.
#[derive(Clone, Copy, Debug)]
pub struct Response {
    request_profile: Profile,
    profile: ResponseProfile,
    seed: Seed,
    spec: SpecVersion,
    model: ResponseModel,
    mutation: Option<ResponseMutation>,
}

impl Response {
    pub(crate) const fn from_generated(
        request: &Request,
        profile: ResponseProfile,
        seed: Seed,
        generated: &GeneratedResponse,
    ) -> Self {
        Self {
            request_profile: request.profile(),
            profile,
            seed,
            spec: request.spec(),
            model: *generated.model(),
            mutation: generated.mutation(),
        }
    }

    /// Returns the request profile the response answers.
    #[must_use]
    pub const fn request_profile(&self) -> Profile {
        self.request_profile
    }

    /// Returns the response profile.
    #[must_use]
    pub const fn profile(&self) -> ResponseProfile {
        self.profile
    }

    /// Returns the seed the response was built with.
    #[must_use]
    pub const fn seed(&self) -> Seed {
        self.seed
    }

    /// Returns the `OpenRTB` revision the response is written for.
    ///
    /// The revision is inherited from the request, so a pair cannot disagree
    /// about the spec version.
    #[must_use]
    pub const fn spec(&self) -> SpecVersion {
        self.spec
    }

    /// Returns the deliberate violation the response carries, if any.
    #[must_use]
    pub const fn mutation(&self) -> Option<ResponseMutation> {
        self.mutation
    }

    /// Writes the response as compact JSON into `sink`.
    ///
    /// The writer never allocates and never pretty-prints. Key order is fixed.
    ///
    /// # Errors
    ///
    /// Returns the sink's error. A sink that fails mid-object leaves a partial
    /// document; the writer does not buffer or roll back.
    pub fn write_json(&self, sink: &mut impl fmt::Write) -> fmt::Result {
        crate::write::response(sink, &self.model, self.spec)
    }

    /// Returns the response as a compact JSON string.
    ///
    /// This is the only allocating path; it is available with the default
    /// `alloc` feature. Writing into a `String` cannot fail.
    #[cfg(feature = "alloc")]
    #[must_use]
    pub fn to_json_string(self) -> String {
        let mut out = String::new();
        if self.write_json(&mut out).is_err() {
            out.clear();
        }
        out
    }
}

/// The typed builder of a generated bid response.
///
/// A builder is created by [`Request::respond`], never directly: that is how
/// the response stays consistent with the request it answers. Every knob widens
/// the response instead of contradicting the request; a knob that could
/// contradict it, [`price`](Self::price), is fallible. [`build`](Self::build)
/// itself is infallible.
#[derive(Clone, Copy, Debug)]
pub struct ResponseBuilder {
    request: Request,
    seed: Seed,
    config: ResponseConfig,
}

impl ResponseBuilder {
    pub(crate) const fn new(request: &Request, seed: Seed, profile: ResponseProfile) -> Self {
        Self {
            request: *request,
            seed,
            config: ResponseConfig::new(profile, request.spec(), request.deprecated_fields()),
        }
    }

    /// Sets the upper bound on the number of seats.
    ///
    /// The response never emits an empty seat, so fewer bids than the requested
    /// seat count produce fewer seats.
    #[must_use]
    pub const fn seats(mut self, seats: SeatCount) -> Self {
        self.config = self.config.seats(seats);
        self
    }

    /// Sets the upper bound on the number of bids in one seat.
    ///
    /// The response as a whole never carries more bids than the request has
    /// impressions; the excess is clipped deterministically.
    #[must_use]
    pub const fn bids_per_seat(mut self, bids: BidsPerSeat) -> Self {
        self.config = self.config.bids_per_seat(bids);
        self
    }

    /// Sets the price of every bid.
    ///
    /// Without this knob the price is derived from the impression or deal floor
    /// and is always at or above it. The price is expressed in the response
    /// currency, which is the first code of the request's `cur`.
    ///
    /// # Errors
    ///
    /// Returns [`PriceBelowFloor`] when `price` is below the floor of an
    /// impression the profile can bid on. A below-floor bid is not a knob
    /// override; use [`degrade`](Self::degrade) for a deliberate violation.
    pub fn price(self, price: Price) -> Result<Self, PriceBelowFloor> {
        if let Some(floor) = generate::required_floor(self.request.model(), self.config.profile())
            && price.amount() < floor.amount()
        {
            return Err(PriceBelowFloor::new(price, floor));
        }

        Ok(Self { config: self.config.price(price), ..self })
    }

    /// Sets the `nbr` reason of a [`ResponseProfile::NoBid`] response.
    ///
    /// Without this knob the seed draws one of [`Nbr::ALL`]. The knob applies
    /// only to `NoBid`; a response that carries bids never writes `nbr`.
    #[must_use]
    pub const fn no_bid_reason(mut self, reason: Nbr) -> Self {
        self.config = self.config.no_bid_reason(reason);
        self
    }

    /// Sets the share of responses that carry one deliberate violation.
    ///
    /// The mutation is drawn from the response entropy stream, so a request
    /// seed plus a rate reproduces the exact same defect.
    #[must_use]
    pub const fn degrade(mut self, degrade: DegradeRate) -> Self {
        self.config = self.config.degrade(degrade);
        self
    }

    /// Builds the response.
    #[must_use]
    pub fn build(self) -> Response {
        let mut entropy = RngEntropy::from_seed(self.seed.response());
        let generated = generate::build_response(
            self.request.model(),
            self.request.spec(),
            self.config,
            &mut entropy,
        );

        Response::from_generated(&self.request, self.config.profile(), self.seed, &generated)
    }
}

/// Generates a request and its response from one seed.
///
/// The request and the response share the seed but not the entropy stream: the
/// response stream is derived from the seed, so the request bytes are exactly
/// the bytes [`Request::builder`](crate::Request::builder) would produce.
///
/// # Errors
///
/// Returns [`IncompatibleResponse`] when the response profile cannot answer the
/// generated request, for example `VideoBid` on a banner-only profile or
/// `DealBid` on a request without a private marketplace.
#[expect(
    clippy::large_stack_frames,
    reason = "the request and response are fixed-capacity, allocation-free models"
)]
pub fn pair(
    request_profile: Profile,
    response_profile: ResponseProfile,
    seed: Seed,
) -> Result<(Request, Response), IncompatibleResponse> {
    let request = Request::builder(request_profile).seed(seed).build();
    let response = request.respond(response_profile, seed)?.build();

    Ok((request, response))
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "in tests a panic = a failed test")]
mod tests {
    extern crate std;

    use std::string::ToString;

    use super::pair;
    use crate::profile::Profile;
    use crate::response_profile::ResponseProfile;
    use crate::seed::Seed;

    #[test]
    fn a_pair_shares_the_request_id() {
        let (request, response) =
            pair(Profile::SiteDisplay, ResponseProfile::BannerBid, Seed::new(1))
                .expect("a banner bid answers a banner request");
        let request_json: serde_json::Value =
            serde_json::from_str(&request.to_json_string()).expect("valid request JSON");
        let response_json: serde_json::Value =
            serde_json::from_str(&response.to_json_string()).expect("valid response JSON");

        assert_eq!(request_json.pointer("/id"), response_json.pointer("/id"));
    }

    #[test]
    fn an_incompatible_profile_is_an_error() {
        let request = crate::Request::builder(Profile::SiteDisplay).build();
        let error = request.respond(ResponseProfile::VideoBid, Seed::new(1)).err();

        assert!(error.is_some());
        assert_eq!(
            error.map(super::IncompatibleResponse::profile),
            Some(ResponseProfile::VideoBid)
        );
    }

    #[test]
    fn a_no_bid_answers_every_request() {
        let request = crate::Request::builder(Profile::Sparse).build();
        let response =
            request.respond(ResponseProfile::NoBid, Seed::new(1)).expect("no-bid fits").build();

        assert!(response.to_json_string().contains("\"nbr\":"));
    }

    #[test]
    fn a_price_below_the_floor_is_rejected() {
        let request = crate::Request::builder(Profile::SiteDisplay)
            .seed(Seed::new(0))
            .floor(crate::Floor::cpm(1.5, crate::Currency::USD))
            .build();
        let builder =
            request.respond(ResponseProfile::BannerBid, Seed::new(0)).expect("a banner bid fits");
        let error = builder.price(crate::Price::cpm(1.0)).expect_err("1.0 is below the floor");

        assert_eq!(error.price().amount(), crate::Cpm::new(1.0));
        assert_eq!(error.floor().amount(), crate::Cpm::new(1.5));
        assert_eq!(error.floor().currency(), crate::Currency::USD);
        assert!(error.to_string().contains("below the 1.5 USD floor"));
    }

    #[test]
    fn a_price_equal_to_the_floor_is_accepted() {
        let request = crate::Request::builder(Profile::SiteDisplay)
            .seed(Seed::new(0))
            .floor(crate::Floor::cpm(1.5, crate::Currency::USD))
            .build();
        let builder =
            request.respond(ResponseProfile::BannerBid, Seed::new(0)).expect("a banner bid fits");

        let _accepted =
            builder.price(crate::Price::cpm(1.5)).expect("the floor itself is accepted");
    }

    #[test]
    fn a_deal_floor_above_the_impression_floor_is_the_required_floor() {
        let request = crate::Request::builder(Profile::PmpDeals)
            .seed(Seed::new(0))
            .deals(crate::Deals::new(1))
            .floor(crate::Floor::cpm(0.1, crate::Currency::USD))
            .build();
        let builder =
            request.respond(ResponseProfile::DealBid, Seed::new(0)).expect("a deal bid fits");
        let error = builder.price(crate::Price::cpm(0.15)).expect_err("the deal floor is higher");

        assert_eq!(error.floor().amount(), crate::Cpm::new(0.2));
    }

    #[test]
    fn a_no_bid_has_no_price_constraint() {
        let request = crate::Request::builder(Profile::Sparse)
            .seed(Seed::new(0))
            .floor(crate::Floor::cpm(1.5, crate::Currency::EUR))
            .build();
        let builder = request.respond(ResponseProfile::NoBid, Seed::new(0)).expect("no-bid fits");

        let _accepted =
            builder.price(crate::Price::cpm(0.0)).expect("a no-bid has no price to compare");
    }
}

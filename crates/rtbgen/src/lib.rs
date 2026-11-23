//! Deterministic `OpenRTB` 2.5/2.6 bid request generator for tests, fuzzing and
//! load runs.
//!
//! The crate generates wire JSON, not types, so it works with every `OpenRTB`
//! parser: one seed plus one configuration produces byte-identical output.
//!
//! ```rust
//! use rtbgen::{Currency, Deals, Floor, ImpressionCount, Profile, Request, Seed};
//!
//! let req = Request::builder(Profile::AppRewarded)
//!     .seed(Seed::new(42))
//!     .impressions_exact(ImpressionCount::new(2))
//!     .deals(Deals::new(3))
//!     .floor(Floor::cpm(1.50, Currency::USD))
//!     .build();
//!
//! let json: String = req.to_json_string();
//! assert!(json.starts_with('{'), "a request is a JSON object");
//! ```
//!
//! ## Which call do I need?
//!
//! | You want | Do this |
//! |---|---|
//! | A valid request for a test | [`Request::builder`] with the matching [`Profile`] |
//! | A GDPR or COPPA request | add `.privacy(Privacy::Gdpr { consent: Consent::Granted })` |
//! | A request that violates the spec | add `.degrade(DegradeRate::percent(5))` |
//! | An `OpenRTB` 2.5 request | add `.spec(SpecVersion::V25)`; 2.6 is the default |
//! | Extra impressions, a marketplace or a floor | [`ImpressionCount`], [`Deals`], [`Floor`] |
//! | An exact bug reproduction | keep the [`Seed`] in the test, not the JSON |
//! | A deprecated field a legacy parser still reads | add `.deprecated_fields(DeprecatedFields::Include)`; the default writes its replacement |
//! | Profiles as data | [`Profile::from_name`] and [`Profile::ALL`] |
//! | Fixtures without the API | the `rtbgen` command-line interface |
//! | Fuzzing where every byte matters | the `arbitrary` feature: `Request: arbitrary::Arbitrary` |
//! | Property tests that shrink | the `proptest` feature: `rtbgen::proptest::request()` |
//! | Serializing through `serde` | the `serde` feature: `serde_json::to_string(&request)` |
//! | Your own deterministic source | [`Request::from_entropy`] and the [`Entropy`] trait |
//! | A bid response for the request | [`Request::respond`] with a [`ResponseProfile`] |
//! | A request and a response from one seed | [`pair`] |
//!
//! Both 2.x revisions share one wire model: [`SpecVersion::V25`] drops the
//! fields the 2.6 revision added, and [`SpecVersion::V26`] is the default.
//! Fields a revision deprecated are omitted by default and replaced by the
//! revision's own field: 2.6 video impressions carry `imp.video.plcmt`, not the
//! deprecated `imp.video.placement`. [`DeprecatedFields::Include`] adds the
//! deprecated field back for a parser that still reads it.
//! `OpenRTB` 3.0 is a different object model and is planned for a future version
//! of this project; it will not change 2.x output.
//!
//! ## Malformed requests
//!
//! [`DegradeRate`] gives a request exactly one deliberate `OpenRTB` violation,
//! so a parser test can exercise its failure path with a realistic document:
//!
//! ```rust
//! use rtbgen::{DegradeRate, Profile, Request, Seed};
//!
//! let req = Request::builder(Profile::SiteVideo)
//!     .seed(Seed::new(7))
//!     .degrade(DegradeRate::percent(5))
//!     .build();
//!
//! let json: String = req.to_json_string();
//! assert!(serde_json::from_str::<serde_json::Value>(&json).is_ok(), "still JSON");
//! if let Some(mutation) = req.mutation() {
//!     assert!(!mutation.name().is_empty());
//! }
//! ```
//!
//! `percent(0)` is byte-identical to not calling the knob; `percent(100)`
//! always mutates. [`Mutation::ALL`] is the closed set and
//! [`Request::mutation`] names the defect a request carries.
//!
//! ## Bid responses
//!
//! A response is a function of a request, not a standalone document: the id,
//! impression ids, deal ids, advertised currency and media type are copied from
//! the request, so a response cannot name an impression the request does not
//! contain.
//!
//! ```rust
//! use rtbgen::{Profile, Request, ResponseProfile, Seed};
//!
//! let request = Request::builder(Profile::PmpDeals).seed(Seed::new(42)).build();
//! let response = request
//!     .respond(ResponseProfile::DealBid, Seed::new(42))
//!     .expect("a deal bid answers a deal request")
//!     .build();
//!
//! let json: String = response.to_json_string();
//! assert!(json.contains("\"dealid\":"));
//! ```
//!
//! [`pair`] builds both from one seed. The response has its own entropy stream
//! derived from the seed, so adding a response does not change the request
//! bytes. [`ResponseProfile::NoBid`] fits every request; the other profiles
//! return [`IncompatibleResponse`] when the request cannot carry them, for
//! example `VideoBid` on a banner-only request.
//!
//! ## Privacy
//!
//! `regs`, `user.consent`, `regs.gpp` and the request location are one
//! [`Privacy`] scenario, so a request cannot claim `gdpr=1` from the USA or
//! send a GPP string that differs from its TC string. The profiles that draw a
//! body draw the scenario from the seed; `Sparse` and `Maximal` use a fixed
//! shape. `.privacy()` replaces it on any profile: [`Privacy::Gdpr`] emits a
//! syntactically valid TCF v2.2 TC string, [`Privacy::Coppa`] drops identifiers
//! and precise geolocation, and [`Privacy::GdprWithoutConsent`] is the
//! no-consent case a bidder must handle. [`Privacy::ALL`], [`Privacy::name`] and
//! [`Privacy::from_name`] are the stable names used by the CLI and the corpus.
//!
//! ## Features
//!
//! | Feature | Adds | Default |
//! |---|---|---|
//! | `alloc` | `Request::to_json_string()` | yes |
//! | `arbitrary` | `arbitrary::Arbitrary` for [`Request`] | no |
//! | `proptest` | `rtbgen::proptest::request()` | no |
//! | `serde` | `serde::Serialize` for [`Request`] and [`Response`] (for `serde_json`) | no |
//!
//! No feature changes the bytes of an existing `(spec, profile, seed, knobs)`
//! tuple: the adapters only choose values, the writer is always the same.
//! The `serde` adapter embeds the writer's JSON as a raw value, so it is
//! meaningful only with `serde_json`; another serializer sees the raw-value
//! marker instead of the request object.
//!
//! The core is `no_std` and has no unconditional runtime dependencies.

#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

#[cfg(feature = "alloc")]
extern crate alloc;

#[cfg(feature = "arbitrary")]
mod arbitrary_support;
mod builder;
#[expect(
    clippy::redundant_pub_crate,
    reason = "the module is crate-private; `pub` would trip `unreachable_pub`"
)]
mod code;
pub mod corpus;
mod cpm;
mod currency;
mod deals;
mod degrade;
mod deprecated;
#[expect(
    clippy::redundant_pub_crate,
    reason = "the module is crate-private; `pub` would trip `unreachable_pub`"
)]
mod flag;
mod floor;
#[expect(
    clippy::redundant_pub_crate,
    reason = "the module is crate-private; `pub` would trip `unreachable_pub`"
)]
mod generate;
#[expect(
    clippy::redundant_pub_crate,
    reason = "the module is crate-private; `pub` would trip `unreachable_pub`"
)]
mod ids;
mod impressions;
#[expect(
    clippy::redundant_pub_crate,
    reason = "the module is crate-private; `pub` would trip `unreachable_pub`"
)]
mod money;
mod price;
#[expect(
    clippy::redundant_pub_crate,
    reason = "the module is crate-private; `pub` would trip `unreachable_pub`"
)]
mod privacy;
mod profile;
#[cfg(feature = "proptest")]
pub mod proptest;
#[expect(
    clippy::redundant_pub_crate,
    reason = "the module is crate-private; `pub` would trip `unreachable_pub`"
)]
mod raw;
mod request;
mod response;
mod response_count;
mod response_profile;
#[expect(
    clippy::redundant_pub_crate,
    reason = "the module is crate-private; `pub` would trip `unreachable_pub`"
)]
mod rng;
mod seed;
#[cfg(feature = "serde")]
mod serde_support;
mod version;
#[expect(
    clippy::redundant_pub_crate,
    reason = "the module is crate-private; `pub` would trip `unreachable_pub`"
)]
mod wire;
#[expect(
    clippy::redundant_pub_crate,
    reason = "the module is crate-private; `pub` would trip `unreachable_pub`"
)]
mod write;

pub use builder::RequestBuilder;
pub use code::{Nbr, UnknownNbr};
pub use cpm::Cpm;
pub use currency::{Currency, UnknownCurrency};
pub use deals::Deals;
pub use degrade::{DegradeRate, Mutation, ResponseMutation};
pub use deprecated::{DeprecatedFields, UnknownDeprecatedFields};
pub use floor::Floor;
pub use impressions::ImpressionCount;
pub use price::Price;
pub use privacy::{Consent, Privacy, UnknownPrivacy};
pub use profile::{Profile, UnknownProfile};
pub use request::Request;
pub use response::{IncompatibleResponse, PriceBelowFloor, Response, ResponseBuilder, pair};
pub use response_count::{BidsPerSeat, SeatCount};
pub use response_profile::{ResponseProfile, UnknownResponseProfile};
pub use rng::{BytesEntropy, Entropy, RngEntropy, Share, Span};
pub use seed::Seed;
pub use version::{SpecVersion, UnknownSpecVersion};

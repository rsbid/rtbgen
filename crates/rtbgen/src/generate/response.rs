//! The response generation core.
//!
//! A response is a function of the request: the id, impression ids, deal ids,
//! currencies, media type and dimensions are copied from the request model, not
//! drawn independently. The seed only chooses the values the request leaves
//! open, and the response entropy stream is derived from the request seed so
//! adding responses never shifts a request byte.

use crate::code::{
    ApiFramework, CreativeAttribute, MType, Nbr, Protocol, QagMediaRating, SlotInPod,
};
use crate::currency::Currency;
use crate::degrade::{self, DegradeRate, ResponseMutation};
use crate::ids::{BidId, BidResponseId, SeatId};
use crate::money::Money;
use crate::price::Price;
use crate::response_count::{BidsPerSeat, SeatCount};
use crate::response_profile::ResponseProfile;
use crate::rng::Entropy;
use crate::version::SpecVersion;
use crate::wire::{
    Adm, Bid, Deal, Imp, RequestModel, ResponseModel, VastMedia, WireCurrency, WireId, WireNumber,
};

const ADM_BANNER: &str = r#"<div data-rtbgen="banner"><a href="https://creative.example/click"><img src="https://creative.example/banner.png" alt=""></a></div>"#;

/// The creative length used when the impression names no duration window.
const DEFAULT_DURATION: u32 = 15;

/// An image creative, the answer to the `img` asset of
/// [`DEFAULT_NATIVE_REQUEST`](super::data::DEFAULT_NATIVE_REQUEST).
const ADM_NATIVE_IMAGE: &str = r#"{"native":{"ver":"1.2","assets":[{"id":1,"title":{"text":"Example"}},{"id":2,"img":{"type":3,"url":"https://creative.example/image.png","w":300,"h":250}}],"link":{"url":"https://creative.example/click"},"imptrackers":["https://creative.example/imp"]}}"#;
/// A data creative, the answer to the `data` asset of
/// [`NATIVE_DATA_REQUEST`](super::data::NATIVE_DATA_REQUEST).
const ADM_NATIVE_DATA: &str = r#"{"native":{"ver":"1.2","assets":[{"id":1,"title":{"text":"Example"}},{"id":2,"data":{"type":2,"value":"Example value"}}],"link":{"url":"https://creative.example/click"},"imptrackers":["https://creative.example/imp"]}}"#;
/// The answer to a native request this crate does not know: the title asset
/// only, which no known request marks as absent.
const ADM_NATIVE_TITLE: &str = r#"{"native":{"ver":"1.2","assets":[{"id":1,"title":{"text":"Example"}}],"link":{"url":"https://creative.example/click"},"imptrackers":["https://creative.example/imp"]}}"#;

/// The resolved response builder configuration.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ResponseConfig {
    profile: ResponseProfile,
    seats: Option<SeatCount>,
    bids_per_seat: Option<BidsPerSeat>,
    price: Option<Price>,
    nbr: Option<Nbr>,
    degrade: DegradeRate,
}

impl ResponseConfig {
    pub(crate) const fn new(profile: ResponseProfile) -> Self {
        Self {
            profile,
            seats: None,
            bids_per_seat: None,
            price: None,
            nbr: None,
            degrade: DegradeRate::OFF,
        }
    }

    pub(crate) const fn seats(mut self, seats: SeatCount) -> Self {
        self.seats = Some(seats);
        self
    }

    pub(crate) const fn bids_per_seat(mut self, bids: BidsPerSeat) -> Self {
        self.bids_per_seat = Some(bids);
        self
    }

    pub(crate) const fn price(mut self, price: Price) -> Self {
        self.price = Some(price);
        self
    }

    pub(crate) const fn no_bid_reason(mut self, nbr: Nbr) -> Self {
        self.nbr = Some(nbr);
        self
    }

    pub(crate) const fn degrade(mut self, degrade: DegradeRate) -> Self {
        self.degrade = degrade;
        self
    }

    pub(crate) const fn profile(self) -> ResponseProfile {
        self.profile
    }
}

/// A generated response and the defect it carries.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GeneratedResponse {
    model: ResponseModel,
    mutation: Option<ResponseMutation>,
}

impl GeneratedResponse {
    pub(crate) const fn model(&self) -> &ResponseModel {
        &self.model
    }

    pub(crate) const fn mutation(&self) -> Option<ResponseMutation> {
        self.mutation
    }
}

/// Returns why `profile` cannot answer this request, or `None` when it can.
///
/// The check and the generator share [`fits`]: a profile is rejected exactly
/// when no impression of the request would carry a bid, so `respond()` cannot
/// admit a pair that the generator would turn into a no-bid response.
pub(crate) fn incompatible_reason(
    request: &RequestModel,
    profile: ResponseProfile,
) -> Option<&'static str> {
    if profile == ResponseProfile::NoBid {
        return None;
    }

    if profile == ResponseProfile::MultiSeat && request.impressions().count() < 2 {
        return Some("the request has fewer than two impressions");
    }

    if request.impressions().iter().any(|imp| fits(profile, imp)) {
        return None;
    }

    Some(requirement(profile))
}

/// The sentence that names what a profile needs from a request.
const fn requirement(profile: ResponseProfile) -> &'static str {
    match profile {
        ResponseProfile::BannerBid => "the request has no banner impression",
        ResponseProfile::VideoBid => "the request has no video impression",
        ResponseProfile::NativeBid => "the request has no native impression",
        ResponseProfile::DealBid => "the request has no private-marketplace deal",
        ResponseProfile::MultiSeat => "the request has fewer than two impressions",
        ResponseProfile::NoBid => "a no-bid response fits every request",
        ResponseProfile::MaximalResponse => "the request has no impression",
    }
}

/// Returns whether the profile can bid on `imp`.
///
/// A profile is a predicate over the request, so every profile decides here and
/// nowhere else: the compatibility check and the response body use one rule.
fn fits(profile: ResponseProfile, imp: &Imp) -> bool {
    match profile {
        ResponseProfile::BannerBid => imp.banner().is_some(),
        ResponseProfile::VideoBid => imp.video().is_some(),
        ResponseProfile::NativeBid => imp.native().is_some(),
        ResponseProfile::DealBid => has_deal(imp),
        ResponseProfile::MultiSeat | ResponseProfile::MaximalResponse => true,
        ResponseProfile::NoBid => false,
    }
}

fn has_deal(imp: &Imp) -> bool {
    imp.pmp().is_some_and(|pmp| pmp.deals().count() > 0)
}

/// Builds a response from the request and the resolved configuration.
pub(crate) fn build(
    request: &RequestModel,
    spec: SpecVersion,
    config: ResponseConfig,
    entropy: &mut impl Entropy,
) -> GeneratedResponse {
    let mut model = ResponseModel::default();
    model.set_id(request.id());

    if config.profile == ResponseProfile::NoBid {
        let reason =
            config.nbr.unwrap_or_else(|| entropy.pick(&Nbr::ALL).copied().unwrap_or(Nbr::UNKNOWN));
        model.set_nbr(Some(reason));
        let mutation = degrade::apply_response(&mut model, request, spec, config.degrade, entropy);
        return GeneratedResponse { model, mutation };
    }

    let mut candidates = [None; crate::wire::MAX_IMPRESSIONS];
    let mut count = 0_u8;
    for imp in request.impressions().iter() {
        if fits(config.profile, imp)
            && let Some(slot) = candidates.get_mut(usize::from(count))
        {
            *slot = Some(imp);
            count = count.saturating_add(1);
        }
    }

    if count == 0 {
        // `Request::respond` rejects this combination; a model built directly
        // still has to be total, so it degrades to a no-bid instead of panicking.
        model.set_nbr(Some(Nbr::INVALID_REQUEST));
        let mutation = degrade::apply_response(&mut model, request, spec, config.degrade, entropy);
        return GeneratedResponse { model, mutation };
    }

    let seats = u16::from(config.seats.unwrap_or_else(|| default_seats(config.profile)).count());
    let per_seat =
        u16::from(config.bids_per_seat.unwrap_or_else(|| default_bids(config.profile)).count());
    let total = seats.saturating_mul(per_seat).min(u16::from(count));
    let seats_used = u8::try_from(total.min(seats)).unwrap_or(u8::MAX);

    for index in 0..seats_used {
        model.seats_mut().push_seat(SeatId::new(u64::from(index).saturating_add(1)));
    }

    let currency = response_currency(request);
    model.set_cur(Some(WireCurrency::code(currency)));
    model.set_bidid(Some(BidResponseId::new(1)));

    let mut seat_index = 0_usize;
    for index in 0..u8::try_from(total).unwrap_or(u8::MAX) {
        let Some(imp) = candidates.get(usize::from(index)).and_then(|slot| *slot) else {
            continue;
        };
        let bid = build_bid(imp, config, index);
        model.seats_mut().push_bid(seat_index, &bid);

        seat_index = if seat_index.saturating_add(1) >= usize::from(seats_used) {
            0
        } else {
            seat_index.saturating_add(1)
        };
    }

    if config.profile == ResponseProfile::MaximalResponse {
        model.set_customdata(Some("custom-data"));
        model.set_ext(Some(crate::raw::RawJson::from_static(r#"{"k":1}"#)));
    }

    for seat in model.seats_mut().iter_mut() {
        if seat.bid_count() > 1 {
            seat.set_group(Some(crate::flag::Flag::Yes));
        }
    }

    let mutation = degrade::apply_response(&mut model, request, spec, config.degrade, entropy);

    GeneratedResponse { model, mutation }
}

const fn default_seats(profile: ResponseProfile) -> SeatCount {
    match profile {
        ResponseProfile::MultiSeat => SeatCount::new(2),
        ResponseProfile::BannerBid
        | ResponseProfile::VideoBid
        | ResponseProfile::NativeBid
        | ResponseProfile::DealBid
        | ResponseProfile::NoBid
        | ResponseProfile::MaximalResponse => SeatCount::new(1),
    }
}

const fn default_bids(profile: ResponseProfile) -> BidsPerSeat {
    match profile {
        ResponseProfile::MaximalResponse => BidsPerSeat::new(3),
        ResponseProfile::BannerBid
        | ResponseProfile::VideoBid
        | ResponseProfile::NativeBid
        | ResponseProfile::DealBid
        | ResponseProfile::MultiSeat
        | ResponseProfile::NoBid => BidsPerSeat::new(1),
    }
}

fn response_currency(request: &RequestModel) -> Currency {
    request.currencies().and_then(|codes| codes.first().copied()).unwrap_or(Currency::USD)
}

fn build_bid(imp: &Imp, config: ResponseConfig, index: u8) -> Bid {
    let maximals = config.profile == ResponseProfile::MaximalResponse;
    let media = if maximals { MediaKind::richest(imp) } else { MediaKind::of(imp) }
        .unwrap_or(MediaKind::Banner);
    let deal = imp.pmp().and_then(|pmp| pmp.deals().first());
    let price = config.price.map_or_else(|| derived_price(imp, deal), Price::money);
    let (w, h) = media.dimensions(imp);
    let duration = media.duration(imp);
    let cat: &'static [&'static str] = if maximals { &["IAB1"] } else { &[] };
    let attr: &'static [CreativeAttribute] =
        if maximals { &[CreativeAttribute::AUDIO_AUTOPLAY] } else { &[] };

    Bid {
        id: WireId::id(BidId::new(u64::from(index).saturating_add(1))),
        impid: imp.id(),
        price: Some(WireNumber::number(price)),
        nurl: Some("https://track.example/win?price=${AUCTION_PRICE}"),
        burl: maximals.then_some("https://track.example/bill?price=${AUCTION_PRICE}"),
        lurl: maximals.then_some("https://track.example/loss"),
        adm: Some(media.adm(imp, duration)),
        adid: Some("ad-1"),
        adomain: &["advertiser.example"],
        bundle: maximals.then_some("com.example.app"),
        iurl: maximals.then_some("https://creative.example/image.png"),
        cid: Some("campaign-1"),
        crid: Some("creative-1"),
        tactic: maximals.then_some("tactic-1"),
        cat,
        attr,
        api: maximals.then_some(ApiFramework::MRAID_2),
        protocol: media.protocol(),
        qagmediarating: maximals.then_some(QagMediaRating::ALL_AUDIENCES),
        language: Some("en"),
        dealid: deal.map(|deal| WireId::id(deal.id())),
        w,
        h,
        wratio: maximals.then_some(100),
        hratio: maximals.then_some(100),
        exp: maximals.then_some(3_600),
        dur: duration,
        mtype: Some(media.mtype()),
        slotinpod: maximals.then_some(SlotInPod::NOT_IN_POD),
        ext: maximals.then_some(crate::raw::RawJson::from_static(r#"{"k":1}"#)),
    }
}

/// Returns the shortest creative length the impression accepts.
///
/// `minduration` is the lower bound the exchange states, so a bid at that
/// length always fits. A window whose bounds disagree (a malformed request)
/// still yields a positive length: the bid must be total, and `degrade` is the
/// only way to make the request invalid.
fn shortest(minimum: Option<u32>, maximum: Option<u32>) -> u32 {
    let length = minimum.unwrap_or(DEFAULT_DURATION).max(1);

    maximum.map_or(length, |maximum| length.min(maximum.max(1)))
}

/// Returns the native `adm` that answers the impression's native request.
///
/// `imp.native.request` is a JSON document that names its assets, and a strict
/// validator rejects a bid that omits a required one. The response therefore
/// answers the request template it recognises instead of sending one fixed
/// creative; a request this crate did not generate gets the title-only adm.
fn native_adm(imp: &Imp) -> &'static str {
    match imp.native().map(crate::wire::Native::request) {
        Some(super::data::DEFAULT_NATIVE_REQUEST) => ADM_NATIVE_IMAGE,
        Some(super::data::NATIVE_DATA_REQUEST) => ADM_NATIVE_DATA,
        _ => ADM_NATIVE_TITLE,
    }
}

/// Derives a price at or above the impression/deal floor.
fn derived_price(imp: &Imp, deal: Option<&Deal>) -> Money {
    let floor = imp.bidfloor().unwrap_or(Money::from_scaled(0));
    let deal_floor = deal.and_then(Deal::bidfloor).unwrap_or(Money::from_scaled(0));
    floor.max(deal_floor).max(Money::from_scaled(1_000)).saturating_add(Money::from_scaled(500))
}

/// The media of one bid, and its request-derived fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MediaKind {
    Banner,
    Video,
    Audio,
    Native,
}

impl MediaKind {
    const fn of(imp: &Imp) -> Option<Self> {
        if imp.banner().is_some() {
            Some(Self::Banner)
        } else if imp.video().is_some() {
            Some(Self::Video)
        } else if imp.audio().is_some() {
            Some(Self::Audio)
        } else if imp.native().is_some() {
            Some(Self::Native)
        } else {
            None
        }
    }

    /// Picks the media that exercises the most bid fields.
    ///
    /// `MaximalResponse` prefers video because it is the only media that
    /// legitimately carries `protocol`, `dur` and a pixel size together.
    const fn richest(imp: &Imp) -> Option<Self> {
        if imp.video().is_some() { Some(Self::Video) } else { Self::of(imp) }
    }
    const fn mtype(self) -> MType {
        match self {
            Self::Banner => MType::BANNER,
            Self::Video => MType::VIDEO,
            Self::Audio => MType::AUDIO,
            Self::Native => MType::NATIVE,
        }
    }

    /// Returns the creative document, with the duration the bid will carry.
    ///
    /// A VAST stub states its `<Duration>`, so the stub is built around the
    /// same number `Bid.dur` gets: a creative that runs 30 seconds while its
    /// `adm` says 15 is a different ad.
    fn adm(self, imp: &Imp, duration: Option<u32>) -> Adm {
        match self {
            Self::Banner => Adm::Text(ADM_BANNER),
            Self::Video => Adm::Vast {
                media: VastMedia::Video,
                duration: duration.unwrap_or(DEFAULT_DURATION),
            },
            Self::Audio => Adm::Vast {
                media: VastMedia::Audio,
                duration: duration.unwrap_or(DEFAULT_DURATION),
            },
            Self::Native => Adm::Text(native_adm(imp)),
        }
    }

    /// Returns the protocol the `adm` declares.
    ///
    /// Every video format the request generator emits (`[VAST 2.0, VAST 3.0]`
    /// and `[VAST 3.0, VAST 4.0]`) offers VAST 3.0, and the stub is a VAST 3.0
    /// document, so the bid answers with code 3: a protocol outside
    /// `imp.video.protocols` would be an unrequested creative format.
    const fn protocol(self) -> Option<Protocol> {
        match self {
            Self::Video | Self::Audio => Some(Protocol::VAST_3_0),
            Self::Banner | Self::Native => None,
        }
    }

    /// Returns the creative length, inside the impression's duration window.
    ///
    /// `Bid.dur` below `imp.video.minduration` or above `maxduration` is a
    /// creative the exchange did not ask for, so the bid takes the shortest
    /// length the impression accepts and answers with that.
    fn duration(self, imp: &Imp) -> Option<u32> {
        match self {
            Self::Video => {
                imp.video().map(|video| shortest(video.minduration(), video.maxduration()))
            }
            Self::Audio => {
                imp.audio().map(|audio| shortest(audio.minduration(), audio.maxduration()))
            }
            Self::Banner | Self::Native => None,
        }
    }

    fn dimensions(self, imp: &Imp) -> (Option<i32>, Option<i32>) {
        match self {
            Self::Banner => (
                imp.banner().and_then(crate::wire::Banner::w),
                imp.banner().and_then(crate::wire::Banner::h),
            ),
            Self::Video => (
                imp.video().and_then(crate::wire::Video::w).and_then(|w| i32::try_from(w).ok()),
                imp.video().and_then(crate::wire::Video::h).and_then(|h| i32::try_from(h).ok()),
            ),
            Self::Audio | Self::Native => (None, None),
        }
    }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::expect_used, reason = "in tests a panic = a failed test")]

    extern crate std;

    use std::string::String;

    use serde_json::Value;

    use super::{GeneratedResponse, ResponseConfig, build};
    use crate::code::Nbr;
    use crate::response_profile::ResponseProfile;
    use crate::rng::BytesEntropy;
    use crate::version::SpecVersion;
    use crate::wire::{Imp, RequestModel};

    fn render(generated: &GeneratedResponse) -> String {
        let mut out = String::new();
        crate::write::response(&mut out, generated.model(), SpecVersion::V26)
            .expect("a String sink cannot fail");
        out
    }

    fn parse(generated: &GeneratedResponse) -> Value {
        serde_json::from_str(&render(generated)).expect("a response is valid JSON")
    }

    fn build_with(model: &RequestModel, profile: ResponseProfile) -> GeneratedResponse {
        let mut entropy = BytesEntropy::new(&[0_u8; 32]);
        build(model, SpecVersion::V26, ResponseConfig::new(profile), &mut entropy)
    }

    #[test]
    fn a_request_without_a_matching_impression_becomes_an_invalid_request_no_bid() {
        let generated = build_with(&RequestModel::default(), ResponseProfile::BannerBid);

        assert_eq!(generated.model().nbr(), Some(Nbr::INVALID_REQUEST));
        let json = parse(&generated);
        assert_eq!(json.pointer("/nbr").and_then(Value::as_u64), Some(2));
        assert!(json.get("seatbid").is_none());
    }

    #[test]
    fn an_audio_impression_gets_an_audio_bid() {
        let mut model = RequestModel::default();
        model.impressions_mut().push(&Imp::audio_only());
        let generated = build_with(&model, ResponseProfile::MaximalResponse);
        let json = parse(&generated);
        let bid = json.pointer("/seatbid/0/bid/0").expect("one bid");

        assert_eq!(bid.pointer("/mtype").and_then(Value::as_u64), Some(3));
        assert_eq!(bid.pointer("/dur").and_then(Value::as_u64), Some(5));
        assert_eq!(bid.pointer("/protocol").and_then(Value::as_u64), Some(3));
        let adm = bid.pointer("/adm").and_then(Value::as_str).expect("an adm");
        assert!(adm.contains("audio/mp4"), "{adm}");
        assert!(adm.contains("<Duration>00:00:05</Duration>"), "{adm}");
    }

    #[test]
    fn an_impression_without_media_falls_back_to_a_banner_bid() {
        let mut model = RequestModel::default();
        model.impressions_mut().push(&Imp::default());
        let generated = build_with(&model, ResponseProfile::MaximalResponse);
        let json = parse(&generated);
        let bid = json.pointer("/seatbid/0/bid/0").expect("one bid");

        assert_eq!(bid.pointer("/mtype").and_then(Value::as_u64), Some(1));
        assert!(bid.pointer("/protocol").is_none());
        assert!(bid.pointer("/dur").is_none());
    }
}

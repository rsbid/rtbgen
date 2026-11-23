//! The response generation core.
//!
//! A response is a function of the request: the id, impression ids, deal ids,
//! currencies, media type and dimensions are copied from the request model, not
//! drawn independently. The seed only chooses the values the request leaves
//! open, and the response entropy stream is derived from the request seed so
//! adding responses never shifts a request byte.

use crate::code::{
    ApiFramework, BlockedCreativeAttribute, CreativeAttribute, MType, Nbr, Protocol, QagMediaRating,
};
use crate::currency::Currency;
use crate::degrade::{self, DegradeRate, ResponseMutation};
use crate::deprecated::DeprecatedFields;
use crate::floor::Floor;
use crate::ids::{BidId, BidResponseId, SeatId};
use crate::money::Money;
use crate::price::Price;
use crate::response_count::{BidsPerSeat, SeatCount};
use crate::response_profile::ResponseProfile;
use crate::rng::Entropy;
use crate::version::SpecVersion;
use crate::wire::{
    Adm, Audio, Banner, Bid, Deal, Imp, Native, RequestModel, ResponseModel, VastMedia, Video,
    WireCurrency, WireId, WireNumber,
};

const ADM_BANNER_PNG: &str = r#"<div data-rtbgen="banner"><a href="https://creative.example/click"><img src="https://creative.example/banner.png" alt=""></a></div>"#;
const ADM_BANNER_JPEG: &str = r#"<div data-rtbgen="banner"><a href="https://creative.example/click"><img src="https://creative.example/banner.jpg" alt=""></a></div>"#;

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
    spec: SpecVersion,
    deprecated: DeprecatedFields,
    seats: Option<SeatCount>,
    bids_per_seat: Option<BidsPerSeat>,
    price: Option<Price>,
    nbr: Option<Nbr>,
    degrade: DegradeRate,
}

impl ResponseConfig {
    pub(crate) const fn new(
        profile: ResponseProfile,
        spec: SpecVersion,
        deprecated: DeprecatedFields,
    ) -> Self {
        Self {
            profile,
            spec,
            deprecated,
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
        let bid = build_bid(request, imp, config, index);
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

fn build_bid(request: &RequestModel, imp: &Imp, config: ResponseConfig, index: u8) -> Bid {
    let maximals = config.profile == ResponseProfile::MaximalResponse;
    let media = if maximals { MediaKind::richest(imp) } else { MediaKind::of(imp) }
        .unwrap_or(MediaKind::Banner);
    let deal = imp.pmp().and_then(|pmp| pmp.deals().first());
    let price = config.price.map_or_else(|| derived_price(imp, deal), Price::money);
    let (w, h) = media.dimensions(imp);
    let duration = media.duration(imp);
    let cat: &'static [&'static str] = if maximals { safe_cat(request.bcat()) } else { &[] };
    let attr: &'static [CreativeAttribute] = if maximals { media.attr(imp) } else { &[] };
    let (api, apis) = advertised_api(maximals.then(|| media.apis(imp)).flatten(), config);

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
        bundle: (maximals && request.app().is_some()).then_some("com.example.app"),
        iurl: maximals.then_some("https://creative.example/image.png"),
        cid: Some("campaign-1"),
        crid: Some("creative-1"),
        tactic: maximals.then_some("tactic-1"),
        cat,
        attr,
        apis,
        api,
        protocol: media.protocol(),
        qagmediarating: maximals.then_some(QagMediaRating::ALL_AUDIENCES),
        language: Some("en"),
        dealid: deal.map(|deal| WireId::id(deal.id())),
        w,
        h,
        wratio: None,
        hratio: None,
        exp: maximals.then_some(3_600),
        dur: duration,
        mtype: Some(media.mtype()),
        slotinpod: None,
        ext: maximals.then_some(crate::raw::RawJson::from_static(r#"{"k":1}"#)),
    }
}

/// Returns the largest floor the response must respect, in its own currency.
///
/// The floor covers the impressions the profile could bid on and the first
/// deal of each, which is the deal the generator attaches to a bid. `None`
/// means there is no bid to constrain: a no-bid response has no price.
pub(crate) fn required_floor(request: &RequestModel, profile: ResponseProfile) -> Option<Floor> {
    if profile == ResponseProfile::NoBid {
        return None;
    }

    let mut required = Money::from_scaled(0);
    let mut found = false;

    for imp in request.impressions().iter() {
        if !fits(profile, imp) {
            continue;
        }

        let deal_floor = imp
            .pmp()
            .and_then(|pmp| pmp.deals().first())
            .and_then(Deal::bidfloor)
            .unwrap_or(Money::from_scaled(0));
        let floor = imp.bidfloor().unwrap_or(Money::from_scaled(0)).max(deal_floor);
        required = required.max(floor);
        found = true;
    }

    found.then(|| Floor::from_scaled(required.scaled(), response_currency(request)))
}

/// Returns the first advertiser category the request does not block.
///
/// `MaximalResponse` exercises `Bid.cat`; picking a blocked category would make
/// the bid one the exchange must reject.
fn safe_cat(blocked: &[&str]) -> &'static [&'static str] {
    for choice in CAT_CHOICES {
        if let Some(cat) = choice.first()
            && !blocked.contains(cat)
        {
            return choice;
        }
    }
    &[]
}

/// The categories `MaximalResponse` chooses from, in preference order.
static CAT_CHOICES: [&[&str]; 5] = [&["IAB1"], &["IAB2"], &["IAB3"], &["IAB4"], &["IAB5"]];

/// The creative attributes `MaximalResponse` chooses from, per media.
///
/// The first entry that the impression's `battr` does not block wins. The lists
/// stay media-appropriate: a skip button for video, an expandable banner for
/// display, a user-initiated ad for audio.
static VIDEO_ATTRS: [&[CreativeAttribute]; 3] = [
    &[CreativeAttribute::SKIP_BUTTON],
    &[CreativeAttribute::AUDIO_ON_OFF_BUTTON],
    &[CreativeAttribute::IN_BANNER_VIDEO_AUTOPLAY],
];
static AUDIO_ATTRS: [&[CreativeAttribute]; 3] = [
    &[CreativeAttribute::AUDIO_AUTOPLAY],
    &[CreativeAttribute::AUDIO_USER_INITIATED],
    &[CreativeAttribute::AUDIO_ON_OFF_BUTTON],
];
static DISPLAY_ATTRS: [&[CreativeAttribute]; 3] = [
    &[CreativeAttribute::EXPANDABLE_AUTOMATIC],
    &[CreativeAttribute::RESPONSIVE],
    &[CreativeAttribute::TEXT_ONLY],
];

/// The one-element API lists the bid can advertise.
static APIS_VPAID_2: [ApiFramework; 1] = [ApiFramework::VPAID_2];
static APIS_MRAID_2: [ApiFramework; 1] = [ApiFramework::MRAID_2];

/// Chooses the API field the target revision writes.
///
/// 2.6 replaced the scalar `Bid.api` with `Bid.apis`; the default policy omits
/// the deprecated field, and `Include` writes both. 2.5 has no `apis`.
fn advertised_api(
    apis: Option<&'static [ApiFramework]>,
    config: ResponseConfig,
) -> (Option<ApiFramework>, &'static [ApiFramework]) {
    let Some(apis) = apis else {
        return (None, &[]);
    };
    let api = apis.first().copied();

    if !config.spec.is_v26() {
        return (api, &[]);
    }

    if config.deprecated == DeprecatedFields::Include { (api, apis) } else { (None, apis) }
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

/// Returns the banner `adm` whose image type the impression accepts.
///
/// `imp.banner.mimes` lists the supported content types; a PNG document on a
/// JPEG-only impression (the `Maximal` profile allows only `image/jpeg`) is a
/// creative the exchange must reject.
fn banner_adm(imp: &Imp) -> &'static str {
    let mimes = imp.banner().map_or(&[][..], Banner::mimes);

    if mimes.contains(&"image/png") { ADM_BANNER_PNG } else { ADM_BANNER_JPEG }
}

/// Returns the native `adm` that answers the impression's native request.
///
/// `imp.native.request` is a JSON document that names its assets, and a strict
/// validator rejects a bid that omits a required one. The response therefore
/// answers the request template it recognises instead of sending one fixed
/// creative; a request this crate did not generate gets the title-only adm.
fn native_adm(imp: &Imp) -> &'static str {
    match imp.native().map(Native::request) {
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
    /// A VAST or DAAST stub states its `<Duration>`, so the stub is built
    /// around the same number `Bid.dur` gets: a creative that runs 30 seconds
    /// while its `adm` says 15 is a different ad.
    fn adm(self, imp: &Imp, duration: Option<u32>) -> Adm {
        match self {
            Self::Banner => Adm::Text(banner_adm(imp)),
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
    /// document, so a video bid answers with code 3. Audio uses DAAST 1.0,
    /// which the audio impression advertises as `[DAAST 1.0, DAAST 1.0
    /// Wrapper]`. A protocol outside the impression's list would be an
    /// unrequested creative format.
    const fn protocol(self) -> Option<Protocol> {
        match self {
            Self::Video => Some(Protocol::VAST_3_0),
            Self::Audio => Some(Protocol::DAAST_1_0),
            Self::Banner | Self::Native => None,
        }
    }

    /// Returns a creative attribute the impression does not block.
    ///
    /// `battr` is a block list: a bid that carries a blocked attribute is a bid
    /// the exchange must reject, so the first unblocked media-appropriate
    /// attribute wins. If the impression blocks every candidate, the field is
    /// omitted rather than contradicted.
    fn attr(self, imp: &Imp) -> &'static [CreativeAttribute] {
        let blocked = self.battr(imp);

        for choice in self.attr_choices() {
            if let Some(attr) = choice.first()
                && !blocked.iter().any(|blocked| blocked.value() == attr.value())
            {
                return choice;
            }
        }

        &[]
    }

    /// Returns the block list of the media this bid answers.
    fn battr(self, imp: &Imp) -> &'static [BlockedCreativeAttribute] {
        match self {
            Self::Banner => imp.banner().map_or(&[], Banner::battr),
            Self::Video => imp.video().map_or(&[], Video::battr),
            Self::Audio => imp.audio().map_or(&[], Audio::battr),
            Self::Native => imp.native().map_or(&[], Native::battr),
        }
    }

    /// The candidate attributes, in preference order.
    const fn attr_choices(self) -> &'static [&'static [CreativeAttribute]] {
        match self {
            Self::Video => &VIDEO_ATTRS,
            Self::Audio => &AUDIO_ATTRS,
            Self::Banner | Self::Native => &DISPLAY_ATTRS,
        }
    }

    /// Returns the API framework this media can advertise, when the request
    /// offers it.
    ///
    /// A VAST creative is rendered by VPAID, an HTML banner by MRAID; native
    /// and audio markup have no matching framework, so the field is omitted.
    fn apis(self, imp: &Imp) -> Option<&'static [ApiFramework]> {
        match self {
            Self::Video => imp
                .video()
                .filter(|video| video.api().contains(&ApiFramework::VPAID_2))
                .map(|_| &APIS_VPAID_2[..]),
            Self::Banner => imp
                .banner()
                .filter(|banner| banner.api().contains(&ApiFramework::MRAID_2))
                .map(|_| &APIS_MRAID_2[..]),
            Self::Audio | Self::Native => None,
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
            Self::Banner => (imp.banner().and_then(Banner::w), imp.banner().and_then(Banner::h)),
            Self::Video => (
                imp.video().and_then(Video::w).and_then(|w| i32::try_from(w).ok()),
                imp.video().and_then(Video::h).and_then(|h| i32::try_from(h).ok()),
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
    use std::vec::Vec;

    use serde_json::Value;

    use super::{GeneratedResponse, ResponseConfig, build};
    use crate::code::Nbr;
    use crate::deprecated::DeprecatedFields;
    use crate::profile::Profile;
    use crate::response_profile::ResponseProfile;
    use crate::rng::BytesEntropy;
    use crate::seed::Seed;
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
        build_custom(model, profile, SpecVersion::V26, DeprecatedFields::Omit)
    }

    fn build_custom(
        model: &RequestModel,
        profile: ResponseProfile,
        spec: SpecVersion,
        deprecated: DeprecatedFields,
    ) -> GeneratedResponse {
        let mut entropy = BytesEntropy::new(&[0_u8; 32]);
        build(model, spec, ResponseConfig::new(profile, spec, deprecated), &mut entropy)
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
        assert_eq!(bid.pointer("/protocol").and_then(Value::as_u64), Some(9));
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

    fn assert_not_blocked(request: &Value, bid: &Value) {
        let impid = bid.pointer("/impid").and_then(Value::as_str).expect("impid");
        let imp = request
            .pointer("/imp")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find(|imp| imp.pointer("/id").and_then(Value::as_str) == Some(impid))
            .expect("the bid impression exists");

        let bcat: Vec<&str> = request
            .pointer("/bcat")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        for cat in bid
            .pointer("/cat")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            assert!(!bcat.contains(&cat), "cat {cat} is blocked by the request");
        }

        let media = match bid.pointer("/mtype").and_then(Value::as_u64) {
            Some(1) => "banner",
            Some(2) => "video",
            Some(3) => "audio",
            Some(4) => "native",
            _ => return,
        };
        let battr: Vec<u64> = imp
            .pointer(&std::format!("/{media}/battr"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_u64)
            .collect();
        for attr in bid
            .pointer("/attr")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_u64)
        {
            assert!(!battr.contains(&attr), "attr {attr} is blocked by {media}");
        }

        let offered: Vec<u64> = imp
            .pointer(&std::format!("/{media}/api"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_u64)
            .collect();
        for api in bid
            .pointer("/apis")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_u64)
        {
            assert!(offered.contains(&api), "apis {api} is not offered by {media}");
        }
    }

    fn assert_maximal_response(request: &Value, response: &Value, profile: Profile, seed: u64) {
        for seat in response.pointer("/seatbid").and_then(Value::as_array).into_iter().flatten() {
            assert!(seat.get("group").is_none(), "{profile} seed {seed} groups independent bids");

            for bid in seat.pointer("/bid").and_then(Value::as_array).into_iter().flatten() {
                assert_not_blocked(request, bid);

                let bundle_on_site = request.get("app").is_none() && bid.get("bundle").is_some();
                assert!(!bundle_on_site, "{profile} seed {seed} put a bundle on a site bid");

                assert!(bid.get("wratio").is_none(), "a fixed-size bid carries a ratio");
                assert!(bid.get("hratio").is_none(), "a fixed-size bid carries a ratio");
                assert!(bid.get("slotinpod").is_none(), "the request has no pod");
                assert!(bid.get("api").is_none(), "2.6 wrote the deprecated api");
            }
        }
    }

    #[test]
    fn the_maximal_response_never_contradicts_the_request() {
        for profile in
            [Profile::SiteDisplay, Profile::SiteVideo, Profile::SiteNative, Profile::Maximal]
        {
            for seed in 0_u64..8 {
                let request = crate::Request::builder(profile).seed(Seed::new(seed)).build();
                let request_json: Value =
                    serde_json::from_str(&request.to_json_string()).expect("valid request JSON");
                let generated = build_with(request.model(), ResponseProfile::MaximalResponse);
                let json = parse(&generated);

                assert_maximal_response(&request_json, &json, profile, seed);
            }
        }
    }

    #[test]
    fn the_deprecated_policy_reaches_the_bid_apis() {
        let request = crate::Request::builder(Profile::Maximal)
            .seed(Seed::new(0))
            .deprecated_fields(DeprecatedFields::Include)
            .build();
        let generated = build_custom(
            request.model(),
            ResponseProfile::MaximalResponse,
            SpecVersion::V26,
            DeprecatedFields::Include,
        );
        let json = parse(&generated);
        let bid = json.pointer("/seatbid/0/bid/0").expect("one bid");

        assert_eq!(bid.pointer("/api").and_then(Value::as_u64), Some(2));
        assert_eq!(bid.pointer("/apis/0").and_then(Value::as_u64), Some(2));
    }

    #[test]
    fn a_two_point_five_response_keeps_dur_and_the_scalar_api() {
        let request = crate::Request::builder(Profile::Maximal)
            .seed(Seed::new(0))
            .spec(SpecVersion::V25)
            .build();
        let generated = build_custom(
            request.model(),
            ResponseProfile::MaximalResponse,
            SpecVersion::V25,
            DeprecatedFields::Omit,
        );
        let mut out = String::new();
        crate::write::response(&mut out, generated.model(), SpecVersion::V25)
            .expect("a String sink cannot fail");
        let json: Value = serde_json::from_str(&out).expect("a response is valid JSON");
        let bid = json.pointer("/seatbid/0/bid/0").expect("one bid");

        assert!(bid.get("dur").is_some(), "2.5 lost dur");
        assert_eq!(bid.pointer("/api").and_then(Value::as_u64), Some(2));
        assert!(bid.get("apis").is_none(), "2.5 gained a 2.6 field");
        assert!(bid.get("mtype").is_none(), "2.5 gained a 2.6 field");
    }

    #[test]
    fn the_required_floor_follows_the_profile() {
        let request = crate::Request::builder(Profile::SiteDisplay)
            .seed(Seed::new(0))
            .floor(crate::Floor::cpm(1.5, crate::Currency::USD))
            .build();

        assert_eq!(
            super::required_floor(request.model(), ResponseProfile::BannerBid)
                .map(crate::Floor::amount),
            Some(crate::Cpm::new(1.5))
        );
        assert!(super::required_floor(request.model(), ResponseProfile::VideoBid).is_none());
        assert!(super::required_floor(request.model(), ResponseProfile::NoBid).is_none());
    }
}

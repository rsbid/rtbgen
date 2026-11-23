//! Bid response invariants: consistency with the request and response-only
//! fields.

#![expect(clippy::expect_used, reason = "in tests a panic = a failed test")]

use rtbgen::{
    BidsPerSeat, DegradeRate, Price, Profile, Request, ResponseProfile, SeatCount, Seed,
    SpecVersion,
};
use serde_json::Value;

fn request(profile: Profile, spec: SpecVersion, seed: u64) -> Request {
    Request::builder(profile).seed(Seed::new(seed)).spec(spec).build()
}

fn parse(request: &Request) -> Value {
    serde_json::from_str(&request.to_json_string()).expect("a request is valid JSON")
}

fn parse_response(response: &rtbgen::Response) -> Value {
    serde_json::from_str(&response.to_json_string()).expect("a response is valid JSON")
}

fn imp_ids(request: &Value) -> Vec<String> {
    request
        .pointer("/imp")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|imp| imp.pointer("/id").and_then(Value::as_str))
        .map(str::to_owned)
        .collect()
}

fn deal_ids(request: &Value) -> Vec<String> {
    request
        .pointer("/imp")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|imp| {
            imp.pointer("/pmp/deals")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|deal| deal.pointer("/id").and_then(Value::as_str))
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect()
}

fn media_types_of(imp: &Value) -> Vec<u64> {
    let mut types = Vec::new();
    if imp.get("banner").is_some() {
        types.push(1);
    }
    if imp.get("video").is_some() {
        types.push(2);
    }
    if imp.get("audio").is_some() {
        types.push(3);
    }
    if imp.get("native").is_some() {
        types.push(4);
    }
    types
}

fn imp_of<'value>(request: &'value Value, impid: &str) -> Option<&'value Value> {
    request
        .pointer("/imp")
        .and_then(Value::as_array)?
        .iter()
        .find(|imp| imp.pointer("/id").and_then(Value::as_str) == Some(impid))
}

fn bids(response: &Value) -> Vec<&Value> {
    response
        .pointer("/seatbid")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|seat| {
            seat.pointer("/bid").and_then(Value::as_array).into_iter().flatten().collect::<Vec<_>>()
        })
        .collect()
}

fn assert_consistent(request: &Value, response: &Value, spec: SpecVersion) {
    assert_eq!(response.pointer("/id"), request.pointer("/id"), "the response id differs");

    let imps = imp_ids(request);
    let deals = deal_ids(request);
    let mut bid_ids = Vec::new();
    let mut saw_bid = false;

    for bid in bids(response) {
        saw_bid = true;
        assert_bid(bid, request, &imps, &deals, &mut bid_ids, spec);
    }

    assert_response_shape(response, request, saw_bid);
}

#[expect(clippy::too_many_arguments, reason = "the helper binds the request invariants")]
fn assert_bid<'value>(
    bid: &'value Value,
    request: &Value,
    imps: &[String],
    deals: &[String],
    bid_ids: &mut Vec<&'value str>,
    spec: SpecVersion,
) {
    let impid = bid.pointer("/impid").and_then(Value::as_str).expect("bid.impid");
    assert!(imps.iter().any(|id| id == impid), "bid.impid {impid} is not in the request");

    if let Some(dealid) = bid.pointer("/dealid").and_then(Value::as_str) {
        assert!(deals.iter().any(|id| id == dealid), "bid.dealid {dealid} is not in the request");
    }

    let bid_id = bid.pointer("/id").and_then(Value::as_str).expect("bid.id");
    assert!(!bid_ids.contains(&bid_id), "duplicate bid.id {bid_id}");
    bid_ids.push(bid_id);

    let price = bid.pointer("/price").and_then(Value::as_f64).expect("a numeric price");
    assert!(price >= 0.0_f64, "a negative price");

    let floor = bid_floor(request, impid);
    assert!(price >= floor, "price {price} is below the floor {floor}");

    assert_request_restrictions(bid, request, impid);

    let adm = bid.pointer("/adm").and_then(Value::as_str).expect("bid.adm");
    if bid.pointer("/mtype").and_then(Value::as_u64) == Some(4) {
        let native: Value = serde_json::from_str(adm).expect("a native adm is JSON");
        assert!(native.is_object(), "a native adm is a JSON object");
    }

    assert_media_type(bid, request, impid, spec);
    assert_duration(bid, request, impid);
}

/// The largest floor the bid must respect, from the request JSON.
fn bid_floor(request: &Value, impid: &str) -> f64 {
    let Some(imp) = imp_of(request, impid) else {
        return 0.0_f64;
    };
    let floor = imp.pointer("/bidfloor").and_then(Value::as_f64).unwrap_or(0.0_f64);
    let deal = imp.pointer("/pmp/deals/0/bidfloor").and_then(Value::as_f64).unwrap_or(0.0_f64);

    floor.max(deal)
}

/// The media object the bid answers, from `mtype` or, under 2.5, from `adm`.
fn media_of_bid(bid: &Value) -> Option<&'static str> {
    match bid.pointer("/mtype").and_then(Value::as_u64) {
        Some(1) => Some("banner"),
        Some(2) => Some("video"),
        Some(3) => Some("audio"),
        Some(4) => Some("native"),
        _ => {
            let adm = bid.pointer("/adm").and_then(Value::as_str)?;
            if adm.contains("type=\"audio/mp4\"") {
                Some("audio")
            } else if adm.contains("type=\"video/mp4\"") {
                Some("video")
            } else if adm.trim_start().starts_with('<') {
                Some("banner")
            } else {
                Some("native")
            }
        }
    }
}

/// Checks that the bid honours the request's block lists and its media offer.
fn assert_request_restrictions(bid: &Value, request: &Value, impid: &str) {
    let imp = imp_of(request, impid).expect("the bid impression exists");
    let Some(media) = media_of_bid(bid) else {
        return;
    };

    assert_blocked_categories(bid, request);
    assert_blocked_domains(bid, request);
    assert_bundle(bid, request);

    if let Some(media_object) = imp.pointer(&std::format!("/{media}")) {
        assert_media_attributes(bid, media_object, media);
        assert_media_apis(bid, media_object, media);
        assert_media_mimes(bid, media_object, media);
    }
}

fn assert_blocked_categories(bid: &Value, request: &Value) {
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
        assert!(!bcat.contains(&cat), "bid.cat {cat} is blocked by request.bcat");
    }
}

fn assert_blocked_domains(bid: &Value, request: &Value) {
    let badv: Vec<&str> = request
        .pointer("/badv")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();

    for domain in bid
        .pointer("/adomain")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        assert!(!badv.contains(&domain), "bid.adomain {domain} is blocked by request.badv");
    }
}

fn assert_bundle(bid: &Value, request: &Value) {
    let Some(bundle) = bid.pointer("/bundle").and_then(Value::as_str) else {
        return;
    };

    assert!(request.get("app").is_some(), "a site request got bid.bundle {bundle}");
    let blocked = request
        .pointer("/bapp")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .any(|app| app == bundle);
    assert!(!blocked, "bid.bundle {bundle} is blocked by request.bapp");
}

fn assert_media_attributes(bid: &Value, media_object: &Value, media: &str) {
    let battr: Vec<u64> = media_object
        .pointer("/battr")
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
        assert!(!battr.contains(&attr), "bid.attr {attr} is blocked by imp.{media}.battr");
    }
}

fn assert_media_apis(bid: &Value, media_object: &Value, media: &str) {
    let offered: Vec<u64> = media_object
        .pointer("/api")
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
        assert!(offered.contains(&api), "bid.apis {api} is not offered by imp.{media}.api");
    }
}

fn assert_media_mimes(bid: &Value, media_object: &Value, media: &str) {
    let mimes: Vec<&str> = media_object
        .pointer("/mimes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let Some(adm) = bid.pointer("/adm").and_then(Value::as_str) else {
        return;
    };

    let mime = if adm.contains("banner.png") {
        Some("image/png")
    } else if adm.contains("banner.jpg") {
        Some("image/jpeg")
    } else if adm.contains("type=\"video/mp4\"") {
        Some("video/mp4")
    } else if adm.contains("type=\"audio/mp4\"") {
        Some("audio/mp4")
    } else {
        None
    };

    if let Some(mime) = mime {
        assert!(
            mimes.is_empty() || mimes.contains(&mime),
            "the adm {mime} is not in imp.{media}.mimes"
        );
    }
}

/// The seconds a VAST stub states in its `<Duration>` element.
fn adm_seconds(adm: &str) -> Option<u64> {
    let (_, tail) = adm.split_once("<Duration>")?;
    let (duration, _) = tail.split_once("</Duration>")?;
    let mut parts = duration.split(':');
    let hours: u64 = parts.next()?.parse().ok()?;
    let minutes: u64 = parts.next()?.parse().ok()?;
    let seconds: u64 = parts.next()?.parse().ok()?;

    let hours = hours.checked_mul(3_600)?;
    let minutes = minutes.checked_mul(60)?;

    hours.checked_add(minutes)?.checked_add(seconds)
}

/// The creative length stays inside the impression's window and matches the
/// `adm`, which is what a parser compares the creative against.
fn assert_duration(bid: &Value, request: &Value, impid: &str) {
    let Some(adm) = bid.pointer("/adm").and_then(Value::as_str) else {
        return;
    };
    let Some(stated) = adm_seconds(adm) else {
        return;
    };

    let imp = imp_of(request, impid).expect("the bid impression exists");
    let media = if adm.contains("audio/mp4") { "/audio" } else { "/video" };
    let window = imp.pointer(media).expect("the impression offers the creative's media");
    let minimum = window.pointer("/minduration").and_then(Value::as_u64);
    let maximum = window.pointer("/maxduration").and_then(Value::as_u64);

    if let Some(minimum) = minimum {
        assert!(stated >= minimum, "the adm runs {stated}s, below minduration {minimum}");
    }
    if let Some(maximum) = maximum {
        assert!(stated <= maximum, "the adm runs {stated}s, above maxduration {maximum}");
    }

    if let Some(dur) = bid.pointer("/dur").and_then(Value::as_u64) {
        assert_eq!(dur, stated, "bid.dur and the adm disagree");
    }
}

fn assert_media_type(bid: &Value, request: &Value, impid: &str, spec: SpecVersion) {
    if let Some(protocol) = bid.pointer("/protocol").and_then(Value::as_u64) {
        let imp = imp_of(request, impid).expect("the bid impression exists");
        let mut offered = Vec::new();
        for media in ["video", "audio"] {
            let path = std::format!("/{media}/protocols");
            offered.extend(
                imp.pointer(&path)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_u64),
            );
        }

        assert!(
            offered.contains(&protocol),
            "protocol {protocol} is not offered by the impression: {offered:?}"
        );
    }

    if spec == SpecVersion::V26 {
        let mtype = bid.pointer("/mtype").and_then(Value::as_u64).expect("mtype under 2.6");
        let imp = imp_of(request, impid).expect("the bid impression exists");
        assert!(
            media_types_of(imp).contains(&mtype),
            "mtype {mtype} does not match the impression"
        );
        assert!(bid.get("api").is_none(), "2.6 wrote the deprecated api");
    } else {
        assert!(bid.get("mtype").is_none(), "mtype must not be written under 2.5");
        assert!(bid.get("apis").is_none(), "apis must not be written under 2.5");
        assert!(bid.get("slotinpod").is_none(), "slotinpod must not be written under 2.5");
    }
}

fn assert_response_shape(response: &Value, request: &Value, saw_bid: bool) {
    if saw_bid {
        assert!(response.get("nbr").is_none(), "nbr must not coexist with seatbid");
        let cur = response.pointer("/cur").and_then(Value::as_str).expect("response.cur");
        match request.pointer("/cur").and_then(Value::as_array) {
            Some(codes) => assert!(
                codes.iter().any(|code| code.as_str() == Some(cur)),
                "response.cur {cur} is not advertised by the request"
            ),
            None => assert_eq!(cur, "USD", "a request without cur allows only USD"),
        }
    } else {
        assert!(response.get("nbr").is_some(), "a no-bid response needs nbr");
        assert!(response.get("seatbid").is_none(), "a no-bid response must not carry seatbid");
    }
}

#[test]
fn every_compatible_pair_is_consistent() {
    for profile in Profile::ALL {
        for spec in SpecVersion::ALL {
            check_profile(profile, spec);
        }
    }
}

fn check_profile(profile: Profile, spec: SpecVersion) {
    let request = request(profile, spec, 7);
    let request_json = parse(&request);

    for response_profile in ResponseProfile::ALL {
        if let Ok(builder) = request.respond(response_profile, Seed::new(11)) {
            let response_json = parse_response(&builder.build());
            assert_consistent(&request_json, &response_json, spec);
        }
    }
}

#[test]
fn generating_a_response_does_not_change_the_request() {
    for profile in Profile::ALL {
        for spec in SpecVersion::ALL {
            let request = request(profile, spec, 5);
            let before = request.to_json_string();
            if let Ok(builder) = request.respond(ResponseProfile::NoBid, Seed::new(9)) {
                let _response = builder.build();
            }
            let after = request.to_json_string();

            assert_eq!(before, after, "the response changed the request bytes");
        }
    }
}

#[test]
fn the_response_knobs_reach_the_response() {
    let request = request(Profile::MultiImp, SpecVersion::V26, 9);
    let response = request
        .respond(ResponseProfile::MultiSeat, Seed::new(9))
        .expect("multi-imp can carry multi-seat")
        .seats(SeatCount::new(2))
        .bids_per_seat(BidsPerSeat::new(2))
        .price(Price::cpm(2.5))
        .expect("2.5 is above the floor")
        .build();
    let json = parse_response(&response);

    for bid in bids(&json) {
        assert_eq!(bid.pointer("/price").and_then(Value::as_f64), Some(2.5_f64));
    }
}

#[test]
fn a_no_bid_reason_is_written() {
    let request = request(Profile::Sparse, SpecVersion::V26, 0);
    let response = request
        .respond(ResponseProfile::NoBid, Seed::new(0))
        .expect("no-bid fits every request")
        .no_bid_reason(rtbgen::Nbr::KNOWN_SPIDER)
        .build();
    let json = parse_response(&response);

    assert_eq!(json.pointer("/nbr").and_then(Value::as_u64), Some(3));
    assert!(json.get("seatbid").is_none());
}

#[test]
fn every_nbr_constant_is_written_verbatim() {
    let request = request(Profile::Sparse, SpecVersion::V26, 0);

    for (reason, code) in [
        (rtbgen::Nbr::UNKNOWN, 0_u64),
        (rtbgen::Nbr::INVALID_REQUEST, 2),
        (rtbgen::Nbr::KNOWN_SPIDER, 3),
    ] {
        let response = request
            .respond(ResponseProfile::NoBid, Seed::new(0))
            .expect("no-bid fits every request")
            .no_bid_reason(reason)
            .build();
        let json = parse_response(&response);

        assert_eq!(json.pointer("/nbr").and_then(Value::as_u64), Some(code));
    }
}

#[test]
fn no_bid_reasons_vary_with_the_seed() {
    let request = request(Profile::Sparse, SpecVersion::V26, 0);
    let mut seen = Vec::new();

    for seed in 0_u64..512 {
        let response = request
            .respond(ResponseProfile::NoBid, Seed::new(seed))
            .expect("no-bid fits every request")
            .build();
        let json = parse_response(&response);
        let reason = json.pointer("/nbr").and_then(Value::as_u64).expect("nbr");

        if !seen.contains(&reason) {
            seen.push(reason);
        }
    }

    for reason in [0_u64, 2, 3] {
        assert!(seen.contains(&reason), "nbr {reason} never appeared");
    }
}

#[test]
fn degrade_zero_is_identical_to_no_knob() {
    let request = request(Profile::SiteDisplay, SpecVersion::V26, 1);
    let plain = request
        .respond(ResponseProfile::BannerBid, Seed::new(2))
        .expect("banner fits")
        .build()
        .to_json_string();
    let zero = request
        .respond(ResponseProfile::BannerBid, Seed::new(2))
        .expect("banner fits")
        .degrade(DegradeRate::percent(0))
        .build()
        .to_json_string();

    assert_eq!(plain, zero);
}

#[test]
fn the_response_getters_return_the_built_pair() {
    let request = request(Profile::SiteDisplay, SpecVersion::V25, 4);
    let response = request
        .respond(ResponseProfile::BannerBid, Seed::new(6))
        .expect("a banner request can carry a banner bid")
        .build();

    assert_eq!(response.request_profile(), Profile::SiteDisplay);
    assert_eq!(response.profile(), ResponseProfile::BannerBid);
    assert_eq!(response.seed(), Seed::new(6));
    assert_eq!(response.spec(), SpecVersion::V25);
    assert!(response.mutation().is_none());
}

/// The asset kind of one native request or response asset.
fn asset_kind(asset: &Value) -> Option<&str> {
    ["title", "img", "data", "video"].into_iter().find(|kind| asset.get(*kind).is_some())
}

/// The assets of one native document (`assets` of a request or an adm).
fn native_assets(document: &Value) -> Vec<&Value> {
    document
        .pointer("/assets")
        .or_else(|| document.pointer("/native/assets"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect()
}

/// The ids and kinds the native request marks as required.
fn required_assets(native_request: &Value) -> Vec<(u64, Option<&str>)> {
    native_assets(native_request)
        .into_iter()
        .filter(|asset| asset.pointer("/required").and_then(Value::as_u64) == Some(1))
        .filter_map(|asset| {
            let id = asset.pointer("/id").and_then(Value::as_u64)?;
            Some((id, asset_kind(asset)))
        })
        .collect()
}

fn assert_native_adm(bid: &Value, request_json: &Value) {
    let impid = bid.pointer("/impid").and_then(Value::as_str).expect("a bid impid");
    let imp = imp_of(request_json, impid).expect("the bid impression exists");
    let text =
        imp.pointer("/native/request").and_then(Value::as_str).expect("a native request document");
    let native_request: Value = serde_json::from_str(text).expect("the native request is JSON");

    let adm = bid.pointer("/adm").and_then(Value::as_str).expect("a native adm");
    let adm: Value = serde_json::from_str(adm).expect("a native adm is JSON");
    let returned = native_assets(&adm);

    for (id, kind) in required_assets(&native_request) {
        let found: Vec<&Value> = returned
            .iter()
            .copied()
            .filter(|asset| asset.pointer("/id").and_then(Value::as_u64) == Some(id))
            .collect();
        assert!(!found.is_empty(), "asset {id} is required but missing: {adm}");
        let asset = found.first().copied().expect("the asset was listed above");
        assert_eq!(asset_kind(asset), kind, "asset {id} has the wrong type: {adm}");
    }
}

#[test]
fn a_native_bid_answers_every_required_asset() {
    let mut checked = 0_u32;

    for profile in [Profile::SiteNative, Profile::Maximal, Profile::MultiImp] {
        for seed in 0_u64..8 {
            let request = request(profile, SpecVersion::V26, seed);
            let Ok(builder) = request.respond(ResponseProfile::NativeBid, Seed::new(seed)) else {
                continue;
            };
            let request_json = parse(&request);
            let response_json = parse_response(&builder.build());
            let native_bids = bids(&response_json)
                .into_iter()
                .filter(|bid| bid.pointer("/mtype").and_then(Value::as_u64) == Some(4));

            for bid in native_bids {
                assert_native_adm(bid, &request_json);
                checked = checked.saturating_add(1);
            }
        }
    }

    assert!(checked > 0, "no native bid was generated");
}

#[test]
fn the_response_id_is_not_a_bid_id() {
    let request = request(Profile::SiteDisplay, SpecVersion::V26, 4);
    let response = request
        .respond(ResponseProfile::BannerBid, Seed::new(6))
        .expect("a banner request can carry a banner bid")
        .build();
    let json = parse_response(&response);

    assert_eq!(json.pointer("/bidid").and_then(Value::as_str), Some("resp-1"));
    assert_eq!(bids(&json).first().and_then(|bid| bid.pointer("/id")), Some(&Value::from("bid-1")));
}

#[test]
fn an_incompatible_pair_names_the_profile_and_the_reason() {
    let request = request(Profile::SiteVideo, SpecVersion::V26, 1);
    let error = request
        .respond(ResponseProfile::BannerBid, Seed::new(2))
        .expect_err("a video request cannot carry a banner bid");

    assert_eq!(error.profile(), ResponseProfile::BannerBid);
    assert_eq!(error.reason(), "the request has no banner impression");
    let message = error.to_string();
    assert!(message.contains("banner_bid"), "{message}");
    assert!(message.contains(error.reason()), "{message}");
}

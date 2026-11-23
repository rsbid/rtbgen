//! The public response `degrade` contract: one deterministic violation per
//! response.

#![expect(clippy::expect_used, reason = "in tests a panic = a failed test")]

use rtbgen::{
    BidsPerSeat, Deals, DegradeRate, ImpressionCount, Profile, Request, ResponseMutation,
    ResponseProfile, SeatCount, Seed, SpecVersion,
};
use serde_json::Value;

fn request() -> Request {
    Request::builder(Profile::MultiImp)
        .seed(Seed::new(3))
        .impressions_exact(ImpressionCount::new(3))
        .deals(Deals::new(3))
        .build()
}

fn response(seed: u64) -> rtbgen::Response {
    request()
        .respond(ResponseProfile::MultiSeat, Seed::new(seed))
        .expect("multi-imp can carry multi-seat")
        .seats(SeatCount::new(2))
        .bids_per_seat(BidsPerSeat::new(2))
        .degrade(DegradeRate::percent(100))
        .build()
}

fn json(response: &rtbgen::Response) -> Value {
    serde_json::from_str(&response.to_json_string()).expect("a response is valid JSON")
}

fn first_bid(value: &Value) -> &Value {
    value.pointer("/seatbid/0/bid/0").expect("the response carries a bid")
}

fn bid_ids(value: &Value) -> Vec<&str> {
    value
        .pointer("/seatbid")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|seat| {
            seat.pointer("/bid")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|bid| bid.pointer("/id").and_then(Value::as_str))
                .collect::<Vec<_>>()
        })
        .collect()
}

fn imp_ids(request: &Value) -> Vec<&str> {
    request
        .pointer("/imp")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|imp| imp.pointer("/id").and_then(Value::as_str))
        .collect()
}

fn bid_floor(request: &Value, impid: &str) -> Option<f64> {
    let imp = request
        .pointer("/imp")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|imp| imp.pointer("/id").and_then(Value::as_str) == Some(impid))?;
    let floor = imp.pointer("/bidfloor").and_then(Value::as_f64).unwrap_or(0.0_f64);
    let deal = imp.pointer("/pmp/deals/0/bidfloor").and_then(Value::as_f64).unwrap_or(0.0_f64);

    Some(floor.max(deal))
}

fn media_types(request: &Value, impid: &str) -> Vec<u64> {
    let imp = request
        .pointer("/imp")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|imp| imp.pointer("/id").and_then(Value::as_str) == Some(impid))
        .expect("the bid impression exists");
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

fn no_bid(seed: u64) -> rtbgen::Response {
    Request::builder(Profile::Sparse)
        .seed(Seed::new(3))
        .build()
        .respond(ResponseProfile::NoBid, Seed::new(seed))
        .expect("no-bid fits every request")
        .degrade(DegradeRate::percent(100))
        .build()
}

#[test]
fn a_zero_rate_is_byte_identical_to_no_knob() {
    for profile in Profile::ALL {
        for response_profile in ResponseProfile::ALL {
            let request = Request::builder(profile).seed(Seed::new(9)).build();
            let Ok(plain) = request.respond(response_profile, Seed::new(4)) else {
                continue;
            };
            let Ok(zero) = request.respond(response_profile, Seed::new(4)) else {
                continue;
            };

            assert_eq!(
                plain.build().to_json_string(),
                zero.degrade(DegradeRate::percent(0)).build().to_json_string(),
                "{profile} {response_profile}"
            );
        }
    }
}

#[test]
fn a_full_rate_always_mutates() {
    for profile in Profile::ALL {
        for response_profile in ResponseProfile::ALL {
            for seed in [0_u64, 1, 42, u64::MAX] {
                check_full_rate(profile, response_profile, seed);
            }
        }
    }
}

fn check_full_rate(profile: Profile, response_profile: ResponseProfile, seed: u64) {
    let request = Request::builder(profile).seed(Seed::new(seed)).build();
    if let Ok(builder) = request.respond(response_profile, Seed::new(seed)) {
        let response = builder.degrade(DegradeRate::percent(100)).build();
        assert!(
            response.mutation().is_some(),
            "{profile} {response_profile} seed {seed} did not mutate"
        );
        assert!(json(&response).is_object(), "{profile} emitted invalid JSON");
    }
}

#[test]
fn every_response_mutation_is_reachable_and_named() {
    let mut seen: Vec<ResponseMutation> = Vec::new();

    for seed in 0_u64..2_000 {
        if let Some(mutation) = response(seed).mutation()
            && !seen.contains(&mutation)
        {
            seen.push(mutation);
        }
        if let Some(mutation) = no_bid(seed).mutation()
            && !seen.contains(&mutation)
        {
            seen.push(mutation);
        }
    }

    for mutation in ResponseMutation::ALL {
        assert!(seen.contains(mutation), "{} is unreachable", mutation.name());
        assert_ne!(mutation.name(), "");
    }
}

#[test]
fn each_mutation_breaks_exactly_the_claimed_field() {
    let request_json: Value =
        serde_json::from_str(&request().to_json_string()).expect("valid request JSON");

    for target in ResponseMutation::ALL {
        if matches!(target, ResponseMutation::NbrMissing) {
            continue;
        }
        let response = find_mutation(*target);
        let value = json(&response);

        assert_mutation(*target, &value, &request_json);
    }
}

fn find_mutation(target: ResponseMutation) -> rtbgen::Response {
    (0_u64..2_000)
        .find_map(|seed| {
            let response = response(seed);
            (response.mutation() == Some(target)).then_some(response)
        })
        .expect("every non-NoBid mutation is reachable")
}

fn assert_mutation(target: ResponseMutation, value: &Value, request_json: &Value) {
    let bid = first_bid(value);

    match target {
        ResponseMutation::PriceAsString => {
            assert!(
                bid.pointer("/price").and_then(Value::as_str).is_some(),
                "price is not a string"
            );
        }
        ResponseMutation::PriceNegative => {
            assert!(
                bid.pointer("/price").and_then(Value::as_f64).is_some_and(|p| p < 0.0_f64),
                "price is not negative"
            );
        }
        ResponseMutation::ImpIdOutsideRequest => {
            let impid = bid.pointer("/impid").and_then(Value::as_str).expect("impid");
            assert!(!imp_ids(request_json).contains(&impid), "impid is in the request");
        }
        ResponseMutation::DealIdOutsideRequest => {
            let dealid = bid.pointer("/dealid").and_then(Value::as_str).expect("dealid");
            assert_eq!(dealid, "deal-999", "the deal id was not replaced");
        }
        ResponseMutation::CurrencyNotRequested => {
            let cur = value.pointer("/cur").and_then(Value::as_str).expect("cur");
            let advertised = request_json
                .pointer("/cur")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str);
            assert!(!advertised.into_iter().any(|code| code == cur), "cur {cur} is advertised");
        }
        ResponseMutation::MTypeMismatch => {
            let mtype = bid.pointer("/mtype").and_then(Value::as_u64).expect("mtype");
            let impid = bid.pointer("/impid").and_then(Value::as_str).expect("impid");
            assert!(
                !media_types(request_json, impid).contains(&mtype),
                "mtype matches the impression"
            );
        }
        ResponseMutation::AdmMissing => {
            assert!(bid.get("adm").is_none(), "adm is present");
        }
        ResponseMutation::DuplicateBidIds => {
            let ids = bid_ids(value);
            assert!(ids.len() >= 2, "fewer than two bids");
            assert!(
                ids.iter().any(|id| ids.iter().filter(|other| **other == *id).count() > 1),
                "bid ids are unique"
            );
        }
        ResponseMutation::NbrWithSeatBid => {
            assert!(
                value.get("nbr").is_some() && value.get("seatbid").is_some(),
                "nbr or seatbid missing"
            );
        }
        ResponseMutation::WidthNotFromRequest => {
            assert_eq!(
                bid.pointer("/w").and_then(Value::as_i64),
                Some(999_i64),
                "the width was not replaced"
            );
        }
        ResponseMutation::NurlInvalid => {
            assert_eq!(
                bid.pointer("/nurl").and_then(Value::as_str),
                Some("not a url"),
                "the nurl was not replaced"
            );
        }
        ResponseMutation::PriceBelowFloor => {
            let price = bid.pointer("/price").and_then(Value::as_f64).expect("price");
            let impid = bid.pointer("/impid").and_then(Value::as_str).expect("impid");
            let floor = bid_floor(request_json, impid).expect("the bid impression exists");
            assert!(price < floor, "price {price} is not below the floor {floor}");
        }
        ResponseMutation::NbrMissing | _ => {}
    }
}

#[test]
fn a_2_5_response_never_gets_a_2_6_only_mutation() {
    for seed in 0_u64..2_000 {
        let request = Request::builder(Profile::MultiImp)
            .seed(Seed::new(3))
            .spec(SpecVersion::V25)
            .impressions_exact(ImpressionCount::new(3))
            .deals(Deals::new(3))
            .build();
        let response = request
            .respond(ResponseProfile::MultiSeat, Seed::new(seed))
            .expect("multi-imp can carry multi-seat")
            .seats(SeatCount::new(2))
            .bids_per_seat(BidsPerSeat::new(2))
            .degrade(DegradeRate::percent(100))
            .build();

        assert_ne!(response.mutation(), Some(ResponseMutation::MTypeMismatch));
    }
}

#[test]
fn a_no_bid_can_lose_its_reason() {
    let mut found = None;
    for seed in 0_u64..2_000 {
        let response = no_bid(seed);
        if response.mutation() == Some(ResponseMutation::NbrMissing) {
            found = Some(response);
            break;
        }
    }
    let response = found.expect("nbr_missing is reachable");
    let value = json(&response);

    assert!(value.get("nbr").is_none(), "nbr is present");
    assert!(value.get("seatbid").is_none(), "seatbid is present");
}

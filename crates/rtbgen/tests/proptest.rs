//! The `proptest` adapter: every generated request is valid and byte-stable.
#![cfg(feature = "proptest")]
#![expect(clippy::expect_used, reason = "in tests a panic = a failed test")]

use proptest::prelude::*;
use rtbgen::Profile;

proptest! {
    #[test]
    fn every_generated_request_is_valid_json(request in rtbgen::proptest::request()) {
        let json = request.to_json_string();
        let value: serde_json::Value =
            serde_json::from_str(&json).expect("a generated request is valid JSON");

        prop_assert!(value.pointer("/id").is_some(), "the request has an id");
        prop_assert!(value.pointer("/imp").is_some(), "the request has impressions");
        prop_assert!(Profile::ALL.contains(&request.profile()));
        prop_assert!(request.seed().is_some());
    }

    #[test]
    fn writing_the_same_request_is_stable(request in rtbgen::proptest::request()) {
        prop_assert_eq!(request.to_json_string(), request.to_json_string());
    }

    #[test]
    fn the_spec_survives_the_strategy(request in rtbgen::proptest::request()) {
        let json = request.to_json_string();
        let value: serde_json::Value =
            serde_json::from_str(&json).expect("a generated request is valid JSON");

        if request.spec() == rtbgen::SpecVersion::V25 {
            prop_assert!(value.pointer("/regs/gdpr").is_none(), "2.5 has no gdpr field");
        }
    }

    #[test]
    fn every_generated_pair_is_consistent((request, response) in rtbgen::proptest::pair()) {
        let request_json: serde_json::Value = serde_json::from_str(&request.to_json_string())
            .expect("a generated request is valid JSON");
        let response_json: serde_json::Value = serde_json::from_str(&response.to_json_string())
            .expect("a generated response is valid JSON");

        prop_assert_eq!(request_json.pointer("/id"), response_json.pointer("/id"));
        prop_assert_eq!(response.spec(), request.spec());
        prop_assert_eq!(response.request_profile(), request.profile());

        let imp_ids: Vec<&str> = request_json
            .pointer("/imp")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|imp| imp.pointer("/id").and_then(serde_json::Value::as_str))
            .collect();
        let mut bid_ids: Vec<&str> = Vec::new();

        for bid in response_json
            .pointer("/seatbid")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|seat| seat.pointer("/bid"))
            .filter_map(serde_json::Value::as_array)
            .flatten()
        {
            let impid = bid.pointer("/impid").and_then(serde_json::Value::as_str);
            prop_assert!(
                impid.is_some_and(|impid| imp_ids.contains(&impid)),
                "bid.impid {impid:?} is not one of {imp_ids:?}"
            );

            let id = bid.pointer("/id").and_then(serde_json::Value::as_str);
            prop_assert!(id.is_some_and(|id| !bid_ids.contains(&id)), "duplicate bid.id {id:?}");
            bid_ids.extend(id);
        }
    }
}

#[cfg(feature = "serde")]
proptest! {
    #[test]
    fn the_writer_and_serde_agree_on_the_tree(request in rtbgen::proptest::request()) {
        let from_writer: serde_json::Value = serde_json::from_str(&request.to_json_string())
            .expect("a generated request is valid JSON");
        let from_serde: serde_json::Value =
            serde_json::to_value(request).expect("a request always serializes");

        prop_assert_eq!(from_writer, from_serde);
    }
}

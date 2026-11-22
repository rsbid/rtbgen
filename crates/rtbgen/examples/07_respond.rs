//! A request and its response from one seed: the response is a function of the
//! request, so their ids, impression ids, deal ids and media types agree.

use std::io::{self, Write};
use std::process::ExitCode;

use rtbgen::{Profile, ResponseProfile, Seed, pair};

fn main() -> ExitCode {
    let Ok((request, response)) = pair(Profile::PmpDeals, ResponseProfile::DealBid, Seed::new(42))
    else {
        return ExitCode::FAILURE;
    };

    let request_json = request.to_json_string();
    let response_json = response.to_json_string();
    assert!(response_json.contains("\"dealid\""), "a deal bid carries a deal id");

    let Ok(request_value) = serde_json::from_str::<serde_json::Value>(&request_json) else {
        return ExitCode::FAILURE;
    };
    let Ok(response_value) = serde_json::from_str::<serde_json::Value>(&response_json) else {
        return ExitCode::FAILURE;
    };
    assert_eq!(request_value.pointer("/id"), response_value.pointer("/id"), "the ids agree");

    let mut out = io::stdout().lock();
    if out.write_all(request_json.as_bytes()).is_err()
        || out.write_all(b"\n").is_err()
        || out.write_all(response_json.as_bytes()).is_err()
        || out.write_all(b"\n").is_err()
    {
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}

//! Measures the parser matrix the README publishes.
//!
//! The procedure is the one the README describes: a clean document must be
//! accepted by an implementation, and the same document carrying one deliberate
//! defect must be rejected by the same implementation. Requests are measured by
//! `rtblint-core` alone in the README's table; responses here, because a
//! response is an *answer* and only a request-aware check can see that.
//!
//! Run from the repository root:
//!
//! ```text
//! cargo run --release --manifest-path ci/parser-matrix/Cargo.toml
//! ```
//!
//! The output is the table in `README.md`, section "Parser check", plus the
//! mutations an implementation misses. Nothing here is part of CI: the harness
//! is run when the matrix is re-measured, and its numbers go into the README by
//! hand.

use rtbgen::{
    BidsPerSeat, Deals, DegradeRate, ImpressionCount, Profile, Request, ResponseMutation,
    ResponseProfile, SeatCount, Seed, SpecVersion,
};
use rtblint_core::OpenRtbVersion;

/// The revisions every profile is measured under.
const SPECS: [SpecVersion; 2] = [SpecVersion::V25, SpecVersion::V26];

/// The seeds each `(profile, revision)` pair is measured with.
const SEEDS: u64 = 10;

/// How many seeds the search for one accepted mutation baseline may use.
const MUTATION_SEEDS: u64 = 500;

/// The request profile a response profile answers.
fn request_profile(profile: ResponseProfile) -> Profile {
    match profile {
        ResponseProfile::BannerBid => Profile::SiteDisplay,
        ResponseProfile::VideoBid => Profile::SiteVideo,
        ResponseProfile::NativeBid => Profile::SiteNative,
        ResponseProfile::DealBid => Profile::PmpDeals,
        ResponseProfile::MultiSeat => Profile::MultiImp,
        ResponseProfile::NoBid => Profile::Sparse,
        ResponseProfile::MaximalResponse => Profile::Maximal,
        // `ResponseProfile` is non-exhaustive; a profile added later needs a
        // request it fits, and the sparse request still answers a no-bid.
        _ => Profile::Sparse,
    }
}

/// One request and the response it carries.
struct Pair {
    request: String,
    response: String,
}

/// Builds the clean pair a baseline needs.
fn pair(profile: ResponseProfile, spec: SpecVersion, seed: u64) -> Pair {
    let request =
        Request::builder(request_profile(profile)).seed(Seed::new(seed)).spec(spec).build();
    let response = request
        .respond(profile, Seed::new(seed))
        .expect("every request profile carries its response profile")
        .build();

    Pair { request: request.to_json_string(), response: response.to_json_string() }
}

/// The request and the two responses a mutation search compares.
struct MutationPair {
    request: String,
    clean: String,
    degraded: String,
}

/// Builds the pair used to search for one mutation, when the seed draws it.
fn mutation_pair(mutation: ResponseMutation, seed: u64) -> Option<MutationPair> {
    if mutation == ResponseMutation::NbrMissing {
        let request = Request::builder(Profile::Sparse).seed(Seed::new(3)).build();
        let clean = request.respond(ResponseProfile::NoBid, Seed::new(seed)).ok()?.build();
        let degraded = request
            .respond(ResponseProfile::NoBid, Seed::new(seed))
            .ok()?
            .degrade(DegradeRate::percent(100))
            .build();
        if degraded.mutation() != Some(mutation) {
            return None;
        }
        return Some(MutationPair {
            request: request.to_json_string(),
            clean: clean.to_json_string(),
            degraded: degraded.to_json_string(),
        });
    }

    let request = Request::builder(Profile::MultiImp)
        .seed(Seed::new(3))
        .impressions_exact(ImpressionCount::new(3))
        .deals(Deals::new(3))
        .build();
    let clean = request.respond(ResponseProfile::MultiSeat, Seed::new(seed)).ok()?.build();
    let degraded = request
        .respond(ResponseProfile::MultiSeat, Seed::new(seed))
        .ok()?
        .seats(SeatCount::new(2))
        .bids_per_seat(BidsPerSeat::new(2))
        .degrade(DegradeRate::percent(100))
        .build();
    if degraded.mutation() != Some(mutation) {
        return None;
    }

    Some(MutationPair {
        request: request.to_json_string(),
        clean: clean.to_json_string(),
        degraded: degraded.to_json_string(),
    })
}

/// The revision a parser is asked to validate against.
fn version(spec: SpecVersion) -> OpenRtbVersion {
    match spec {
        SpecVersion::V25 => OpenRtbVersion::V2_5,
        SpecVersion::V26 => OpenRtbVersion::V2_6_202606,
    }
}

/// The first two `rtblint-core` messages, which is enough to name the layer.
fn digest(issues: &[rtblint_core::Issue]) -> String {
    issues
        .iter()
        .take(2)
        .map(|issue| match &issue.path {
            Some(path) => format!("{} at {path}", issue.message),
            None => issue.message.clone(),
        })
        .collect::<Vec<String>>()
        .join(" | ")
}

/// One implementation of the matrix.
trait Parser {
    fn name(&self) -> &'static str;
    fn version(&self) -> &'static str;
    fn accepts(&self, spec: SpecVersion, request: &str, response: &str) -> Result<(), String>;
}

/// `rtblint-core` validates one response on its own.
struct ResponseOnly;

impl Parser for ResponseOnly {
    fn name(&self) -> &'static str {
        "rtblint-core"
    }

    fn version(&self) -> &'static str {
        "0.14.8"
    }

    fn accepts(&self, spec: SpecVersion, _request: &str, response: &str) -> Result<(), String> {
        let result = rtblint_core::validate_bid_response_for_version(version(spec), response);
        if result.valid { Ok(()) } else { Err(digest(&result.issues)) }
    }
}

/// `rtblint-core` also checks a response against the request it answers.
struct RequestAware;

impl Parser for RequestAware {
    fn name(&self) -> &'static str {
        "rtblint-core (pair)"
    }

    fn version(&self) -> &'static str {
        "0.14.8"
    }

    fn accepts(&self, spec: SpecVersion, request: &str, response: &str) -> Result<(), String> {
        let result =
            rtblint_core::validate_bid_response_against_request(version(spec), request, response);
        if result.valid { Ok(()) } else { Err(digest(&result.issues)) }
    }
}

/// A serde model crate: the document parses, no semantics are checked.
struct SerdeModel {
    name: &'static str,
    version: &'static str,
}

impl Parser for SerdeModel {
    fn name(&self) -> &'static str {
        self.name
    }

    fn version(&self) -> &'static str {
        self.version
    }

    fn accepts(&self, _spec: SpecVersion, _request: &str, response: &str) -> Result<(), String> {
        match self.name {
            "openrtb26" => serde_json::from_str::<openrtb26::BidResponse>(response)
                .map(|_| ())
                .map_err(|error| error.to_string()),
            "iab-specs-openrtb" => serde_json::from_str::<iab_specs_openrtb::v25::BidResponse>(
                response,
            )
            .map(|_| ())
            .map_err(|error| error.to_string()),
            _ => serde_json::from_str::<openrtb::current::BidResponse>(response)
                .map(|_| ())
                .map_err(|error| error.to_string()),
        }
    }
}

/// What one implementation did on the whole matrix.
#[derive(Default)]
struct Report {
    accepted: usize,
    rejected: Vec<String>,
    caught: Vec<&'static str>,
    missed: Vec<&'static str>,
}

fn measure(parser: &dyn Parser) -> Report {
    let mut report = Report::default();

    for profile in ResponseProfile::ALL {
        for spec in SPECS {
            for seed in 0..SEEDS {
                let pair = pair(profile, spec, seed);
                match parser.accepts(spec, &pair.request, &pair.response) {
                    Ok(()) => report.accepted += 1,
                    Err(reason) => {
                        report.rejected.push(format!("{profile} {spec} seed {seed}: {reason}"));
                    }
                }
            }
        }
    }

    for mutation in ResponseMutation::ALL {
        let mut baseline = false;
        for seed in 0..MUTATION_SEEDS {
            let Some(pair) = mutation_pair(*mutation, seed) else {
                continue;
            };
            if parser.accepts(SpecVersion::V26, &pair.request, &pair.clean).is_err() {
                continue;
            }
            baseline = true;
            if parser.accepts(SpecVersion::V26, &pair.request, &pair.degraded).is_err() {
                report.caught.push(mutation.name());
                break;
            }
        }
        if !baseline {
            eprintln!("{}: no accepted baseline for {}", parser.name(), mutation.name());
        } else if !report.caught.contains(&mutation.name()) {
            report.missed.push(mutation.name());
        }
    }

    report
}

fn main() {
    let parsers: [&dyn Parser; 5] = [
        &ResponseOnly,
        &RequestAware,
        &SerdeModel { name: "openrtb26", version: "0.1.1" },
        &SerdeModel { name: "iab-specs-openrtb", version: "0.5.1" },
        &SerdeModel { name: "openrtb", version: "0.2.1" },
    ];

    let total = ResponseProfile::ALL.len()
        .saturating_mul(SPECS.len())
        .saturating_mul(usize::try_from(SEEDS).unwrap_or(usize::MAX));
    let mutations = ResponseMutation::ALL.len();

    println!("responses: {total} (7 profiles x 2 revisions x {SEEDS} seeds)");
    println!("mutations: {mutations}, baseline searched over seeds 0..{MUTATION_SEEDS} under 2.6");
    println!();

    for parser in parsers {
        let report = measure(parser);
        println!(
            "{:<22} {:<7} {}/{} accepted, {}/{} defects detected",
            parser.name(),
            parser.version(),
            report.accepted,
            total,
            report.caught.len(),
            mutations
        );

        for rejected in report.rejected.iter().take(3) {
            println!("    rejected {rejected}");
        }
        if report.rejected.len() > 3 {
            println!("    ... {} more", report.rejected.len() - 3);
        }
        println!("    detected: {}", report.caught.join(", "));
        if !report.missed.is_empty() {
            println!("    undetected: {}", report.missed.join(", "));
        }
    }
}

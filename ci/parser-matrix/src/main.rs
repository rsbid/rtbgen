//! Measures the parser matrix the README publishes.
//!
//! The procedure is the one the README describes: a clean document must be
//! accepted by an implementation, and the same document carrying one deliberate
//! defect must be rejected by the same implementation. Requests and responses
//! are both measured, because a response is an *answer* and only a
//! request-aware check can see that.
//!
//! Run from the repository root:
//!
//! ```text
//! cargo run --release --manifest-path ci/parser-matrix/Cargo.toml
//! ```
//!
//! The output is the two tables in `README.md`, section "Parser check", plus
//! the mutations an implementation misses. Nothing here is part of CI: the
//! harness is run when the matrix is re-measured, and its numbers go into the
//! README by hand.

use rtbgen::{
    BidsPerSeat, Deals, DegradeRate, ImpressionCount, Mutation, Profile, Request, ResponseMutation,
    ResponseProfile, SeatCount, Seed, SpecVersion,
};
use rtblint_core::OpenRtbVersion;

/// The revisions every profile is measured under.
const SPECS: [SpecVersion; 2] = [SpecVersion::V25, SpecVersion::V26];

/// The revisions a request mutation baseline is searched under, most likely first.
const MUTATION_SPECS: [SpecVersion; 2] = [SpecVersion::V26, SpecVersion::V25];

/// The seeds each `(profile, revision)` pair is measured with.
const SEEDS: u64 = 10;

/// How many seeds the search for one accepted mutation baseline may use.
const MUTATION_SEEDS: u64 = 500;

/// One `(profile, revision, seed)` case of the measured request grid.
#[derive(Clone, Copy)]
struct Case {
    profile: Profile,
    spec: SpecVersion,
    seed: u64,
}

/// One `(profile, revision, seed)` case of the measured response grid.
#[derive(Clone, Copy)]
struct ResponseCase {
    profile: ResponseProfile,
    spec: SpecVersion,
    seed: u64,
}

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

/// The clean request of one case.
fn request(case: Case) -> Request {
    Request::builder(case.profile).seed(Seed::new(case.seed)).spec(case.spec).build()
}

/// The same request carrying one deliberate defect, if the seed draws one.
fn degraded_request(case: Case) -> Request {
    Request::builder(case.profile)
        .seed(Seed::new(case.seed))
        .spec(case.spec)
        .degrade(DegradeRate::percent(100))
        .build()
}

/// One request and the response it carries.
struct Pair {
    request: String,
    response: String,
}

/// Builds the clean pair a baseline needs.
fn pair(profile: ResponseProfile, spec: SpecVersion, seed: u64) -> Pair {
    let request = request(Case { profile: request_profile(profile), spec, seed });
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

/// One implementation of the matrix, in both modes.
trait Implementation {
    fn name(&self) -> &'static str;
    fn version(&self) -> &'static str;
    fn accepts_request(&self, spec: SpecVersion, request: &str) -> Result<(), String>;
    fn accepts_response(
        &self,
        spec: SpecVersion,
        request: &str,
        response: &str,
    ) -> Result<(), String>;
}

/// `rtblint-core`, validating one request or one response on its own, or a
/// response against the request it answers.
struct Rtblint {
    paired: bool,
}

impl Implementation for Rtblint {
    fn name(&self) -> &'static str {
        if self.paired { "rtblint-core (pair)" } else { "rtblint-core" }
    }

    fn version(&self) -> &'static str {
        "0.14.8"
    }

    fn accepts_request(&self, spec: SpecVersion, request: &str) -> Result<(), String> {
        let result = rtblint_core::validate_bid_request_for_version(version(spec), request);
        if result.valid { Ok(()) } else { Err(digest(&result.issues)) }
    }

    fn accepts_response(
        &self,
        spec: SpecVersion,
        request: &str,
        response: &str,
    ) -> Result<(), String> {
        let result = if self.paired {
            rtblint_core::validate_bid_response_against_request(version(spec), request, response)
        } else {
            rtblint_core::validate_bid_response_for_version(version(spec), response)
        };
        if result.valid { Ok(()) } else { Err(digest(&result.issues)) }
    }
}

/// A serde model crate: the document parses, no semantics are checked.
#[derive(Clone, Copy)]
enum Model {
    Openrtb26,
    IabSpecs,
    Openrtb,
}

impl Model {
    const fn name(self) -> &'static str {
        match self {
            Self::Openrtb26 => "openrtb26",
            Self::IabSpecs => "iab-specs-openrtb",
            Self::Openrtb => "openrtb",
        }
    }

    const fn version(self) -> &'static str {
        match self {
            Self::Openrtb26 => "0.1.1",
            Self::IabSpecs => "0.5.1",
            Self::Openrtb => "0.2.1",
        }
    }

    fn parse_request(self, request: &str) -> Result<(), String> {
        match self {
            Self::Openrtb26 => serde_json::from_str::<openrtb26::BidRequest>(request)
                .map(|_| ())
                .map_err(|error| error.to_string()),
            // The request model is measured with a JSON-valued `ext`: the
            // default `Vec<u8>` cannot represent a map-valued extension, and
            // every profile writes one. The response model keeps the default,
            // which is why only `maximal_response` loses documents there.
            Self::IabSpecs => serde_json::from_str::<
                iab_specs_openrtb::v25::BidRequest<serde_json::Value>,
            >(request)
            .map(|_| ())
            .map_err(|error| error.to_string()),
            Self::Openrtb => serde_json::from_str::<openrtb::current::BidRequest>(request)
                .map(|_| ())
                .map_err(|error| error.to_string()),
        }
    }

    fn parse_response(self, response: &str) -> Result<(), String> {
        match self {
            Self::Openrtb26 => serde_json::from_str::<openrtb26::BidResponse>(response)
                .map(|_| ())
                .map_err(|error| error.to_string()),
            Self::IabSpecs => serde_json::from_str::<iab_specs_openrtb::v25::BidResponse>(response)
                .map(|_| ())
                .map_err(|error| error.to_string()),
            Self::Openrtb => serde_json::from_str::<openrtb::current::BidResponse>(response)
                .map(|_| ())
                .map_err(|error| error.to_string()),
        }
    }
}

impl Implementation for Model {
    fn name(&self) -> &'static str {
        Model::name(*self)
    }

    fn version(&self) -> &'static str {
        Model::version(*self)
    }

    fn accepts_request(&self, _spec: SpecVersion, request: &str) -> Result<(), String> {
        self.parse_request(request)
    }

    fn accepts_response(
        &self,
        _spec: SpecVersion,
        _request: &str,
        response: &str,
    ) -> Result<(), String> {
        self.parse_response(response)
    }
}

/// What one implementation did on one matrix.
#[derive(Default)]
struct Report {
    accepted: usize,
    rejected: Vec<String>,
    /// Mutations whose clean baseline the implementation accepted.
    attempted: usize,
    caught: Vec<&'static str>,
    missed: Vec<&'static str>,
}

/// What one candidate seed did with the mutation under test.
enum Candidate {
    /// The seed drew another mutation, or the clean baseline was rejected.
    Skip,
    /// The baseline was accepted and the mutated request was accepted too.
    Accepted,
    /// The baseline was accepted and the mutated request was rejected.
    Caught,
}

/// Builds one mutation candidate and asks the parser to judge it.
fn try_request_mutation(parser: &dyn Implementation, mutation: Mutation, case: Case) -> Candidate {
    let degraded = degraded_request(case);
    if degraded.mutation() != Some(mutation) {
        return Candidate::Skip;
    }
    let clean = request(case);
    if parser.accepts_request(case.spec, &clean.to_json_string()).is_err() {
        return Candidate::Skip;
    }
    if parser.accepts_request(case.spec, &degraded.to_json_string()).is_err() {
        Candidate::Caught
    } else {
        Candidate::Accepted
    }
}

/// Every `(profile, revision, seed)` a request mutation baseline may come from.
fn request_cases() -> impl Iterator<Item = Case> {
    MUTATION_SPECS.into_iter().flat_map(|spec| {
        Profile::ALL.into_iter().flat_map(move |profile| {
            (0..MUTATION_SEEDS).map(move |seed| Case { profile, spec, seed })
        })
    })
}

fn record_request(parser: &dyn Implementation, case: Case, report: &mut Report) {
    let request = request(case);
    match parser.accepts_request(case.spec, &request.to_json_string()) {
        Ok(()) => report.accepted += 1,
        Err(reason) => {
            report
                .rejected
                .push(format!("{} {} seed {}: {reason}", case.profile, case.spec, case.seed));
        }
    }
}

fn measure_requests(parser: &dyn Implementation) -> Report {
    let mut report = Report::default();

    for profile in Profile::ALL {
        for spec in SPECS {
            for seed in 0..SEEDS {
                record_request(parser, Case { profile, spec, seed }, &mut report);
            }
        }
    }

    for mutation in Mutation::ALL {
        let mut baseline = false;
        for case in request_cases() {
            match try_request_mutation(parser, *mutation, case) {
                Candidate::Skip => {}
                Candidate::Accepted => baseline = true,
                Candidate::Caught => {
                    baseline = true;
                    report.caught.push(mutation.name());
                    break;
                }
            }
        }
        if !baseline {
            eprintln!("{}: no accepted baseline for {}", parser.name(), mutation.name());
        } else {
            report.attempted += 1;
            if !report.caught.contains(&mutation.name()) {
                report.missed.push(mutation.name());
            }
        }
    }

    report
}

fn record_response(parser: &dyn Implementation, case: ResponseCase, report: &mut Report) {
    let pair = pair(case.profile, case.spec, case.seed);
    match parser.accepts_response(case.spec, &pair.request, &pair.response) {
        Ok(()) => report.accepted += 1,
        Err(reason) => {
            report
                .rejected
                .push(format!("{} {} seed {}: {reason}", case.profile, case.spec, case.seed));
        }
    }
}

fn measure_responses(parser: &dyn Implementation) -> Report {
    let mut report = Report::default();

    for profile in ResponseProfile::ALL {
        for spec in SPECS {
            for seed in 0..SEEDS {
                record_response(parser, ResponseCase { profile, spec, seed }, &mut report);
            }
        }
    }

    for mutation in ResponseMutation::ALL {
        let mut baseline = false;
        for seed in 0..MUTATION_SEEDS {
            let Some(pair) = mutation_pair(*mutation, seed) else {
                continue;
            };
            if parser.accepts_response(SpecVersion::V26, &pair.request, &pair.clean).is_err() {
                continue;
            }
            baseline = true;
            if parser.accepts_response(SpecVersion::V26, &pair.request, &pair.degraded).is_err() {
                report.caught.push(mutation.name());
                break;
            }
        }
        if !baseline {
            eprintln!("{}: no accepted baseline for {}", parser.name(), mutation.name());
        } else {
            report.attempted += 1;
            if !report.caught.contains(&mutation.name()) {
                report.missed.push(mutation.name());
            }
        }
    }

    report
}

/// Prints one row of either table plus the mutations the implementation missed.
fn print_row(parser: &dyn Implementation, total: usize, report: &Report) {
    println!(
        "{:<22} {:<7} {}/{} accepted, {}/{} defects detected",
        parser.name(),
        parser.version(),
        report.accepted,
        total,
        report.caught.len(),
        report.attempted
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

fn main() {
    let request_parsers: [&dyn Implementation; 4] =
        [&Rtblint { paired: false }, &Model::Openrtb26, &Model::IabSpecs, &Model::Openrtb];
    let response_parsers: [&dyn Implementation; 5] = [
        &Rtblint { paired: false },
        &Rtblint { paired: true },
        &Model::Openrtb26,
        &Model::IabSpecs,
        &Model::Openrtb,
    ];

    let requests = Profile::ALL
        .len()
        .saturating_mul(SPECS.len())
        .saturating_mul(usize::try_from(SEEDS).unwrap_or(usize::MAX));
    let request_mutations = Mutation::ALL.len();
    println!("requests: {requests} (9 profiles x 2 revisions x {SEEDS} seeds)");
    println!(
        "mutations: {request_mutations}, one baseline each, every profile and seeds \
         0..{MUTATION_SEEDS} (2.6, then 2.5)"
    );
    println!();
    for parser in request_parsers {
        let report = measure_requests(parser);
        print_row(parser, requests, &report);
    }

    println!();

    let responses = ResponseProfile::ALL
        .len()
        .saturating_mul(SPECS.len())
        .saturating_mul(usize::try_from(SEEDS).unwrap_or(usize::MAX));
    let response_mutations = ResponseMutation::ALL.len();
    println!("responses: {responses} (7 profiles x 2 revisions x {SEEDS} seeds)");
    println!(
        "mutations: {response_mutations}, baseline searched over seeds 0..{MUTATION_SEEDS} under 2.6"
    );
    println!();
    for parser in response_parsers {
        let report = measure_responses(parser);
        print_row(parser, responses, &report);
    }
}

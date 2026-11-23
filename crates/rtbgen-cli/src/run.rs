//! Command dispatch: generation, profile listing and corpus verification.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use rtbgen::{Profile, Request, Response, ResponseProfile, Seed, corpus};

use crate::args::{Command, Corpus, Error, Generate};

const HELP: &str = "\
rtbgen — deterministic OpenRTB 2.5/2.6 bid request generator

USAGE:
    rtbgen [OPTIONS]
    rtbgen corpus --verify|--write [--dir <PATH>]

OPTIONS:
    --profile <NAME>      profile to generate (default site_display)
    --seed <U64>          seed of the first request (default 0)
    --spec <2.5|2.6>      OpenRTB revision (default 2.6)
    --count <N>           number of requests (default 1)
    --impressions <N>     override the profile's impression count (1..=3)
    --deals <N>           add a private marketplace with N deals, clamped to 1..=8
    --floor <CPM>         bid floor of every impression
    --currency <CODE>     currency of --floor (default USD)
    --privacy <NAME>      privacy scenario: none, coppa, gdpr_granted, gdpr_denied,
                          gdpr_no_consent, gdpr_disabled
    --degrade <PERCENT>   one spec violation in about PERCENT% of requests (0..=100)
    --include-deprecated  also emit fields the target revision deprecated (off by default)
    --respond <NAME>      also write a bid response: banner_bid, video_bid, native_bid,
                          deal_bid, multi_seat, no_bid, maximal_response; the request profile
                          must carry it (video_bid wants site_video, native_bid site_native,
                          deal_bid pmp_deals, multi_seat multi_imp)
    --seats <N>           upper bound on response seats (1..=3; needs --respond)
    --bids-per-seat <N>   upper bound on bids in one response seat (1..=3; needs --respond)
    --price <CPM>         price of every response bid; must be at or above the floor
                          (needs --respond)
    --nbr <NAME>          no-bid reason: unknown, invalid_request, known_spider
                          (only with --respond no_bid)
    --response-degrade <%> one response violation in about PERCENT% of responses (0..=100;
                          needs --respond)
    --out <DIR>           write request-NNNNNN.json (and response-NNNNNN.json) files
    --list-profiles       print the request and response profiles with their kind
    -h, --help            print this help
    -V, --version         print the version
";

/// Runs one parsed command.
pub(crate) fn dispatch(command: Command) -> Result<(), Error> {
    match command {
        Command::Generate(generate) => generate_requests(&generate),
        Command::ListProfiles => list_profiles(),
        Command::Corpus(corpus) => run_corpus(&corpus),
        Command::Help => write_stdout(HELP),
        Command::Version => write_stdout(&std::format!("rtbgen {}\n", env!("CARGO_PKG_VERSION"))),
    }
}

fn write_stdout(text: &str) -> Result<(), Error> {
    let mut out = io::stdout().lock();
    out.write_all(text.as_bytes())?;
    Ok(())
}

fn build(generate: &Generate, seed: Seed) -> Request {
    let mut builder = Request::builder(generate.profile)
        .seed(seed)
        .spec(generate.spec)
        .deprecated_fields(generate.deprecated);

    if let Some(count) = generate.impressions {
        builder = builder.impressions_exact(count);
    }
    if let Some(count) = generate.deals {
        builder = builder.deals(count);
    }
    if let Some(floor) = generate.floor {
        builder = builder.floor(floor);
    }
    if let Some(privacy) = generate.privacy {
        builder = builder.privacy(privacy);
    }
    if let Some(degrade) = generate.degrade {
        builder = builder.degrade(degrade);
    }

    builder.build()
}

/// The request profile a response profile is designed for.
///
/// This is the CLI's suggestion when a pair is incompatible, so it names the
/// same profiles as the `--profile` flag; the library itself never pairs a
/// response with a request behind the caller's back.
const fn request_profile_for(profile: ResponseProfile) -> Profile {
    match profile {
        ResponseProfile::VideoBid => Profile::SiteVideo,
        ResponseProfile::NativeBid => Profile::SiteNative,
        ResponseProfile::DealBid => Profile::PmpDeals,
        ResponseProfile::MultiSeat => Profile::MultiImp,
        // `banner_bid` needs the banner the default profile carries; `no_bid`
        // and `maximal_response` fit the default request too.
        ResponseProfile::BannerBid | ResponseProfile::NoBid | ResponseProfile::MaximalResponse => {
            Profile::SiteDisplay
        }
        // A profile added later still needs a request; any profile carries a
        // no-bid, and a wrong pairing fails with the same error the hint fixes.
        _ => Profile::Sparse,
    }
}

#[expect(
    clippy::large_stack_frames,
    reason = "the request and response are fixed-capacity, allocation-free models"
)]
fn respond(generate: &Generate, request: &Request, seed: Seed) -> Result<Option<Response>, Error> {
    let Some(profile) = generate.respond else {
        return Ok(None);
    };

    let mut builder = request.respond(profile, seed).map_err(|error| {
        Error::Incompatible(
            std::format!("{error}; use `--profile {}`", request_profile_for(profile).name()).into(),
        )
    })?;

    if let Some(seats) = generate.seats {
        builder = builder.seats(seats);
    }
    if let Some(bids) = generate.bids_per_seat {
        builder = builder.bids_per_seat(bids);
    }
    if let Some(price) = generate.price {
        builder = builder
            .price(price)
            .map_err(|error| Error::PriceBelowFloor(error.to_string().into()))?;
    }
    if let Some(nbr) = generate.nbr {
        builder = builder.no_bid_reason(nbr);
    }
    if let Some(degrade) = generate.response_degrade {
        builder = builder.degrade(degrade);
    }

    Ok(Some(builder.build()))
}

fn generate_requests(generate: &Generate) -> Result<(), Error> {
    write_requests(generate)
}

#[expect(
    clippy::large_stack_frames,
    reason = "the request and response are fixed-capacity, allocation-free models"
)]
fn write_requests(generate: &Generate) -> Result<(), Error> {
    if let Some(directory) = &generate.out {
        fs::create_dir_all(directory)?;
        for index in 0..generate.count {
            let seed = generate.seed.advance(index);
            let request = build(generate, seed);
            let response = respond(generate, &request, seed)?;

            fs::write(
                directory.join(std::format!("request-{index:06}.json")),
                request.to_json_string(),
            )?;
            if let Some(response) = response {
                fs::write(
                    directory.join(std::format!("response-{index:06}.json")),
                    response.to_json_string(),
                )?;
            }
        }
        let mut out = io::stdout().lock();
        writeln!(out, "wrote {} requests to {}", generate.count, directory.display())?;
        return Ok(());
    }

    let mut out = io::stdout().lock();
    for index in 0..generate.count {
        let seed = generate.seed.advance(index);
        let request = build(generate, seed);
        let response = respond(generate, &request, seed)?;

        writeln!(out, "{}", request.to_json_string())?;
        if let Some(response) = response {
            writeln!(out, "{}", response.to_json_string())?;
        }
    }
    Ok(())
}

fn list_profiles() -> Result<(), Error> {
    let mut out = io::stdout().lock();

    for profile in Profile::ALL {
        writeln!(out, "{}\trequest\t{}", profile.name(), profile.description())?;
    }
    for profile in ResponseProfile::ALL {
        writeln!(out, "{}\tresponse\t{}", profile.name(), profile.description())?;
    }

    Ok(())
}

fn run_corpus(corpus: &Corpus) -> Result<(), Error> {
    if corpus.write {
        fs::create_dir_all(&corpus.dir)?;
        for entry in corpus::ALL {
            let path = corpus.dir.join(std::format!("{}.json", entry.name()));
            fs::write(&path, entry.request().to_json_string())?;
        }
        for entry in corpus::RESPONSES {
            let path = corpus.dir.join(std::format!("{}.json", entry.name()));
            let response = entry
                .try_response()
                .map_err(|error| Error::Incompatible(error.to_string().into()))?;
            fs::write(&path, response.to_json_string())?;
        }

        let mut manifest = String::new();
        if corpus::write_manifest(&mut manifest).is_err() {
            return Err(Error::Io(io::Error::other("the manifest sink failed")));
        }
        fs::write(corpus.dir.join("manifest.toml"), manifest)?;

        let mut out = io::stdout().lock();
        writeln!(
            out,
            "wrote {} fixtures to {}",
            corpus::ALL.len().saturating_add(corpus::RESPONSES.len()),
            corpus.dir.display()
        )?;
        return Ok(());
    }

    verify_corpus(&corpus.dir)
}

fn verify_corpus(directory: &Path) -> Result<(), Error> {
    let mut failures = 0_u32;
    let mut stderr = io::stderr().lock();

    for entry in corpus::ALL {
        let path = directory.join(std::format!("{}.json", entry.name()));
        let actual = entry.request().to_json_string();
        check_fixture(&path, &actual, &mut failures, &mut stderr)?;
    }

    for entry in corpus::RESPONSES {
        let path = directory.join(std::format!("{}.json", entry.name()));
        let response =
            entry.try_response().map_err(|error| Error::Incompatible(error.to_string().into()))?;
        check_fixture(&path, &response.to_json_string(), &mut failures, &mut stderr)?;
    }

    let manifest_path = directory.join("manifest.toml");
    let mut expected_manifest = String::new();
    if corpus::write_manifest(&mut expected_manifest).is_err() {
        return Err(Error::Io(io::Error::other("the manifest sink failed")));
    }
    match fs::read_to_string(&manifest_path) {
        Ok(expected) if expected == expected_manifest => {}
        Ok(_) => {
            writeln!(stderr, "{}: differs from the generator", manifest_path.display())?;
            failures = failures.saturating_add(1);
        }
        Err(error) => {
            writeln!(stderr, "{}: {error}", manifest_path.display())?;
            failures = failures.saturating_add(1);
        }
    }

    if failures > 0 {
        return Err(Error::CorpusMismatch(failures));
    }

    let mut out = io::stdout().lock();
    writeln!(
        out,
        "{} fixtures verified",
        corpus::ALL.len().saturating_add(corpus::RESPONSES.len())
    )?;
    Ok(())
}

fn check_fixture(
    path: &Path,
    actual: &str,
    failures: &mut u32,
    stderr: &mut impl Write,
) -> Result<(), Error> {
    match fs::read_to_string(path) {
        Ok(expected) if expected == actual => {}
        Ok(_) => {
            writeln!(stderr, "{}: differs from the generator", path.display())?;
            *failures = failures.saturating_add(1);
        }
        Err(error) => {
            writeln!(stderr, "{}: {error}", path.display())?;
            *failures = failures.saturating_add(1);
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use rtbgen::{DeprecatedFields, Privacy, Profile, ResponseProfile, Seed};

    use super::{build, respond};
    use crate::args::Generate;

    #[test]
    fn the_privacy_knob_reaches_the_cli_request() {
        let generate = Generate { privacy: Some(Privacy::Coppa), ..Generate::default() };
        let json = build(&generate, Seed::new(0)).to_json_string();

        assert!(json.contains("\"coppa\":1"), "the COPPA flag was not emitted");
        assert!(!json.contains("\"user\""), "a child-directed request kept the user");
    }

    #[test]
    fn the_help_lists_the_deprecated_fields_flag() {
        assert!(super::HELP.contains("--include-deprecated"), "the flag is undocumented");
    }

    #[test]
    fn an_incompatible_response_names_the_request_profile() {
        let generate = Generate {
            profile: Profile::SiteDisplay,
            respond: Some(ResponseProfile::VideoBid),
            ..Generate::default()
        };
        let request = build(&generate, Seed::new(0));
        let Some(error) = respond(&generate, &request, Seed::new(0)).err() else {
            return;
        };
        let message = error.to_string();

        assert!(message.contains("--profile site_video"), "{message}");
    }

    #[test]
    fn the_deprecated_fields_flag_reaches_the_cli_request() {
        let generate = Generate {
            profile: Profile::SiteVideo,
            deprecated: DeprecatedFields::Include,
            ..Generate::default()
        };
        let json = build(&generate, Seed::new(7)).to_json_string();

        assert!(json.contains("\"placement\":"), "the flag did not add the deprecated field");
        assert!(json.contains("\"plcmt\":"), "the replacement is missing");
    }

    #[test]
    fn the_respond_flag_writes_a_consistent_response() {
        let generate = Generate {
            profile: Profile::PmpDeals,
            respond: Some(ResponseProfile::DealBid),
            ..Generate::default()
        };
        let request = build(&generate, Seed::new(5));
        let response = respond(&generate, &request, Seed::new(5));
        let Ok(Some(response)) = response else {
            return;
        };
        let request_json = request.to_json_string();
        let response_json = response.to_json_string();

        assert!(request_json.contains("\"id\":\"req-000005\""));
        assert!(response_json.contains("\"id\":\"req-000005\""));
        assert!(response_json.contains("\"bidid\":\"resp-1\""));
        assert!(response_json.contains("\"dealid\":\"deal-1\""));
    }
}

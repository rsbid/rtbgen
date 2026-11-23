//! Argument parsing for the command-line interface.

use std::fmt;
use std::path::PathBuf;

use rtbgen::{
    BidsPerSeat, Currency, Deals, DegradeRate, DeprecatedFields, Floor, ImpressionCount, Nbr,
    Price, Privacy, Profile, ResponseProfile, SeatCount, Seed, SpecVersion,
};

/// A fully parsed command.
#[expect(
    clippy::large_enum_variant,
    reason = "the parsed Generate value is the command's payload and is built once"
)]
pub(crate) enum Command {
    Generate(Generate),
    ListProfiles,
    Corpus(Corpus),
    Help,
    Version,
}

/// The request generation command.
#[expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "the binary modules share these parsed fields"
)]
pub(crate) struct Generate {
    pub(crate) profile: Profile,
    pub(crate) seed: Seed,
    pub(crate) spec: SpecVersion,
    pub(crate) count: u32,
    pub(crate) impressions: Option<ImpressionCount>,
    pub(crate) deals: Option<Deals>,
    pub(crate) floor: Option<Floor>,
    pub(crate) privacy: Option<Privacy>,
    pub(crate) degrade: Option<DegradeRate>,
    pub(crate) deprecated: DeprecatedFields,
    pub(crate) respond: Option<ResponseProfile>,
    pub(crate) seats: Option<SeatCount>,
    pub(crate) bids_per_seat: Option<BidsPerSeat>,
    pub(crate) price: Option<Price>,
    pub(crate) nbr: Option<Nbr>,
    pub(crate) response_degrade: Option<DegradeRate>,
    pub(crate) out: Option<PathBuf>,
}

/// The corpus subcommand.
#[expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "the binary modules share these parsed fields"
)]
pub(crate) struct Corpus {
    pub(crate) dir: PathBuf,
    pub(crate) write: bool,
}

/// The default corpus directory, relative to the repository root.
const DEFAULT_CORPUS_DIR: &str = "crates/rtbgen/corpus/v1";

impl Command {
    /// Parses the process arguments, without the program name.
    pub(crate) fn parse(mut args: impl Iterator<Item = String>) -> Result<Self, Error> {
        let Some(first) = args.next() else {
            return Ok(Self::Generate(Generate::default()));
        };

        if first == "corpus" {
            parse_corpus(args)
        } else {
            Parser::new(std::iter::once(first).chain(args)).run()
        }
    }
}

impl Default for Generate {
    fn default() -> Self {
        Self {
            profile: Profile::SiteDisplay,
            seed: Seed::new(0),
            spec: SpecVersion::V26,
            count: 1,
            impressions: None,
            deals: None,
            floor: None,
            privacy: None,
            degrade: None,
            deprecated: DeprecatedFields::Omit,
            respond: None,
            seats: None,
            bids_per_seat: None,
            price: None,
            nbr: None,
            response_degrade: None,
            out: None,
        }
    }
}

/// The generator-flag parser. `--floor` and `--currency` are combined at the
/// end, so their order on the command line does not matter.
struct Parser<I> {
    args: I,
    generate: Generate,
    floor_cpm: Option<f64>,
    currency: Currency,
}

impl<I: Iterator<Item = String>> Parser<I> {
    fn new(args: I) -> Self {
        Self { args, generate: Generate::default(), floor_cpm: None, currency: Currency::USD }
    }

    fn run(mut self) -> Result<Command, Error> {
        while let Some(argument) = self.args.next() {
            if let Some(command) = meta(&argument) {
                return Ok(command);
            }
            self.option(&argument)?;
        }

        let mut generate = self.generate;
        generate.floor = self.floor_cpm.map(|cpm| Floor::cpm(cpm, self.currency));
        validate_response_flags(&generate)?;

        Ok(Command::Generate(generate))
    }

    fn option(&mut self, flag: &str) -> Result<(), Error> {
        if self.response_option(flag)? {
            return Ok(());
        }

        match flag {
            "--profile" => {
                let value = self.value("--profile")?;
                self.generate.profile = Profile::from_name(&value)
                    .map_err(|error| Error::invalid("--profile", value, &error))?;
            }
            "--spec" => {
                let value = self.value("--spec")?;
                self.generate.spec = SpecVersion::from_name(&value)
                    .map_err(|error| Error::invalid("--spec", value, &error))?;
            }
            "--seed" => {
                let value = self.value("--seed")?;
                self.generate.seed = Seed::new(parse(&value, "--seed")?);
            }
            "--count" => {
                let value = self.value("--count")?;
                self.generate.count = parse(&value, "--count")?;
            }
            "--impressions" => {
                let value = self.value("--impressions")?;
                let count: u8 = parse(&value, "--impressions")?;
                self.generate.impressions = Some(ImpressionCount::new(count));
            }
            "--deals" => {
                let value = self.value("--deals")?;
                let count: u8 = parse(&value, "--deals")?;
                self.generate.deals = Some(Deals::new(count));
            }
            "--floor" => {
                let value = self.value("--floor")?;
                self.floor_cpm = Some(parse(&value, "--floor")?);
            }
            "--currency" => {
                let value = self.value("--currency")?;
                self.currency = Currency::from_code(&value)
                    .map_err(|error| Error::invalid("--currency", value, &error))?;
            }
            "--privacy" => {
                let value = self.value("--privacy")?;
                self.generate.privacy = Some(
                    Privacy::from_name(&value)
                        .map_err(|error| Error::invalid("--privacy", value, &error))?,
                );
            }
            "--degrade" => {
                let value = self.value("--degrade")?;
                self.generate.degrade = Some(DegradeRate::percent(parse_degrade(&value)?));
            }
            "--include-deprecated" => {
                self.generate.deprecated = DeprecatedFields::Include;
            }
            "--out" => {
                self.generate.out = Some(PathBuf::from(self.value("--out")?));
            }
            other => return Err(Error::UnknownArgument(other.to_owned())),
        }

        Ok(())
    }

    fn response_option(&mut self, flag: &str) -> Result<bool, Error> {
        match flag {
            "--respond" => {
                let value = self.value("--respond")?;
                self.generate.respond = Some(
                    ResponseProfile::from_name(&value)
                        .map_err(|error| Error::invalid("--respond", value, &error))?,
                );
            }
            "--seats" => {
                let value = self.value("--seats")?;
                let count: u8 = parse(&value, "--seats")?;
                self.generate.seats = Some(SeatCount::new(count));
            }
            "--bids-per-seat" => {
                let value = self.value("--bids-per-seat")?;
                let count: u8 = parse(&value, "--bids-per-seat")?;
                self.generate.bids_per_seat = Some(BidsPerSeat::new(count));
            }
            "--price" => {
                let value = self.value("--price")?;
                self.generate.price = Some(Price::cpm(parse(&value, "--price")?));
            }
            "--nbr" => {
                let value = self.value("--nbr")?;
                self.generate.nbr = Some(
                    Nbr::from_name(&value)
                        .map_err(|error| Error::invalid("--nbr", value, &error))?,
                );
            }
            "--response-degrade" => {
                let value = self.value("--response-degrade")?;
                self.generate.response_degrade = Some(DegradeRate::percent(parse_degrade(&value)?));
            }
            _ => return Ok(false),
        }

        Ok(true)
    }

    fn value(&mut self, flag: &'static str) -> Result<String, Error> {
        self.args.next().ok_or(Error::MissingValue(flag))
    }
}

fn validate_response_flags(generate: &Generate) -> Result<(), Error> {
    let bid_flag = if generate.seats.is_some() {
        Some("--seats")
    } else if generate.bids_per_seat.is_some() {
        Some("--bids-per-seat")
    } else if generate.price.is_some() {
        Some("--price")
    } else {
        None
    };

    let any_flag = bid_flag
        .or_else(|| generate.nbr.is_some().then_some("--nbr"))
        .or_else(|| generate.response_degrade.is_some().then_some("--response-degrade"));

    let Some(respond) = generate.respond else {
        return any_flag.map_or(Ok(()), |flag| Err(Error::ResponseFlagWithoutRespond(flag)));
    };

    if let Some(flag) = bid_flag
        && respond == ResponseProfile::NoBid
    {
        return Err(Error::ResponseFlagWithoutBids(flag));
    }

    if generate.nbr.is_some() && respond != ResponseProfile::NoBid {
        return Err(Error::NbrWithoutNoBid);
    }

    Ok(())
}

fn meta(argument: &str) -> Option<Command> {
    match argument {
        "--help" | "-h" => Some(Command::Help),
        "--version" | "-V" => Some(Command::Version),
        "--list-profiles" => Some(Command::ListProfiles),
        _ => None,
    }
}

fn parse<T>(value: &str, flag: &'static str) -> Result<T, Error>
where
    T: std::str::FromStr,
    T::Err: fmt::Display,
{
    value.parse::<T>().map_err(|error| Error::invalid(flag, value.to_owned(), &error))
}

/// Parses `5` or `5%` as a degrade percentage.
fn parse_degrade(value: &str) -> Result<u16, Error> {
    let digits = value.strip_suffix('%').unwrap_or(value);
    let percent: u16 =
        digits.parse().map_err(|error| Error::invalid("--degrade", value.to_owned(), &error))?;

    if percent > 100 {
        return Err(Error::invalid(
            "--degrade",
            value.to_owned(),
            &"a percentage between 0 and 100",
        ));
    }

    Ok(percent)
}

fn parse_corpus(mut args: impl Iterator<Item = String>) -> Result<Command, Error> {
    let mut directory = PathBuf::from(DEFAULT_CORPUS_DIR);
    let mut write = false;
    let mut verify = false;

    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--verify" => verify = true,
            "--write" => write = true,
            "--dir" => {
                directory = PathBuf::from(args.next().ok_or(Error::MissingValue("--dir"))?);
            }
            "--help" | "-h" => return Ok(Command::Help),
            other => return Err(Error::UnknownArgument(other.to_owned())),
        }
    }

    if write && verify {
        return Err(Error::ConflictingModes);
    }

    Ok(Command::Corpus(Corpus { dir: directory, write }))
}

/// What went wrong before a command could run.
#[derive(Debug)]
pub(crate) enum Error {
    /// A flag was not recognised.
    UnknownArgument(String),
    /// A flag that takes a value was the last argument.
    MissingValue(&'static str),
    /// A flag value could not be parsed.
    InvalidValue { flag: &'static str, value: Box<str>, reason: Box<str> },
    /// An argument was not valid UTF-8.
    NonUnicode,
    /// `--write` and `--verify` were given together.
    ConflictingModes,
    /// A response knob was given without `--respond`.
    ResponseFlagWithoutRespond(&'static str),
    /// A bid knob was given for a response that carries no bids.
    ResponseFlagWithoutBids(&'static str),
    /// `--nbr` was given for a profile that carries bids.
    NbrWithoutNoBid,
    /// The corpus on disk differs from the generator.
    CorpusMismatch(u32),
    /// A response profile cannot answer the request.
    Incompatible(Box<str>),
    /// The price knob would bid below a floor.
    PriceBelowFloor(Box<str>),
    /// The filesystem or a stream failed.
    Io(std::io::Error),
}

impl Error {
    fn invalid(flag: &'static str, value: String, reason: &impl fmt::Display) -> Self {
        Self::InvalidValue {
            flag,
            value: value.into_boxed_str(),
            reason: reason.to_string().into_boxed_str(),
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownArgument(argument) => write!(f, "unexpected argument `{argument}`"),
            Self::MissingValue(flag) => write!(f, "`{flag}` needs a value"),
            Self::InvalidValue { flag, value, reason } => {
                write!(f, "invalid value `{value}` for `{flag}`: {reason}")
            }
            Self::NonUnicode => f.write_str("arguments must be valid UTF-8"),
            Self::ConflictingModes => f.write_str("`--write` and `--verify` cannot be combined"),
            Self::ResponseFlagWithoutRespond(flag) => {
                write!(f, "`{flag}` applies to a bid response; add `--respond <NAME>`")
            }
            Self::ResponseFlagWithoutBids(flag) => {
                write!(f, "`{flag}` needs a response with bids; `--respond no_bid` has none")
            }
            Self::NbrWithoutNoBid => f.write_str("`--nbr` applies only to `--respond no_bid`"),
            Self::CorpusMismatch(count) => {
                write!(f, "{count} corpus fixtures differ from the generator")
            }
            Self::Incompatible(reason) | Self::PriceBelowFloor(reason) => f.write_str(reason),
            Self::Io(error) => write!(f, "{error}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use rtbgen::{
        BidsPerSeat, Consent, DegradeRate, DeprecatedFields, Nbr, Privacy, Profile,
        ResponseProfile, SeatCount, SpecVersion,
    };

    use super::{Command, Error};

    fn parse_command(args: &[&str]) -> Result<Command, Error> {
        Command::parse(args.iter().copied().map(String::from))
    }

    #[test]
    fn the_empty_command_generates_one_site_display() {
        let command = parse_command(&[]).ok();

        assert!(matches!(
            command,
            Some(Command::Generate(generate))
                if generate.profile == Profile::SiteDisplay
                    && generate.seed.into_inner() == 0
                    && generate.spec == SpecVersion::V26
                    && generate.count == 1
        ));
    }

    #[test]
    fn the_profile_and_spec_are_parsed() {
        let command = parse_command(&["--profile", "app_rewarded", "--spec", "2.5"]).ok();

        assert!(matches!(
            command,
            Some(Command::Generate(generate))
                if generate.profile == Profile::AppRewarded
                    && generate.spec == SpecVersion::V25
        ));
    }

    #[test]
    fn the_floor_and_currency_can_come_in_any_order() {
        let first = parse_command(&["--floor", "1.5", "--currency", "EUR"]).ok();
        let second = parse_command(&["--currency", "EUR", "--floor", "1.5"]).ok();

        let floor = |command: Option<Command>| match command {
            Some(Command::Generate(generate)) => generate.floor,
            _ => None,
        };

        let first = floor(first);
        let second = floor(second);

        assert_eq!(first, second);
        assert!(second.is_some());
    }

    #[test]
    fn the_degrade_rate_accepts_percent_and_a_bare_number() {
        let rate = |command: Option<Command>| match command {
            Some(Command::Generate(generate)) => generate.degrade.map(DegradeRate::basis_points),
            _ => None,
        };

        assert_eq!(rate(parse_command(&["--degrade", "5%"]).ok()), Some(500));
        assert_eq!(rate(parse_command(&["--degrade", "100"]).ok()), Some(10_000));
        assert_eq!(rate(parse_command(&["--degrade", "0"]).ok()), Some(0));
    }

    #[test]
    fn the_privacy_scenario_is_parsed_by_name() {
        let privacy = |command: Option<Command>| match command {
            Some(Command::Generate(generate)) => generate.privacy,
            _ => None,
        };

        assert_eq!(
            privacy(parse_command(&["--privacy", "gdpr_granted"]).ok()),
            Some(Privacy::Gdpr { consent: Consent::Granted })
        );
        assert_eq!(
            privacy(parse_command(&["--privacy", "gdpr_denied"]).ok()),
            Some(Privacy::Gdpr { consent: Consent::Denied })
        );
        assert_eq!(privacy(parse_command(&["--privacy", "coppa"]).ok()), Some(Privacy::Coppa));
    }

    #[test]
    fn a_bad_privacy_name_is_rejected() {
        for value in ["Coppa", "gdpr-granted", "unknown", ""] {
            assert!(
                matches!(parse_command(&["--privacy", value]), Err(Error::InvalidValue { .. })),
                "{value:?} was accepted"
            );
        }
    }

    #[test]
    fn a_bad_degrade_rate_is_rejected() {
        for value in ["101", "abc", "5%%", "-1", ""] {
            assert!(
                matches!(parse_command(&["--degrade", value]), Err(Error::InvalidValue { .. })),
                "{value:?} was accepted"
            );
        }
    }

    #[test]
    fn unknown_flags_and_bad_values_are_errors() {
        assert!(matches!(parse_command(&["--nonsense"]), Err(Error::UnknownArgument(_))));
        assert!(matches!(parse_command(&["--seed"]), Err(Error::MissingValue("--seed"))));
        assert!(matches!(
            parse_command(&["--profile", "AppRewarded"]),
            Err(Error::InvalidValue { .. })
        ));
    }

    #[test]
    fn the_deprecated_fields_flag_defaults_off_and_turns_on() {
        let deprecated = |command: Option<Command>| match command {
            Some(Command::Generate(generate)) => Some(generate.deprecated),
            _ => None,
        };

        assert_eq!(deprecated(parse_command(&[]).ok()), Some(DeprecatedFields::Omit));
        assert_eq!(
            deprecated(parse_command(&["--include-deprecated"]).ok()),
            Some(DeprecatedFields::Include)
        );
        assert!(matches!(
            parse_command(&["--include-deprecated", "--profile", "site_video"]),
            Ok(Command::Generate(generate))
                if generate.deprecated == DeprecatedFields::Include
                    && generate.profile == Profile::SiteVideo
        ));
    }

    #[test]
    fn the_corpus_subcommand_parses() {
        assert!(matches!(
            parse_command(&["corpus", "--verify"]),
            Ok(Command::Corpus(corpus)) if !corpus.write
        ));
        assert!(matches!(
            parse_command(&["corpus", "--write", "--dir", "x"]),
            Ok(Command::Corpus(corpus)) if corpus.write
        ));
        assert!(matches!(
            parse_command(&["corpus", "--write", "--verify"]),
            Err(Error::ConflictingModes)
        ));
    }

    #[test]
    fn the_response_flags_are_parsed() {
        let command = parse_command(&[
            "--respond",
            "multi_seat",
            "--seats",
            "3",
            "--bids-per-seat",
            "2",
            "--price",
            "2.5",
            "--response-degrade",
            "50%",
        ])
        .ok();

        assert!(matches!(
            command,
            Some(Command::Generate(generate))
                if generate.respond == Some(ResponseProfile::MultiSeat)
                    && generate.seats.map(SeatCount::count) == Some(3)
                    && generate.bids_per_seat.map(BidsPerSeat::count) == Some(2)
                    && generate.price.is_some()
                    && generate.nbr.is_none()
                    && generate.response_degrade.map(DegradeRate::basis_points) == Some(5_000)
        ));
    }

    #[test]
    fn the_no_bid_flags_are_parsed() {
        let command = parse_command(&["--respond", "no_bid", "--nbr", "known_spider"]).ok();

        assert!(matches!(
            command,
            Some(Command::Generate(generate))
                if generate.respond == Some(ResponseProfile::NoBid)
                    && generate.nbr == Some(Nbr::KNOWN_SPIDER)
        ));
    }

    #[test]
    fn every_nbr_name_is_accepted() {
        for (name, expected) in [
            ("unknown", Nbr::UNKNOWN),
            ("invalid_request", Nbr::INVALID_REQUEST),
            ("known_spider", Nbr::KNOWN_SPIDER),
        ] {
            let nbr = |command: Option<Command>| match command {
                Some(Command::Generate(generate)) => generate.nbr,
                _ => None,
            };

            assert_eq!(
                nbr(parse_command(&["--respond", "no_bid", "--nbr", name]).ok()),
                Some(expected)
            );
        }
    }

    #[test]
    fn bad_response_values_are_rejected() {
        for value in ["BannerBid", "banner-bid", "unknown", ""] {
            assert!(
                matches!(parse_command(&["--respond", value]), Err(Error::InvalidValue { .. })),
                "{value:?} was accepted as a response profile"
            );
        }
        for value in ["spider", "0", "unknown "] {
            assert!(
                matches!(parse_command(&["--nbr", value]), Err(Error::InvalidValue { .. })),
                "{value:?} was accepted as an nbr reason"
            );
        }
    }

    #[test]
    fn a_response_knob_without_respond_is_an_error() {
        let cases: [&[&str]; 5] = [
            &["--seats", "2"],
            &["--bids-per-seat", "2"],
            &["--price", "1.5"],
            &["--nbr", "unknown"],
            &["--response-degrade", "5"],
        ];

        for args in cases {
            assert!(
                matches!(parse_command(args), Err(Error::ResponseFlagWithoutRespond(_))),
                "{args:?} was accepted without `--respond`"
            );
        }
    }

    #[test]
    fn a_no_bid_reason_needs_the_no_bid_profile() {
        assert!(matches!(
            parse_command(&["--respond", "banner_bid", "--nbr", "unknown"]),
            Err(Error::NbrWithoutNoBid)
        ));
        assert!(matches!(
            parse_command(&["--respond", "no_bid", "--nbr", "unknown"]),
            Ok(Command::Generate(_))
        ));
    }

    #[test]
    fn a_bid_knob_needs_a_response_with_bids() {
        let cases: [&[&str]; 3] = [
            &["--respond", "no_bid", "--seats", "2"],
            &["--respond", "no_bid", "--bids-per-seat", "2"],
            &["--respond", "no_bid", "--price", "1.5"],
        ];

        for args in cases {
            assert!(
                matches!(parse_command(args), Err(Error::ResponseFlagWithoutBids(_))),
                "{args:?} was accepted for a no-bid response"
            );
        }
    }

    #[test]
    fn the_help_and_list_flags_short_circuit() {
        assert!(matches!(parse_command(&["--help"]), Ok(Command::Help)));
        assert!(matches!(
            parse_command(&["--profile", "pmp_deals", "--list-profiles"]),
            Ok(Command::ListProfiles)
        ));
    }
}

# rtbgen

[![crates.io](https://img.shields.io/crates/v/rtbgen.svg)](https://crates.io/crates/rtbgen)
[![docs.rs](https://img.shields.io/docsrs/rtbgen)](https://docs.rs/rtbgen)
[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

Deterministic OpenRTB 2.5/2.6 bid request generator for tests, fuzzing and load runs.
Generates wire JSON, not types, so it works with every OpenRTB crate.

```rust
use rtbgen::{Currency, Deals, Floor, ImpressionCount, Profile, Request, Seed};

let req = Request::builder(Profile::AppRewarded)
    .seed(Seed::new(42))
    .impressions_exact(ImpressionCount::new(2))
    .deals(Deals::new(3))
    .floor(Floor::cpm(1.50, Currency::USD))
    .build();

let json: String = req.to_json_string();
```

Same seed and config produce byte-identical output; the output is covered by a versioned
golden corpus. Every knob is a typed value, so `build()` cannot fail.

## Which call do I need?

| You want | Do this |
|---|---|
| A valid request for a test | `Request::builder(Profile::SiteDisplay).seed(Seed::new(1)).build()` |
| A specific shape (video, native, PMP, app, multi-impression) | pick the matching `Profile` |
| An OpenRTB 2.5 request | add `.spec(SpecVersion::V25)`; 2.6 is the default |
| A field the target revision deprecated | add `.deprecated_fields(DeprecatedFields::Include)`; the default writes its replacement |
| Several impressions | `.impressions_exact(ImpressionCount::new(2))`: an exact count in 1..=3, over a profile's default |
| A private marketplace | `.deals(Deals::new(3))`, on any profile |
| A bid floor | `.floor(Floor::cpm(1.50, Currency::USD))` |
| A GDPR or COPPA scenario | `.privacy(Privacy::Gdpr { consent: Consent::Granted })`, `.privacy(Privacy::Coppa)` |
| A request that violates the spec | `.degrade(DegradeRate::percent(5))` |
| An exact bug reproduction | keep the `Seed` in the test, not the JSON |
| Profiles as data | `Profile::from_name("app_rewarded")` and `Profile::ALL` |
| Requests for a load test | `rtbgen --profile app_rewarded --seed 42 --count 10000 --out ./req/` |
| Fuzzing where every byte matters | the `arbitrary` feature, then `Request::arbitrary(&mut Unstructured::new(bytes))` |
| Property tests that shrink | the `proptest` feature, then `rtbgen::proptest::request()` |
| Serializing through `serde` | the `serde` feature, then `serde_json::to_string(&request)` |
| Your own deterministic source | `Request::from_entropy(profile, spec, &mut source)` |
| A bid response for a request | `request.respond(ResponseProfile::DealBid, Seed::new(7))?.build()` |
| A request and a response from one seed | `pair(Profile::PmpDeals, ResponseProfile::DealBid, Seed::new(42))?` |

## Profiles

| Profile | Shape | Use for |
|---|---|---|
| `SiteDisplay` | site, banner | default web display |
| `SiteVideo` | site, video | pre-roll, outstream |
| `SiteNative` | site, native | native asset rules |
| `AppRewarded` | app, video | in-app rewarded |
| `AppBanner` | app, banner | in-app display |
| `PmpDeals` | site, banner + pmp | deal priority, deal floors |
| `MultiImp` | site, mixed media | multi-impression auctions, truncation (2..=3 imp by default) |
| `Sparse` | `id` + one banner `imp` | presence rules (missing device/site) |
| `Maximal` | every field the active policy allows | the largest valid request |

`Maximal` alternates `site` and `app` with the seed: OpenRTB forbids both at once, so the seed
chooses which supply source the request keeps. Every other field appears in either variant.

Fields a revision deprecated are omitted by default and replaced by the revision's own field:
an OpenRTB 2.6 video impression carries `imp.video.plcmt`, not the deprecated
`imp.video.placement`. Add `.deprecated_fields(DeprecatedFields::Include)` to emit the legacy
field next to its replacement, or pass `--include-deprecated` to the CLI. OpenRTB 2.5 has no
deprecated field in the model, so the policy does not change its bytes.

## Bid responses

A response is a function of a request, not a standalone document: its `id`, `impid`, `dealid`,
`cur`, `mtype` and dimensions are copied from the request, so it cannot name an impression or a
deal the request does not contain.

```rust
use rtbgen::{Profile, Request, ResponseProfile, Seed};

let request = Request::builder(Profile::PmpDeals).seed(Seed::new(42)).build();
let response = request
    .respond(ResponseProfile::DealBid, Seed::new(42))
    .expect("a deal bid answers a deal request")
    .build();

let json: String = response.to_json_string();
```

`pair(Profile, ResponseProfile, Seed)` builds both from one seed. The response has its own
entropy stream derived from the seed, so generating one never shifts a request byte.
`ResponseProfile::NoBid` fits every request and writes `nbr`; the seed draws one of `0`/`2`/`3`
unless `.no_bid_reason(Nbr::...)` fixes it. The other profiles return `IncompatibleResponse` when
the request cannot carry them, for example `VideoBid` on a banner-only request. Knobs: `.seats(SeatCount::new(2))`, `.bids_per_seat(BidsPerSeat::new(2))`,
`.price(Price::cpm(2.50))`, `.no_bid_reason(Nbr::KNOWN_SPIDER)` and
`.degrade(DegradeRate::percent(5))`. The price knob returns `PriceBelowFloor` when the value is
below the floor of an impression the response would bid on; a deliberately below-floor bid is
reachable only through `.degrade(...)`.

| Response profile | Requires | Writes |
|---|---|---|
| `BannerBid` | a banner impression | `mtype=1`, an HTML `adm` |
| `VideoBid` | a video impression | `mtype=2`, `protocol=3`, a VAST 3.0 stub whose `<Duration>` matches `Bid.dur` under 2.6 |
| `NativeBid` | a native impression | `mtype=4`, a native JSON `adm` |
| `DealBid` | a `pmp` with deals | `dealid`, the deal media |
| `MultiSeat` | at least two impressions | bids split across seats |
| `NoBid` | any request | `nbr`, no `seatbid` |
| `MaximalResponse` | any request | every field the revision allows |

`ResponseMutation` is the response-side `degrade` set: a price as a string, negative or below the
impression floor, an `impid` or `dealid` outside the request, a currency the request does not
advertise, a mismatched `mtype`, a missing `adm`, duplicate bid ids, `nbr` beside `seatbid`, a
width not from the request and an invalid `nurl`. It is separate from the request `Mutation` so
the request mutation selection does not change.

## Privacy

`regs`, `user.consent` and `regs.gpp` are not drawn independently: one `Privacy` scenario owns
all of them, so the request cannot claim `gdpr=1` from the USA or send a GPP string that differs
from `user.consent`. For every profile that draws a request body (all except `Sparse` and
`Maximal`), the seed draws a scenario (no regulation, GDPR granted/denied/without consent, GDPR
disabled, or COPPA); `.privacy()` replaces it on any profile. The CLI takes the same names:
`--privacy gdpr_granted`, `--privacy coppa`, and so on.

- `Privacy::Gdpr { consent }` emits a syntactically valid TCF v2.2 TC string
  (`TcfPolicyVersion=4`, `IsServiceSpecific=1`, a terminated vendor section; `CmpId=0` marks it
  as a synthetic fixture), the matching `regs.gpp` and `gpp_sid`, and a location in the EU/UK.
  Under `OpenRTB` 2.5 the first-class fields do not exist, so the TC string and the flag travel
  in `user.ext.consent` and `regs.ext.gdpr`, the legacy locations 2.6 promoted. A denied string
  carries no storage identifiers: `device.ifa`, `user.id` and `user.buyeruid` are absent.
- `Privacy::Coppa` emits `coppa=1` with a US location, no `user`, no `device.ifa`, no
  `device.ip` and no precise location.
- `Privacy::GdprWithoutConsent` is `gdpr=1` with no TC string, the case a bidder must handle;
  it carries no storage identifiers. Under 2.5 the flag is in `regs.ext.gdpr`.
- `Privacy::GdprDisabled` and `Privacy::None` use non-EU locations on profiles with a device; the legacy
  `regs.ext.us_privacy` string appears only for a US request. `Privacy::ALL`, `name()` and
  `from_name()` are the stable set used by the CLI and the corpus manifest.

Locations carry their real UTC offset, region and UN/LOCODE, and the language follows the
country.

## Malformed requests

Parsers fail on real traffic, not only on valid fixtures. `.degrade(DegradeRate::percent(5))`
gives about one request in twenty **exactly one** deliberate OpenRTB violation; the other
requests keep the profile's bytes. `percent(0)` is byte-identical to not calling the knob, and
`percent(100)` always mutates. The mutation is drawn from the seed, so a seed and a rate
reproduce the same defect, and the document is always valid JSON.

| Mutation | What it breaks |
|---|---|
| `at` 0, 5 or 499 | auction-type code bounds |
| `bidfloor` as `"1.50"` | money typing |
| `bidfloorcur` `"RUR"`, `"usd"` or `""` | currency validation |
| `device.ip` as IPv6 | address family |
| `id` empty, blank or non-ASCII | empty vs blank id, byte length in parsers |
| `site` and `app` together | mutually exclusive supply sources |
| 4..=10 and 10 000 impressions | impression cap and oversized body |
| duplicate `imp[].id` | impression-id uniqueness |
| `tmax` 120000, 0 or absent | deadline cap and "zero = no deadline" |
| `user` without `consent`, or `consent` with a dot | presence rules and TCF decoding |
| negative or missing `banner.w`/`banner.h` | banner size |
| deeply nested `ext` | raw-JSON handling |
| `cur` as `"USD"` or `["US1"]` | list typing and currency validation |

`Mutation::ALL` is the closed set, and `request.mutation()` returns the one defect a request
carries. A mutation never breaks JSON: it breaks OpenRTB.

## Parser check

The mutation table was measured, not guessed. On 2026-11-29, `rtbgen` 0.2.0 generated 180
requests (nine profiles, both revisions, ten seeds each) and one accepted baseline per mutation
and implementation, searched over seeds 0..=499. Each implementation below parsed every request;
a mutation counts as detected only when its baseline was **accepted** before the mutation and
**rejected** after it.

| Implementation | Version | Valid requests accepted | Defects detected |
|---|---|---|---|
| [`rtblint-core`](https://crates.io/crates/rtblint-core) | 0.14.8 | 170/180 | 7/28 |
| [`openrtb26`](https://crates.io/crates/openrtb26) | 0.1.1 | 180/180 | 2/28 |
| [`iab-specs-openrtb`](https://crates.io/crates/iab-specs-openrtb) | 0.5.1 | 132/180 | 2/28 |
| [`openrtb`](https://crates.io/crates/openrtb) | 0.2.1 | 10/180 | 4/26 |

Read the table as a map of the layer each tool checks:

- `rtblint-core` is the only one that rejects `at: 0/5/499`, `bidfloor` as a string, both
  `site` and `app`, `tmax: 0` and `cur` as a string. It warns on, but accepts, `"usd"`/`""`
  in `bidfloorcur`, an implausible `tmax`, a malformed currency code and a missing or dotted
  `consent`. It is silent on IPv6 in `device.ip`, duplicate impression ids, an empty request
  id, a negative banner width and the three geo code formats.
- The serde parsers catch a wrong JSON type (`"1.50"` as money, `"USD"` instead of `["USD"]`)
  and little else. `openrtb26` accepts every request; `iab-specs-openrtb` adds two type checks;
  `openrtb` also rejects a missing `tmax` and a negative banner size.
- `rtblint-core` rejects 10 of the 180 valid requests only because version 0.14.8 knows OpenRTB
  2.6-202606: the 10 `maximal` 2.6 requests use Supply Chain 1.1 from 2.6-202611 (`complete: 2`,
  `ver: "1.1"`), so it rejects the new `complete` value and warns about the version. The gap is
  the parser's catalog, not the document. The gaps in its detection column are the semantic
  checks listed above, not missing fields.
- `openrtb` 0.2.1 rejects 170 of the 180 valid requests because its `User.data` has no serde
  default; its detection column covers the 26 mutations whose baseline it could parse.
  `iab-specs-openrtb` 0.5.1 reads nested `ext` and `pmp` as `Vec<u8>`, so map-valued extensions
  fail there regardless of validity.

This matrix is why 0.1.0 emits `device.ifa` (not `idfa`), a native request at the root,
`skipmin`/`skipafter`/`gpp_sid` only with their parent field, and `source.schain` only under 2.6.
The same release follows Supply Chain 1.1 (`ver: "1.1"`, `complete: 2`) under 2.6.

### Bid responses

The same procedure was run on responses on 2026-11-29: 140 bid responses (seven response
profiles, both revisions, ten seeds each), each answering the request profile it belongs to
(`site_display`→`banner_bid`, `site_video`→`video_bid`, `site_native`→`native_bid`,
`pmp_deals`→`deal_bid`, `multi_imp`→`multi_seat`, `sparse`→`no_bid`, `maximal`→`maximal_response`).
Every response mutation got one accepted baseline, searched over seeds 0..=499 under 2.6.

| Implementation | Version | Valid responses accepted | Defects detected |
|---|---|---|---|
| [`rtblint-core`](https://crates.io/crates/rtblint-core) (response) | 0.14.8 | 140/140 | 2/13 |
| [`rtblint-core`](https://crates.io/crates/rtblint-core) (response **and** its request) | 0.14.8 | 140/140 | 5/13 |
| [`openrtb26`](https://crates.io/crates/openrtb26) | 0.1.1 | 140/140 | 1/13 |
| [`iab-specs-openrtb`](https://crates.io/crates/iab-specs-openrtb) | 0.5.1 | 120/140 | 1/13 |
| [`openrtb`](https://crates.io/crates/openrtb) | 0.2.1 | 140/140 | 1/13 |

Read the rows the same way:

- `rtblint-core` (both modes), `openrtb26` and `openrtb` accept all 140 responses, under both
  revisions. `iab-specs-openrtb` loses the 20 `maximal_response` documents for the `ext` reason
  above (a map where it expects bytes), not for a response field.
- A single document can only be checked against its own shape, so a response validator catches
  `price` as a string and, in `rtblint-core`, a no-bid without `nbr`. The fields that make a
  response an *answer* need the request: only the pair check rejects an `impid` outside the
  request, a `cur` the request does not advertise and an `mtype` that contradicts the impression.
- No implementation catches a negative `price`, a `dealid` outside the private marketplace,
  duplicate `bid.id`, `nbr` beside `seatbid`, an omitted `adm`, a `w` from nowhere, a malformed
  `nurl`, a price below the impression floor, a `protocol` that contradicts the `adm` version and
  the impression's `protocols`, or a creative `dur` outside
  `imp.video.minduration..=maxduration`. Those are exchange business rules, and that is why
  `degrade` exists: each one is a test case for the layer above the parser.

The matrix changed two response bytes before release. `nurl` and `burl` now carry
`${AUCTION_PRICE}`, because a win or billing notice without the macro cannot report the clearing
price, and the native `adm` now answers the assets the request marks `required` instead of always
sending a title-only creative. Both were rejected only by the pair check, which is the argument
for running it.

Two more inconsistencies were invisible to every implementation and were fixed by reading a
request next to its response: `protocol` said VAST 4.0 while the `adm` declared 3.0, and the
creative ran 15 seconds for an impression whose `minduration` was 30. A bid now answers with
`protocol: 3` and with the shortest length the impression accepts, the `adm` states that same
length, and the pair test asserts both rules.

Both tables are reproducible: run
`cargo run --release --manifest-path ci/parser-matrix/Cargo.toml`. The tool is a standalone
workspace, so the four parser crates never reach `crates/rtbgen` or a consumer's
`cargo add rtbgen`.

## Determinism

Same seed + same config + same `rtbgen` version ⇒ byte-identical output, including the mutation
a degraded request carries. The PRNG is `rtbgen`'s own (not `rand`, whose algorithm is not
guaranteed stable across versions), key order is fixed, and `corpus/v2/` is checked in and
verified by the test suite.

**Changing the bytes of existing output is a semver-major change.**

The corpus lives in [`crates/rtbgen/corpus/v2`](https://github.com/rsbid/rtbgen/tree/main/crates/rtbgen/corpus/v2): `manifest.toml` names
every entry and the JSON files are the bytes. Regenerate them with `rtbgen corpus --write`;
never edit them by hand. `corpus/v1/` is the frozen 0.1.x contract: 0.2.0 changed some request
bytes, so it added a new contract instead of rewriting the published one.

## Fuzzing and property tests

With the `arbitrary` feature, any byte slice becomes one request. The adapter also draws a
degrade rate, so a fuzz target covers malformed input as well as valid requests:

```rust
use arbitrary::{Arbitrary, Unstructured};

let mut input = Unstructured::new(bytes);
let request = rtbgen::Request::arbitrary(&mut input)?;
```

With the `proptest` feature, the strategy shrinks on the typed knobs:

```rust
proptest! {
    #[test]
    fn every_request_is_valid(request in rtbgen::proptest::request()) {
        let json = request.to_json_string();
        // parse and assert
    }
}
```

With the `serde` feature, `serde_json::to_string(&request)` is byte-identical to
`request.to_json_string()`. `Serialize` targets `serde_json`: it embeds the writer's JSON as a
raw value, which only `serde_json` understands; another serializer sees a private marker, not the
request object. For your own deterministic source, implement `rtbgen::Entropy` and
call `rtbgen::Request::from_entropy(profile, spec, &mut source)`; such a request has no seed.

## Add to your AGENTS.md

If an agent writes tests in your repository, put this in its context:

```md
## OpenRTB tests
Fixtures are generated with `rtbgen` (dev-dependency); never hand-write bid-request JSON.
`Request::builder(Profile::X).seed(Seed::new(42)).build().to_json_string()`
The output is byte-stable; do not sort keys or post-process it.
```

## Installation

```toml
[dev-dependencies]
rtbgen = "0.2"
```

`to_json_string` needs the default `alloc` feature. `default-features = false` gives a `no_std`
writer: `write_json(&mut impl fmt::Write)`. The core has no unconditional runtime dependencies.

Optional features add adapters, never new bytes:

```toml
rtbgen = { version = "0.2", features = ["arbitrary", "proptest", "serde"] }
```

| Feature | Adds |
|---|---|
| `arbitrary` | `arbitrary::Arbitrary for Request`: every byte slice becomes one valid request |
| `proptest` | `rtbgen::proptest::request()`: a strategy that shrinks on the typed knobs |
| `serde` | `serde::Serialize for Request` and `for Response` for `serde_json`: `to_string` equals `to_json_string`; other formats are not supported |

## Command line

```text
rtbgen --profile app_rewarded --seed 42 --count 10000 --out ./requests/
rtbgen --profile pmp_deals --spec 2.5 --seed 42
rtbgen --profile site_display --seed 42 --count 100 --degrade 5% --out ./malformed/
rtbgen --profile site_video --seed 42 --include-deprecated
rtbgen --profile pmp_deals --seed 42 --respond deal_bid --out ./pairs/
rtbgen --profile site_display --seed 42 --respond banner_bid --seats 2 --bids-per-seat 2
rtbgen --list-profiles
rtbgen corpus --verify
```

`--count` increments the seed for each request, so one seed still reproduces the whole series.
`--out` writes `request-NNNNNN.json` files (and `response-NNNNNN.json` with `--respond`); without
it the documents go to stdout, one per line. `--list-profiles` prints the kind of every request
and response profile.

`--respond` needs a request profile that can carry the response: `video_bid` wants
`--profile site_video`, `native_bid` wants `site_native`, `deal_bid` wants `pmp_deals` and
`multi_seat` wants `multi_imp`. The default `site_display` carries `banner_bid` and `no_bid`; an
incompatible pair exits non-zero and names the profile to add.

## Roadmap

0.1.0 is the first public release: the request profiles, the `degrade` knob, the privacy
scenarios and the adapters, over a wire format that tracks OpenRTB 2.6-202611 and the code lists
verified by the parser matrix. 0.2.0 adds bid responses, checked by the same matrix. The next
release adds native placements.

After a period without behaviour changes, 1.0 freezes the API and the bytes. `corpus/v2` is the
current byte contract: it covers every `(spec, profile, seed, knobs)` tuple a profile can
produce, so a later change to emitted bytes ships `corpus/v3` and a breaking minor. `corpus/v1`
stays as the frozen 0.1.x contract.

## License

MIT OR Apache-2.0.

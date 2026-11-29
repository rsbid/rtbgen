# Parser matrix

The measurement tool behind the "Parser check" tables in [`README.md`](../../README.md).

It generates the documented set of bid requests and bid responses, feeds each one to the parser
implementations the README names, and reports two numbers per implementation:

- **accepted**: how many valid documents it parsed;
- **detected**: how many mutations it rejected, counting only mutations whose clean baseline it
  accepted first.

Requests are measured with `rtblint-core`, `openrtb26`, `iab-specs-openrtb` and `openrtb`.
Responses add a fifth row, `rtblint-core` validating the response against the request it answers.

`iab-specs-openrtb`'s request model is instantiated with `serde_json::Value` as its extension
type: the default `Vec<u8>` cannot hold the map-valued `ext` every profile writes, and the root
document would be rejected for a reason unrelated to the fields under test. The response model
keeps the default, which is why only `maximal_response` loses documents there. Nested extension
points that are not generic over the type — `imp.pmp` and `native.ext` — stay `Vec<u8>`, so the
profiles that carry them still fail.

```bash
cargo run --release --manifest-path ci/parser-matrix/Cargo.toml
```

The run needs the network the first time (four parser crates) and takes seconds afterwards. It is
**not part of CI**: the harness is run when the matrix is re-measured, and the tables are copied
into the README by hand with the date of the run.

## Why it is a separate workspace

The tool depends on `rtblint-core`, `openrtb26`, `iab-specs-openrtb` and `openrtb`. They must never
reach `crates/rtbgen`: the core stays dependency-free, and `cargo test --workspace` stays a
seconds-long run. The `[workspace]` table in `Cargo.toml` keeps this crate out of the repository
workspace, so `cargo add rtbgen` never sees it.

## Adding a mutation

A new `Mutation` or `ResponseMutation` is measured automatically, but the README prose ("read the
rows…") may need a line: run the tool and see which implementation catches it. A mutation that no
parser catches is not a bug — it is a business rule, and it is the point of `degrade`.

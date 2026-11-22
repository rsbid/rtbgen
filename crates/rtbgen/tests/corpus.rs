//! Corpus verification: the committed bytes must equal the generator output.

#![expect(clippy::expect_used, reason = "in tests a panic = a failed test")]

use std::fs;
use std::path::Path;

use rtbgen::corpus::{self, CorpusEntry};
use rtbgen::{
    DegradeRate, DeprecatedFields, Mutation, Privacy, Profile, ResponseProfile, Seed, SpecVersion,
};
use serde_json::Value;

#[test]
fn corpus_matches_generator() {
    for entry in corpus::ALL {
        let path = path_of(*entry);
        let expected = fs::read_to_string(&path).expect("the corpus file exists");
        let actual = entry.request().to_json_string();

        assert_eq!(actual, expected, "{} differs from the generator", entry.name());

        let value: Value = serde_json::from_str(&actual).expect("a corpus file is valid JSON");
        assert!(value.pointer("/id").is_some(), "{} has no id", entry.name());
    }

    for entry in corpus::RESPONSES {
        let path = path_of_response(entry);
        let expected = fs::read_to_string(&path).expect("the response corpus file exists");
        let response = entry.try_response().expect("a corpus response is compatible");
        let actual = response.to_json_string();

        assert_eq!(actual, expected, "{} differs from the generator", entry.name());

        let value: Value = serde_json::from_str(&actual).expect("a response file is valid JSON");
        assert!(value.pointer("/id").is_some(), "{} has no id", entry.name());
    }
}

#[test]
fn the_manifest_lists_every_entry_and_nothing_else() {
    let manifest = parse_manifest();
    assert_eq!(manifest.len(), corpus::ALL.len(), "the manifest size differs");

    for entry in corpus::ALL {
        let listed = manifest
            .iter()
            .find(|listed| listed.name == entry.name())
            .expect("every corpus entry is listed in the manifest");

        assert_eq!(listed.spec, entry.spec().name(), "{}", entry.name());
        assert_eq!(listed.profile, entry.profile().name(), "{}", entry.name());
        assert_eq!(listed.seed, entry.seed().into_inner(), "{}", entry.name());
        assert_eq!(listed.knobs & 1 != 0, entry.impressions().is_some(), "{}", entry.name());
        assert_eq!(listed.knobs & 2 != 0, entry.deals().is_some(), "{}", entry.name());
        assert_eq!(listed.knobs & 4 != 0, entry.floor().is_some(), "{}", entry.name());
        assert_eq!(listed.knobs & 8 != 0, entry.privacy().is_some(), "{}", entry.name());
        assert_eq!(
            listed.privacy.as_deref(),
            entry.privacy().map(Privacy::name),
            "{}",
            entry.name()
        );
        let include_deprecated = entry.deprecated() != DeprecatedFields::Omit;
        assert_eq!(listed.knobs & 16 != 0, include_deprecated, "{}", entry.name());
        let expected_deprecated = include_deprecated.then(|| entry.deprecated().name());
        assert_eq!(listed.deprecated.as_deref(), expected_deprecated, "{}", entry.name());
        let expected_degrade = listed.degrade.map_or(DegradeRate::OFF, DegradeRate::percent);
        assert_eq!(expected_degrade, entry.degrade(), "{}", entry.name());

        let mutation = entry.request().mutation();
        assert_eq!(listed.mutation.as_deref(), mutation.map(Mutation::name), "{}", entry.name());
    }
}

#[test]
fn the_corpus_directory_has_no_orphans() {
    let directory = Path::new(corpus::DIR);
    let mut files = Vec::new();

    for entry in fs::read_dir(directory).expect("the corpus directory exists") {
        let entry = entry.expect("a readable directory entry");
        let name = entry.file_name();
        let name = name.to_string_lossy();

        if name.ends_with(".json") {
            files.push(name.trim_end_matches(".json").to_owned());
        }
    }

    assert_eq!(
        files.len(),
        corpus::ALL.len() + corpus::RESPONSES.len(),
        "an orphaned fixture exists"
    );

    for name in &files {
        assert!(
            corpus::ALL.iter().any(|entry| entry.name() == name)
                || corpus::RESPONSES.iter().any(|entry| entry.name() == name),
            "{name}.json is not listed in the corpus"
        );
    }
}

fn path_of(entry: CorpusEntry) -> std::path::PathBuf {
    Path::new(corpus::DIR).join(std::format!("{}.json", entry.name()))
}

fn path_of_response(entry: &corpus::ResponseEntry) -> std::path::PathBuf {
    Path::new(corpus::DIR).join(std::format!("{}.json", entry.name()))
}

struct Listed {
    name: String,
    spec: String,
    profile: String,
    seed: u64,
    /// Bit set: 1 = impressions, 2 = deals, 4 = floor, 8 = privacy,
    /// 16 = deprecated fields.
    knobs: u8,
    privacy: Option<String>,
    deprecated: Option<String>,
    degrade: Option<u16>,
    mutation: Option<String>,
}

fn parse_manifest() -> Vec<Listed> {
    let text = fs::read_to_string(Path::new(corpus::DIR).join("manifest.toml"))
        .expect("the corpus manifest exists");
    let mut listed = Vec::new();
    let mut current: Option<Listed> = None;
    let mut in_response = false;

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("version") {
            continue;
        }
        if line == "[[request]]" {
            if let Some(entry) = current.take() {
                listed.push(entry);
            }
            in_response = false;
            current = Some(Listed {
                name: String::new(),
                spec: String::new(),
                profile: String::new(),
                seed: 0,
                knobs: 0,
                privacy: None,
                deprecated: None,
                degrade: None,
                mutation: None,
            });
            continue;
        }
        if line == "[[response]]" {
            if let Some(entry) = current.take() {
                listed.push(entry);
            }
            in_response = true;
            continue;
        }
        if in_response {
            continue;
        }

        let Some((key, value)) = line.split_once(" = ") else {
            continue;
        };
        let value = value.trim_matches('"');
        let entry = current.as_mut().expect("a key belongs to a request");

        match key {
            "name" => value.clone_into(&mut entry.name),
            "spec" => value.clone_into(&mut entry.spec),
            "profile" => value.clone_into(&mut entry.profile),
            "seed" => entry.seed = value.parse().expect("the manifest seed is a u64"),
            "impressions" => entry.knobs |= 1,
            "deals" => entry.knobs |= 2,
            "floor_cpm" => entry.knobs |= 4,
            "privacy" => {
                entry.knobs |= 8;
                entry.privacy = Some(value.to_owned());
            }
            "deprecated_fields" => {
                entry.knobs |= 16;
                entry.deprecated = Some(value.to_owned());
            }
            "degrade" => entry.degrade = Some(value.parse().expect("a degrade percentage")),
            "mutation" => entry.mutation = Some(value.to_owned()),
            _ => {}
        }
    }

    if let Some(entry) = current.take() {
        listed.push(entry);
    }

    listed
}

#[test]
fn every_spec_version_and_profile_has_a_golden() {
    for profile in Profile::ALL {
        for spec in SpecVersion::ALL {
            assert!(
                corpus::ALL.iter().any(|entry| entry.profile() == profile && entry.spec() == spec),
                "{profile} has no {spec} golden"
            );
        }
    }
}

#[test]
fn every_response_profile_and_spec_has_a_golden() {
    for profile in ResponseProfile::ALL {
        for spec in SpecVersion::ALL {
            assert!(
                corpus::RESPONSES
                    .iter()
                    .any(|entry| { entry.profile() == profile && entry.request().spec() == spec }),
                "{profile} has no {spec} response golden"
            );
        }
    }
}

#[test]
fn every_response_entry_names_an_existing_request() {
    for entry in corpus::RESPONSES {
        assert!(
            corpus::ALL.iter().any(|request| request.name() == entry.request().name()),
            "{} names a request that is not in the corpus",
            entry.name()
        );
        assert!(entry.try_response().is_ok(), "{} is incompatible", entry.name());
    }
}

#[test]
fn the_seed_alone_reproduces_a_corpus_entry() {
    let entry = corpus::ALL
        .iter()
        .find(|entry| entry.name() == "site_display-v26-42")
        .expect("the canonical site_display entry exists");

    let rebuilt =
        rtbgen::Request::builder(Profile::SiteDisplay).seed(Seed::new(42)).build().to_json_string();

    assert_eq!(rebuilt, entry.request().to_json_string());
}

#![expect(clippy::expect_used, reason = "in tests a panic = a failed test")]

extern crate std;

use std::string::String;

use serde_json::Value;

use super::{Banner, BannerList, Currencies, RequestModel, WireCurrency, WireId, WireNumber};
use crate::ids::RequestId;
use crate::raw::RawJson;
use crate::version::SpecVersion;
use crate::write::{object, request};

fn render(model: &RequestModel, spec: SpecVersion) -> String {
    let mut out = String::new();
    request(&mut out, model, spec).expect("a String sink cannot fail");
    out
}

fn maximal_value() -> Value {
    serde_json::from_str(&render(
        &RequestModel::maximal(RequestId::from_seed(crate::seed::Seed::new(42))),
        SpecVersion::V26,
    ))
    .expect("the writer must emit valid JSON")
}

#[test]
fn maximal_top_level_is_ordered_and_complete() {
    let json = render(
        &RequestModel::maximal(RequestId::from_seed(crate::seed::Seed::new(42))),
        SpecVersion::V26,
    );

    assert!(json.starts_with(r#"{"id":"req-000042","imp":["#));
    assert!(!json.contains('\n'));

    let value = maximal_value();
    assert_eq!(value.pointer("/id").and_then(Value::as_str), Some("req-000042"));
    assert_eq!(value.pointer("/at").and_then(Value::as_u64), Some(2));
    assert_eq!(value.pointer("/tmax").and_then(Value::as_u64), Some(1_000));
    assert_eq!(value.pointer("/cur/0").and_then(Value::as_str), Some("USD"));
    assert_eq!(value.pointer("/bcat/0").and_then(Value::as_str), Some("IAB1"));
    assert_eq!(value.pointer("/badv/0").and_then(Value::as_str), Some("bad.example"));
    assert_eq!(value.pointer("/bapp/0").and_then(Value::as_str), Some("bad.app"));
    assert_eq!(value.pointer("/ext/k").and_then(Value::as_u64), Some(1));
}

#[test]
fn maximal_imp_is_complete() {
    let value = maximal_value();

    assert_eq!(value.pointer("/imp/0/id").and_then(Value::as_str), Some("1"));
    assert_eq!(value.pointer("/imp/0/banner/w").and_then(Value::as_u64), Some(300));
    assert_eq!(value.pointer("/imp/0/banner/id").and_then(Value::as_str), Some("b7"));
    assert_eq!(
        value.pointer("/imp/0/video/companionad/0/mimes/0").and_then(Value::as_str),
        Some("image/jpeg")
    );
    assert_eq!(value.pointer("/imp/0/video/startdelay").and_then(Value::as_i64), Some(-1));
    assert_eq!(value.pointer("/imp/0/video/placement").and_then(Value::as_u64), Some(1));
    assert_eq!(value.pointer("/imp/0/video/plcmt").and_then(Value::as_u64), Some(1));
    assert_eq!(
        value.pointer("/imp/0/native/request").and_then(Value::as_str),
        Some(r#"{"ver":"1.2","assets":[{"id":1,"required":1,"title":{"len":80}}]}"#)
    );
    assert_eq!(value.pointer("/imp/0/bidfloor"), Some(&serde_json::json!(1.5_f64)));
    assert_eq!(value.pointer("/imp/0/pmp/deals/0/id").and_then(Value::as_str), Some("deal-1"));
    assert_eq!(value.pointer("/imp/0/ext/k").and_then(Value::as_u64), Some(1));
}

#[test]
fn maximal_party_is_complete() {
    let value = maximal_value();

    assert_eq!(value.pointer("/site/id").and_then(Value::as_str), Some("site-1"));
    assert_eq!(value.pointer("/site/publisher/id").and_then(Value::as_str), Some("pub-2"));
    assert_eq!(value.pointer("/site/ref").and_then(Value::as_str), Some("https://search.example/"));
    assert_eq!(value.pointer("/app/bundle").and_then(Value::as_str), Some("com.example.app"));
    assert_eq!(value.pointer("/device/geo/country").and_then(Value::as_str), Some("DEU"));
    assert_eq!(value.pointer("/device/geo/region").and_then(Value::as_str), Some("DE-BE"));
    assert_eq!(value.pointer("/device/geo/city").and_then(Value::as_str), Some("DEBER"));
    assert_eq!(value.pointer("/device/geo/utcoffset").and_then(Value::as_i64), Some(60));
    assert_eq!(value.pointer("/user/id").and_then(Value::as_str), Some("u4"));
    assert_eq!(value.pointer("/user/buyeruid").and_then(Value::as_str), Some("buyer-5"));
}

#[test]
fn maximal_context_is_complete() {
    let value = maximal_value();

    assert_eq!(
        value.pointer("/user/consent").and_then(Value::as_str),
        Some(crate::privacy::TCF_CONSENT_GRANTED)
    );
    assert_eq!(value.pointer("/source/pchain").and_then(Value::as_str), Some("XYZ01234:ABCD56789"));
    assert_eq!(
        value.pointer("/source/schain/ver").and_then(Value::as_str),
        Some("1.1"),
        "Supply Chain 1.1 is the current revision"
    );
    assert_eq!(
        value.pointer("/source/schain/complete").and_then(Value::as_u64),
        Some(2),
        "a fully known chain is payment and non-payment complete"
    );
    assert_eq!(value.pointer("/source/schain/nodes/0/hp").and_then(Value::as_u64), Some(1));
    assert!(
        value.pointer("/source/schain/nodes/0/n").is_none(),
        "OpenRTB 2.6 defines no `n` attribute on SupplyChainNode"
    );
    assert_eq!(value.pointer("/regs/gpp_sid/0").and_then(Value::as_u64), Some(2));
    assert_eq!(value.pointer("/regs/ext/k").and_then(Value::as_u64), Some(1));
}

#[test]
fn v25_is_v26_without_the_26_only_fields() {
    let v26_json = render(
        &RequestModel::maximal(RequestId::from_seed(crate::seed::Seed::new(42))),
        SpecVersion::V26,
    );
    let v25_json = render(
        &RequestModel::maximal(RequestId::from_seed(crate::seed::Seed::new(42))),
        SpecVersion::V25,
    );

    let v26: Value = serde_json::from_str(&v26_json).expect("V26 is valid JSON");
    let mut v25: Value = serde_json::from_str(&v25_json).expect("V25 is valid JSON");

    // 2.6-only first-class fields are absent from the 2.5 document.
    for path in [
        "/imp/0/rwdd",
        "/imp/0/ssai",
        "/imp/0/video/plcmt",
        "/user/consent",
        "/regs/gdpr",
        "/regs/gpp",
        "/regs/gpp_sid",
        "/source/schain",
    ] {
        assert!(v25.pointer(path).is_none(), "{path} leaked into V25");
    }

    assert!(v25.pointer("/imp/0/video/placement").is_some(), "2.5 lost the legacy placement");

    // The same signals travel in `ext` under 2.5, where 2.6 promoted them.
    assert_eq!(
        v25.pointer("/user/ext/consent").and_then(Value::as_str),
        Some(crate::privacy::TCF_CONSENT_GRANTED)
    );
    assert_eq!(v25.pointer("/regs/ext/gdpr").and_then(Value::as_u64), Some(1));
    assert_eq!(
        v25.pointer("/source/pchain").and_then(Value::as_str),
        Some("XYZ01234:ABCD56789"),
        "pchain exists in OpenRTB 2.5 and must survive the V25 downgrade"
    );

    let mut expected = v26;

    for path in [
        "/imp/0/rwdd",
        "/imp/0/ssai",
        "/imp/0/video/plcmt",
        "/user/consent",
        "/regs/gdpr",
        "/regs/gpp",
        "/regs/gpp_sid",
        "/source/schain",
    ] {
        assert!(remove_path(&mut expected, path), "{path} was not present");
    }

    // `ext` differs by design: the 2.5 document carries the legacy signals there.
    for path in ["/user/ext", "/regs/ext"] {
        assert!(remove_path(&mut expected, path), "{path} was not present in V26");
        assert!(remove_path(&mut v25, path), "{path} was not present in V25");
    }

    assert_eq!(expected, v25);
}

#[test]
fn raw_wire_unions_stay_valid_json() {
    let mut model = RequestModel::maximal(RequestId::from_seed(crate::seed::Seed::new(42)));
    model.set_id(WireId::Literal("req-\"quoted\""));
    model.set_cur(Currencies::Text("USD"));

    let imp = model.impressions_mut().first_mut().expect("the maximal model has an impression");
    imp.set_id(WireId::Literal("imp-\u{1f3af}"));
    imp.set_bidfloor(Some(WireNumber::Text("1.50")));
    imp.set_bidfloorcur(Some(WireCurrency::Text("usd")));
    if let Some(banner) = imp.banner_mut() {
        banner.set_w(Some(-1_i32));
        banner.set_h(None);
    }

    let value: Value =
        serde_json::from_str(&render(&model, SpecVersion::V26)).expect("the writer emits JSON");

    assert_eq!(value.pointer("/id").and_then(Value::as_str), Some("req-\"quoted\""));
    assert_eq!(value.pointer("/imp/0/id").and_then(Value::as_str), Some("imp-\u{1f3af}"));
    assert_eq!(value.pointer("/imp/0/bidfloor").and_then(Value::as_str), Some("1.50"));
    assert_eq!(value.pointer("/imp/0/bidfloorcur").and_then(Value::as_str), Some("usd"));
    assert_eq!(value.pointer("/imp/0/banner/w").and_then(Value::as_i64), Some(-1));
    assert!(value.pointer("/imp/0/banner/h").is_none(), "the missing height was written");
    assert_eq!(value.pointer("/cur").and_then(Value::as_str), Some("USD"));
}

#[test]
fn a_raw_currency_array_is_spliced_as_json() {
    let mut model = RequestModel::maximal(RequestId::from_seed(crate::seed::Seed::new(1)));
    model.set_cur(Currencies::Raw(RawJson::from_static(r#"["US1","usd"]"#)));

    let value: Value =
        serde_json::from_str(&render(&model, SpecVersion::V26)).expect("the writer emits JSON");

    assert_eq!(value.pointer("/cur/0").and_then(Value::as_str), Some("US1"));
    assert_eq!(value.pointer("/cur/1").and_then(Value::as_str), Some("usd"));
}

#[test]
fn extra_impressions_repeat_the_last_object() {
    let mut model = RequestModel::maximal(RequestId::from_seed(crate::seed::Seed::new(5)));
    model.impressions_mut().set_extra(3);

    let value: Value =
        serde_json::from_str(&render(&model, SpecVersion::V26)).expect("the writer emits JSON");

    let impressions = value.pointer("/imp").and_then(Value::as_array).expect("an imp array");
    assert_eq!(impressions.len(), 4, "the repeat count was not written");

    let first = impressions.first().and_then(|imp| imp.pointer("/id"));
    for imp in impressions {
        assert_eq!(imp.pointer("/id"), first, "a repeated impression drifted");
    }
}

fn remove_path(value: &mut Value, path: &str) -> bool {
    let Some((parent, key)) = path.rsplit_once('/') else {
        return false;
    };
    value
        .pointer_mut(parent)
        .and_then(Value::as_object_mut)
        .and_then(|object| object.remove(key))
        .is_some()
}

#[test]
fn a_companion_list_with_two_banners_writes_a_comma() {
    let mut list = BannerList::default();
    list.push(&Banner::maximal());
    let mut second = Banner::maximal();
    second.set_id(None);
    list.push(&second);

    let mut out = String::new();
    object(&mut out, |f| list.write(f, "companionad")).expect("a String sink cannot fail");
    let value: Value = serde_json::from_str(&out).expect("the list is valid JSON");
    let companions = value.pointer("/companionad").and_then(Value::as_array).expect("an array");

    assert_eq!(companions.len(), 2, "the second companion was dropped");
    assert_eq!(
        companions.first().and_then(|banner| banner.pointer("/id")).and_then(Value::as_str),
        Some("b7")
    );
    assert!(companions.get(1).and_then(|banner| banner.pointer("/id")).is_none());
}

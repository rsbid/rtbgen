//! The crate-private bid response model.
//!
//! Like the request model, it exists to be written, not validated: `degrade`
//! can put a literal into any field. The typed builder in front of it keeps
//! ordinary callers out of that state.

use core::fmt;

use super::MAX_BIDS_PER_SEAT;
use super::MAX_SEATS;
use super::field::{WireCurrency, WireId, WireNumber};
use crate::code::{
    ApiFramework, CreativeAttribute, MType, Nbr, Protocol, QagMediaRating, SlotInPod,
};
use crate::flag::Flag;
use crate::ids::{BidId, BidResponseId, DealId, ImpId, RequestId, SeatId};
use crate::raw::RawJson;
use crate::version::SpecVersion;
use crate::write::{
    Object, escape_string, field_string, object, option_id, option_number, option_number_array,
    option_raw, option_string, option_string_array,
};

/// The top-level bid response.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ResponseModel {
    id: WireId<RequestId>,
    seatbid: SeatBidList,
    bidid: Option<BidResponseId>,
    cur: Option<WireCurrency>,
    customdata: Option<&'static str>,
    nbr: Option<Nbr>,
    ext: Option<RawJson>,
}

setters!(ResponseModel {
    set_id => id: WireId<RequestId>,
    set_bidid => bidid: Option<BidResponseId>,
    set_cur => cur: Option<WireCurrency>,
    set_customdata => customdata: Option<&'static str>,
    set_nbr => nbr: Option<Nbr>,
    set_ext => ext: Option<RawJson>,
});

impl ResponseModel {
    pub(crate) const fn nbr(&self) -> Option<Nbr> {
        self.nbr
    }

    /// Returns the first bid, when the response carries one.
    pub(crate) fn first_bid(&self) -> Option<&Bid> {
        self.seatbid.first_bid()
    }

    pub(crate) const fn seats_mut(&mut self) -> &mut SeatBidList {
        &mut self.seatbid
    }

    /// Returns the first bid, when the response carries one.
    pub(crate) fn first_bid_mut(&mut self) -> Option<&mut Bid> {
        self.seatbid.first_bid_mut()
    }

    /// Returns the second bid, when the response carries one.
    pub(crate) fn second_bid_mut(&mut self) -> Option<&mut Bid> {
        self.seatbid.second_bid_mut()
    }

    /// Returns the number of bids across all seats.
    pub(crate) fn bid_count(&self) -> u8 {
        self.seatbid.bid_count()
    }

    pub(crate) fn write<W: fmt::Write>(&self, out: &mut W, spec: SpecVersion) -> fmt::Result {
        object(out, |f| self.write_fields(f, spec))
    }

    fn write_fields<W: fmt::Write>(&self, f: &mut Object<'_, W>, spec: SpecVersion) -> fmt::Result {
        self.id.write_field(f, "id")?;
        self.seatbid.write(f, spec)?;
        option_id(f, "bidid", self.bidid)?;

        if let Some(cur) = self.cur {
            cur.write_field(f, "cur")?;
        }

        option_string(f, "customdata", self.customdata)?;
        option_number(f, "nbr", self.nbr)?;
        option_raw(f, "ext", self.ext)
    }
}

/// One seat's bids.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SeatBid {
    bid: BidList,
    seat: Option<SeatId>,
    group: Option<Flag>,
}

impl SeatBid {
    pub(crate) fn new(seat: SeatId) -> Self {
        Self { bid: BidList::new(), seat: Some(seat), group: None }
    }

    pub(crate) const fn first_bid_mut(&mut self) -> Option<&mut Bid> {
        self.bid.first_mut()
    }

    pub(crate) const fn first_bid(&self) -> Option<&Bid> {
        self.bid.first()
    }

    pub(crate) fn push(&mut self, bid: &Bid) {
        self.bid.push(bid);
    }

    pub(crate) fn write<W: fmt::Write>(
        &self,
        f: &mut Object<'_, W>,
        spec: SpecVersion,
    ) -> fmt::Result {
        self.bid.write(f, spec)?;
        option_id(f, "seat", self.seat)?;
        option_number(f, "group", self.group)
    }
}

/// A fixed-capacity list of seats.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SeatBidList {
    items: [SeatBid; MAX_SEATS],
    len: u8,
}

impl Default for SeatBidList {
    #[expect(clippy::large_stack_arrays, reason = "the wire model is allocation-free by design")]
    fn default() -> Self {
        Self { items: [SeatBid::default(); MAX_SEATS], len: 0 }
    }
}

impl SeatBidList {
    pub(crate) fn push_seat(&mut self, seat: SeatId) {
        if let Some(slot) = self.items.get_mut(usize::from(self.len)) {
            *slot = SeatBid::new(seat);
            self.len = self.len.saturating_add(1);
        }
    }

    pub(crate) fn push_bid(&mut self, seat_index: usize, bid: &Bid) {
        if let Some(seat) = self.items.get_mut(seat_index) {
            seat.push(bid);
        }
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &SeatBid> {
        self.items.iter().take(usize::from(self.len))
    }

    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = &mut SeatBid> {
        self.items.iter_mut().take(usize::from(self.len))
    }

    pub(crate) fn first_bid_mut(&mut self) -> Option<&mut Bid> {
        self.iter_mut().find_map(SeatBid::first_bid_mut)
    }

    pub(crate) fn first_bid(&self) -> Option<&Bid> {
        self.iter().find_map(SeatBid::first_bid)
    }

    pub(crate) fn second_bid_mut(&mut self) -> Option<&mut Bid> {
        self.iter_mut().flat_map(|seat| seat.bid.iter_mut()).nth(1)
    }

    pub(crate) fn bid_count(&self) -> u8 {
        let mut total = 0_u8;
        for seat in self.iter() {
            total = total.saturating_add(seat.bid.count());
        }
        total
    }

    fn write<W: fmt::Write>(&self, f: &mut Object<'_, W>, spec: SpecVersion) -> fmt::Result {
        if self.len == 0 {
            return Ok(());
        }

        f.key("seatbid")?;
        f.out().write_char('[')?;

        let mut first = true;
        for seat in self.iter() {
            if first {
                first = false;
            } else {
                f.out().write_char(',')?;
            }
            object(f.out(), |f| seat.write(f, spec))?;
        }

        f.out().write_char(']')
    }
}

/// A fixed-capacity list of bids inside one seat.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BidList {
    items: [Bid; MAX_BIDS_PER_SEAT],
    len: u8,
}

impl Default for BidList {
    #[expect(clippy::large_stack_arrays, reason = "the wire model is allocation-free by design")]
    fn default() -> Self {
        Self { items: [Bid::default(); MAX_BIDS_PER_SEAT], len: 0 }
    }
}

impl BidList {
    #[expect(clippy::large_stack_arrays, reason = "the wire model is allocation-free by design")]
    fn new() -> Self {
        Self { items: [Bid::default(); MAX_BIDS_PER_SEAT], len: 0 }
    }

    pub(crate) const fn count(&self) -> u8 {
        self.len
    }

    pub(crate) fn push(&mut self, bid: &Bid) {
        if let Some(slot) = self.items.get_mut(usize::from(self.len)) {
            *slot = *bid;
            self.len = self.len.saturating_add(1);
        }
    }

    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = &mut Bid> {
        self.items.iter_mut().take(usize::from(self.len))
    }

    pub(crate) const fn first_mut(&mut self) -> Option<&mut Bid> {
        if self.len == 0 {
            return None;
        }
        self.items.first_mut()
    }

    pub(crate) const fn first(&self) -> Option<&Bid> {
        if self.len == 0 {
            return None;
        }
        self.items.first()
    }

    fn write<W: fmt::Write>(&self, f: &mut Object<'_, W>, spec: SpecVersion) -> fmt::Result {
        f.key("bid")?;
        f.out().write_char('[')?;

        let mut first = true;
        for bid in self.items.iter().take(usize::from(self.len)) {
            if first {
                first = false;
            } else {
                f.out().write_char(',')?;
            }
            object(f.out(), |f| bid.write(f, spec))?;
        }

        f.out().write_char(']')
    }
}

/// The creative document of a bid: `Bid.adm`.
///
/// A fixed document is written verbatim. A VAST stub has one variable — the
/// creative duration, which must equal `Bid.dur` — so the writer emits the
/// template around that number instead of the generator allocating a string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Adm {
    /// A complete document: banner HTML, native JSON, a test fixture.
    Text(&'static str),
    /// A VAST 3.0 (video) or DAAST 1.0 (audio) stub of `duration` seconds.
    Vast { media: VastMedia, duration: u32 },
}

/// The media file a VAST or DAAST stub advertises.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VastMedia {
    /// A progressive `video/mp4` file.
    Video,
    /// A progressive `audio/mp4` file.
    Audio,
}

/// A VAST 3.0 stub up to the `<Duration>` element.
const VAST_HEAD: &str = r#"<VAST version="3.0"><!-- rtbgen VAST stub --><Ad><InLine><AdSystem>rtbgen</AdSystem><AdTitle>Example</AdTitle><Impression><![CDATA[https://creative.example/imp]]></Impression><Creatives><Creative><Linear><Duration>"#;

/// A DAAST 1.0 stub up to the `<Duration>` element.
const DAAST_HEAD: &str = r#"<DAAST version="1.0"><!-- rtbgen DAAST stub --><Ad><InLine><AdSystem>rtbgen</AdSystem><AdTitle>Example</AdTitle><Impression><![CDATA[https://creative.example/imp]]></Impression><Creatives><Creative><Linear><Duration>"#;

impl VastMedia {
    /// The document head of this media type: VAST for video, DAAST for audio.
    const fn head(self) -> &'static str {
        match self {
            Self::Video => VAST_HEAD,
            Self::Audio => DAAST_HEAD,
        }
    }

    /// The rest of the stub; only the media file and the root element differ.
    const fn tail(self) -> &'static str {
        match self {
            Self::Video => {
                r#"</Duration><MediaFiles><MediaFile delivery="progressive" type="video/mp4"><![CDATA[https://creative.example/video.mp4]]></MediaFile></MediaFiles></Linear></Creative></Creatives></InLine></Ad></VAST>"#
            }
            Self::Audio => {
                r#"</Duration><MediaFiles><MediaFile delivery="progressive" type="audio/mp4"><![CDATA[https://creative.example/audio.mp4]]></MediaFile></MediaFiles></Linear></Creative></Creatives></InLine></Ad></DAAST>"#
            }
        }
    }
}

impl Adm {
    /// Writes the `adm` key and its escaped JSON string.
    fn write_field<W: fmt::Write>(self, f: &mut Object<'_, W>) -> fmt::Result {
        match self {
            Self::Text(text) => field_string(f, "adm", text),
            Self::Vast { media, duration } => {
                f.key("adm")?;
                let out = f.out();
                out.write_char('"')?;
                escape_string(out, media.head())?;
                write_duration(out, duration)?;
                escape_string(out, media.tail())?;
                out.write_char('"')
            }
        }
    }
}

/// Writes `HH:MM:SS`, the duration format VAST and `OpenRTB` both use.
#[expect(
    clippy::integer_division,
    reason = "a clock reading is an integer decomposition: hours, minutes, seconds"
)]
fn write_duration<W: fmt::Write>(out: &mut W, seconds: u32) -> fmt::Result {
    let hours = seconds / 3_600;
    let minutes = (seconds % 3_600) / 60;
    let rest = seconds % 60;

    write!(out, "{hours:02}:{minutes:02}:{rest:02}")
}

/// One bid.
#[expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "the crate-private wire model is constructed by the response generator"
)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Bid {
    pub(crate) id: WireId<BidId>,
    pub(crate) impid: WireId<ImpId>,
    pub(crate) price: Option<WireNumber>,
    pub(crate) nurl: Option<&'static str>,
    pub(crate) burl: Option<&'static str>,
    pub(crate) lurl: Option<&'static str>,
    pub(crate) adm: Option<Adm>,
    pub(crate) adid: Option<&'static str>,
    pub(crate) adomain: &'static [&'static str],
    pub(crate) bundle: Option<&'static str>,
    pub(crate) iurl: Option<&'static str>,
    pub(crate) cid: Option<&'static str>,
    pub(crate) crid: Option<&'static str>,
    pub(crate) tactic: Option<&'static str>,
    pub(crate) cat: &'static [&'static str],
    pub(crate) attr: &'static [CreativeAttribute],
    pub(crate) apis: &'static [ApiFramework],
    pub(crate) api: Option<ApiFramework>,
    pub(crate) protocol: Option<Protocol>,
    pub(crate) qagmediarating: Option<QagMediaRating>,
    pub(crate) language: Option<&'static str>,
    pub(crate) dealid: Option<WireId<DealId>>,
    pub(crate) w: Option<i32>,
    pub(crate) h: Option<i32>,
    pub(crate) wratio: Option<u16>,
    pub(crate) hratio: Option<u16>,
    pub(crate) exp: Option<i32>,
    pub(crate) dur: Option<u32>,
    pub(crate) mtype: Option<MType>,
    pub(crate) slotinpod: Option<SlotInPod>,
    pub(crate) ext: Option<RawJson>,
}

setters!(Bid {
    set_price => price: Option<WireNumber>,
    set_nurl => nurl: Option<&'static str>,
    set_adm => adm: Option<Adm>,
    set_dealid => dealid: Option<WireId<DealId>>,
    set_w => w: Option<i32>,
    set_mtype => mtype: Option<MType>,
});

impl Bid {
    pub(crate) const fn id(&self) -> WireId<BidId> {
        self.id
    }

    pub(crate) const fn impid(&self) -> WireId<ImpId> {
        self.impid
    }

    pub(crate) const fn adm(&self) -> Option<Adm> {
        self.adm
    }

    pub(crate) const fn mtype(&self) -> Option<MType> {
        self.mtype
    }

    pub(crate) const fn dealid(&self) -> Option<WireId<DealId>> {
        self.dealid
    }

    pub(crate) const fn set_id(&mut self, id: WireId<BidId>) {
        self.id = id;
    }

    pub(crate) const fn set_impid(&mut self, impid: WireId<ImpId>) {
        self.impid = impid;
    }

    pub(crate) fn write<W: fmt::Write>(
        &self,
        f: &mut Object<'_, W>,
        spec: SpecVersion,
    ) -> fmt::Result {
        self.id.write_field(f, "id")?;
        self.impid.write_field(f, "impid")?;

        if let Some(price) = self.price {
            price.write_field(f, "price")?;
        }

        option_string(f, "nurl", self.nurl)?;
        option_string(f, "burl", self.burl)?;
        option_string(f, "lurl", self.lurl)?;
        if let Some(adm) = self.adm {
            adm.write_field(f)?;
        }
        option_string(f, "adid", self.adid)?;
        option_string_array(f, "adomain", self.adomain)?;
        option_string(f, "bundle", self.bundle)?;
        option_string(f, "iurl", self.iurl)?;
        option_string(f, "cid", self.cid)?;
        option_string(f, "crid", self.crid)?;
        option_string(f, "tactic", self.tactic)?;
        option_string_array(f, "cat", self.cat)?;
        option_number_array(f, "attr", self.attr)?;
        option_number_array(f, "apis", self.apis)?;
        option_number(f, "api", self.api)?;
        option_number(f, "protocol", self.protocol)?;
        option_number(f, "qagmediarating", self.qagmediarating)?;
        option_string(f, "language", self.language)?;

        if let Some(dealid) = self.dealid {
            dealid.write_field(f, "dealid")?;
        }

        option_number(f, "w", self.w)?;
        option_number(f, "h", self.h)?;
        option_number(f, "wratio", self.wratio)?;
        option_number(f, "hratio", self.hratio)?;
        option_number(f, "exp", self.exp)?;

        // 2.6 added `dur`, `mtype` and `slotinpod`; 2.5 FINAL has none of them.
        if spec.is_v26() {
            option_number(f, "dur", self.dur)?;
            option_number(f, "mtype", self.mtype)?;
            option_number(f, "slotinpod", self.slotinpod)?;
        }

        option_raw(f, "ext", self.ext)
    }

    /// Builds a bid with every field the writer can emit, before the
    /// response-level generator fills the request-derived ones.
    #[cfg(test)]
    pub(crate) fn maximal() -> Self {
        Self {
            id: WireId::id(BidId::new(1)),
            impid: WireId::id(ImpId::new(1)),
            price: Some(WireNumber::number(crate::money::Money::from_scaled(150_000))),
            nurl: Some("https://track.example/win"),
            burl: Some("https://track.example/bill"),
            lurl: Some("https://track.example/loss"),
            adm: Some(Adm::Text("<div>ad</div>")),
            adid: Some("ad-1"),
            adomain: &["advertiser.example"],
            bundle: Some("com.example.app"),
            iurl: Some("https://creative.example/image.png"),
            cid: Some("campaign-1"),
            crid: Some("creative-1"),
            tactic: Some("tactic-1"),
            cat: &["IAB1"],
            attr: &[CreativeAttribute::AUDIO_AUTOPLAY],
            apis: &[ApiFramework::MRAID_2],
            api: Some(ApiFramework::MRAID_2),
            protocol: Some(Protocol::VAST_4_0),
            qagmediarating: Some(QagMediaRating::ALL_AUDIENCES),
            language: Some("en"),
            dealid: Some(WireId::id(DealId::new(1))),
            w: Some(300),
            h: Some(250),
            wratio: Some(100),
            hratio: Some(100),
            exp: Some(3600),
            dur: Some(15),
            mtype: Some(MType::BANNER),
            slotinpod: Some(SlotInPod::default()),
            ext: Some(RawJson::from_static(r#"{"k":1}"#)),
        }
    }
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "in tests a panic = a failed test")]
mod tests {
    extern crate std;

    use std::string::String;

    use super::{Adm, Bid, ResponseModel, VastMedia};
    use crate::ids::{BidResponseId, RequestId, SeatId};
    use crate::version::SpecVersion;
    use crate::wire::WireId;

    fn maximal_response(spec: SpecVersion) -> String {
        let mut model = ResponseModel::default();
        model.set_id(WireId::id(RequestId::default()));
        model.set_bidid(Some(BidResponseId::new(1)));
        model.seats_mut().push_seat(SeatId::new(1));
        for seat in model.seats_mut().iter_mut() {
            seat.group = Some(crate::flag::Flag::Yes);
        }
        model.seats_mut().push_bid(0, &Bid::maximal());

        let mut out = String::new();
        crate::write::response(&mut out, &model, spec).expect("a String sink cannot fail");
        out
    }

    #[test]
    fn the_writer_emits_every_bid_field() {
        let out = maximal_response(SpecVersion::V26);
        let value: serde_json::Value = serde_json::from_str(&out).expect("valid JSON");
        let bid = value.pointer("/seatbid/0/bid/0").expect("the bid exists");

        assert_eq!(value.pointer("/seatbid/0/group").and_then(serde_json::Value::as_u64), Some(1));

        for field in [
            "id",
            "impid",
            "price",
            "nurl",
            "burl",
            "lurl",
            "adm",
            "adid",
            "adomain",
            "bundle",
            "iurl",
            "cid",
            "crid",
            "tactic",
            "cat",
            "attr",
            "apis",
            "api",
            "protocol",
            "qagmediarating",
            "language",
            "dealid",
            "w",
            "h",
            "wratio",
            "hratio",
            "exp",
            "dur",
            "mtype",
            "slotinpod",
            "ext",
        ] {
            assert!(bid.get(field).is_some(), "{field} is missing");
        }
    }

    #[test]
    fn the_response_id_and_the_bid_ids_are_different_namespaces() {
        let out = maximal_response(SpecVersion::V26);
        let value: serde_json::Value = serde_json::from_str(&out).expect("valid JSON");

        assert_eq!(value.pointer("/bidid").and_then(serde_json::Value::as_str), Some("resp-1"));
        assert_eq!(
            value.pointer("/seatbid/0/bid/0/id").and_then(serde_json::Value::as_str),
            Some("bid-1")
        );
    }

    #[test]
    fn a_vast_stub_states_the_bid_duration() {
        let mut model = ResponseModel::default();
        model.set_id(WireId::id(RequestId::default()));
        model.seats_mut().push_seat(SeatId::new(1));
        let bid = Bid {
            adm: Some(Adm::Vast { media: VastMedia::Video, duration: 95 }),
            dur: Some(95),
            ..Bid::maximal()
        };
        model.seats_mut().push_bid(0, &bid);

        let mut out = String::new();
        crate::write::response(&mut out, &model, SpecVersion::V26)
            .expect("a String sink cannot fail");
        let value: serde_json::Value = serde_json::from_str(&out).expect("valid JSON");
        let adm = value
            .pointer("/seatbid/0/bid/0/adm")
            .and_then(serde_json::Value::as_str)
            .expect("the bid has an adm");

        assert!(adm.contains("<Duration>00:01:35</Duration>"), "{adm}");
        assert!(adm.contains(r#"<VAST version="3.0">"#), "{adm}");
        assert!(adm.contains("video/mp4"), "{adm}");
    }

    #[test]
    fn the_26_only_bid_fields_stay_out_of_25() {
        let out = maximal_response(SpecVersion::V25);
        let value: serde_json::Value = serde_json::from_str(&out).expect("valid JSON");
        let bid = value.pointer("/seatbid/0/bid/0").expect("the bid exists");

        // `dur` is a 2.6 addition; 2.5 FINAL has no such field.
        assert!(bid.get("dur").is_none());
        assert!(bid.get("mtype").is_none());
        assert!(bid.get("slotinpod").is_none());
    }
}

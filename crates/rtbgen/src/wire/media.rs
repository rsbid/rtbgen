use core::fmt;

use super::MAX_COMPANIONS;
use crate::code::{
    ApiFramework, BannerAdType, Blocked, CompanionType, CreativeAttribute, DeliveryMethod,
    ExpandableDirection, FeedType, Linearity, Placement, PlacementPosition, Plcmt, Protocol,
    VcmMode, VolumeNormalization,
};
use crate::flag::Flag;
use crate::ids::BannerId;
use crate::raw::RawJson;
use crate::version::SpecVersion;
use crate::write::{
    Object, object, option_id, option_number, option_number_array, option_raw, option_string_array,
};

/// The blocked banner ad types the maximal banner carries.
const MAXIMAL_BTYPE: &[Blocked<BannerAdType>] = &[Blocked::new(BannerAdType::IFRAME)];

/// The blocked creative attributes the maximal media fixtures carry.
const MAXIMAL_BATTR: &[Blocked<CreativeAttribute>] =
    &[Blocked::new(CreativeAttribute::AUDIO_AUTOPLAY)];

/// A banner impression or a video companion ad.
///
/// `btype` and `battr` are blocklists: they name the banner ad types and
/// creative attributes the exchange refuses, not the ones it accepts.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Banner {
    w: Option<i32>,
    h: Option<i32>,
    btype: &'static [Blocked<BannerAdType>],
    battr: &'static [Blocked<CreativeAttribute>],
    pos: Option<PlacementPosition>,
    mimes: &'static [&'static str],
    topframe: Option<Flag>,
    expdir: &'static [ExpandableDirection],
    api: &'static [ApiFramework],
    id: Option<BannerId>,
    vcm: Option<VcmMode>,
    ext: Option<RawJson>,
}

setters!(Banner {
    set_w => w: Option<i32>,
    set_h => h: Option<i32>,
    set_btype => btype: &'static [Blocked<BannerAdType>],
    set_battr => battr: &'static [Blocked<CreativeAttribute>],
    set_pos => pos: Option<PlacementPosition>,
    set_mimes => mimes: &'static [&'static str],
    set_topframe => topframe: Option<Flag>,
    set_expdir => expdir: &'static [ExpandableDirection],
    set_api => api: &'static [ApiFramework],
    set_id => id: Option<BannerId>,
});

impl Banner {
    /// Returns the banner width, when the profile set one.
    pub(crate) const fn w(&self) -> Option<i32> {
        self.w
    }

    /// Returns the banner height, when the profile set one.
    pub(crate) const fn h(&self) -> Option<i32> {
        self.h
    }

    /// Returns the MIME types the banner accepts.
    pub(crate) const fn mimes(&self) -> &'static [&'static str] {
        self.mimes
    }

    /// Returns the creative attributes the banner blocks.
    pub(crate) const fn battr(&self) -> &'static [Blocked<CreativeAttribute>] {
        self.battr
    }

    /// Returns the API frameworks the banner supports.
    pub(crate) const fn api(&self) -> &'static [ApiFramework] {
        self.api
    }

    pub(crate) fn write<W: fmt::Write>(&self, f: &mut Object<'_, W>) -> fmt::Result {
        option_number(f, "w", self.w)?;
        option_number(f, "h", self.h)?;
        option_number_array(f, "btype", self.btype)?;
        option_number_array(f, "battr", self.battr)?;
        option_number(f, "pos", self.pos)?;
        option_string_array(f, "mimes", self.mimes)?;
        option_number(f, "topframe", self.topframe)?;
        option_number_array(f, "expdir", self.expdir)?;
        option_number_array(f, "api", self.api)?;
        option_id(f, "id", self.id)?;
        option_number(f, "vcm", self.vcm)?;
        option_raw(f, "ext", self.ext)
    }

    pub(crate) const fn maximal() -> Self {
        Self {
            w: Some(300),
            h: Some(250),
            btype: MAXIMAL_BTYPE,
            battr: MAXIMAL_BATTR,
            pos: Some(PlacementPosition::ABOVE_THE_FOLD),
            mimes: &["image/jpeg"],
            topframe: Some(Flag::Yes),
            expdir: &[ExpandableDirection::UP],
            api: &[ApiFramework::MRAID_2],
            id: Some(BannerId::new(7)),
            vcm: Some(VcmMode::END_CARD),
            ext: Some(RawJson::from_static(r#"{"k":1}"#)),
        }
    }
}
/// A fixed-capacity list of companion banners.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BannerList {
    items: [Banner; MAX_COMPANIONS],
    len: u8,
}

impl Default for BannerList {
    fn default() -> Self {
        Self { items: [Banner::default(); MAX_COMPANIONS], len: 0 }
    }
}

impl BannerList {
    pub(crate) fn push(&mut self, banner: &Banner) {
        if let Some(slot) = self.items.get_mut(usize::from(self.len)) {
            *slot = *banner;
            self.len = self.len.saturating_add(1);
        }
    }

    pub(crate) fn write<W: fmt::Write>(&self, f: &mut Object<'_, W>, name: &str) -> fmt::Result {
        if self.len == 0 {
            return Ok(());
        }

        f.key(name)?;
        f.out().write_char('[')?;

        let mut first = true;
        for banner in self.items.iter().take(usize::from(self.len)) {
            if first {
                first = false;
            } else {
                f.out().write_char(',')?;
            }
            object(f.out(), |f| banner.write(f))?;
        }

        f.out().write_char(']')
    }
}

/// A video impression.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Video {
    mimes: &'static [&'static str],
    minduration: Option<u32>,
    maxduration: Option<u32>,
    protocols: &'static [Protocol],
    w: Option<u32>,
    h: Option<u32>,
    startdelay: Option<i32>,
    placement: Option<Placement>,
    plcmt: Option<Plcmt>,
    linearity: Option<Linearity>,
    skip: Option<Flag>,
    skipmin: Option<u32>,
    skipafter: Option<u32>,
    api: &'static [ApiFramework],
    battr: &'static [Blocked<CreativeAttribute>],
    delivery: &'static [DeliveryMethod],
    pos: Option<PlacementPosition>,
    companionad: BannerList,
    companiontype: &'static [CompanionType],
    ext: Option<RawJson>,
}

setters!(Video {
    set_mimes => mimes: &'static [&'static str],
    set_minduration => minduration: Option<u32>,
    set_maxduration => maxduration: Option<u32>,
    set_protocols => protocols: &'static [Protocol],
    set_w => w: Option<u32>,
    set_h => h: Option<u32>,
    set_startdelay => startdelay: Option<i32>,
    set_placement => placement: Option<Placement>,
    set_plcmt => plcmt: Option<Plcmt>,
    set_linearity => linearity: Option<Linearity>,
    set_skip => skip: Option<Flag>,
    set_skipmin => skipmin: Option<u32>,
    set_skipafter => skipafter: Option<u32>,
    set_api => api: &'static [ApiFramework],
    set_battr => battr: &'static [Blocked<CreativeAttribute>],
    set_delivery => delivery: &'static [DeliveryMethod],
    set_pos => pos: Option<PlacementPosition>,
    set_companionad => companionad: BannerList,
    set_companiontype => companiontype: &'static [CompanionType],
});

impl Video {
    /// Returns the legacy 2.5 placement, when the profile set one.
    pub(crate) const fn placement(&self) -> Option<Placement> {
        self.placement
    }

    /// Returns the video width, when the profile set one.
    pub(crate) const fn w(&self) -> Option<u32> {
        self.w
    }

    /// Returns the video height, when the profile set one.
    pub(crate) const fn h(&self) -> Option<u32> {
        self.h
    }

    /// Returns the shortest creative the impression accepts.
    pub(crate) const fn minduration(&self) -> Option<u32> {
        self.minduration
    }

    /// Returns the longest creative the impression accepts.
    pub(crate) const fn maxduration(&self) -> Option<u32> {
        self.maxduration
    }

    /// Returns the creative attributes the video impression blocks.
    pub(crate) const fn battr(&self) -> &'static [Blocked<CreativeAttribute>] {
        self.battr
    }

    /// Returns the API frameworks the video impression supports.
    pub(crate) const fn api(&self) -> &'static [ApiFramework] {
        self.api
    }

    pub(crate) fn write<W: fmt::Write>(
        &self,
        f: &mut Object<'_, W>,
        spec: SpecVersion,
    ) -> fmt::Result {
        option_string_array(f, "mimes", self.mimes)?;
        option_number(f, "minduration", self.minduration)?;
        option_number(f, "maxduration", self.maxduration)?;
        option_number_array(f, "protocols", self.protocols)?;
        option_number(f, "w", self.w)?;
        option_number(f, "h", self.h)?;
        option_number(f, "startdelay", self.startdelay)?;
        option_number(f, "placement", self.placement)?;

        if spec.is_v26() {
            option_number(f, "plcmt", self.plcmt)?;
        }

        option_number(f, "linearity", self.linearity)?;
        option_number(f, "skip", self.skip)?;
        option_number(f, "skipmin", self.skipmin)?;
        option_number(f, "skipafter", self.skipafter)?;
        option_number_array(f, "api", self.api)?;
        option_number_array(f, "battr", self.battr)?;
        option_number_array(f, "delivery", self.delivery)?;
        option_number(f, "pos", self.pos)?;
        self.companionad.write(f, "companionad")?;
        option_number_array(f, "companiontype", self.companiontype)?;
        option_raw(f, "ext", self.ext)
    }

    pub(crate) fn maximal() -> Self {
        let mut companionad = BannerList::default();
        companionad.push(&Banner::maximal());

        Self {
            mimes: &["video/mp4"],
            minduration: Some(5),
            maxduration: Some(30),
            protocols: &[Protocol::VAST_2_0, Protocol::VAST_3_0],
            w: Some(640),
            h: Some(480),
            startdelay: Some(-1),
            placement: Some(Placement::IN_STREAM),
            plcmt: Some(Plcmt::INSTREAM),
            linearity: Some(Linearity::LINEAR),
            skip: Some(Flag::Yes),
            skipmin: Some(5),
            skipafter: Some(5),
            api: &[ApiFramework::VPAID_2],
            battr: MAXIMAL_BATTR,
            delivery: &[DeliveryMethod::PROGRESSIVE],
            pos: Some(PlacementPosition::ABOVE_THE_FOLD),
            companionad,
            companiontype: &[CompanionType::STATIC],
            ext: Some(RawJson::from_static(r#"{"k":1}"#)),
        }
    }
}

/// An audio impression.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Audio {
    mimes: &'static [&'static str],
    minduration: Option<u32>,
    maxduration: Option<u32>,
    protocols: &'static [Protocol],
    startdelay: Option<i32>,
    feed: Option<FeedType>,
    stitched: Option<Flag>,
    nvol: Option<VolumeNormalization>,
    api: &'static [ApiFramework],
    battr: &'static [Blocked<CreativeAttribute>],
    delivery: &'static [DeliveryMethod],
    ext: Option<RawJson>,
}

impl Audio {
    /// Returns the shortest creative the impression accepts.
    pub(crate) const fn minduration(&self) -> Option<u32> {
        self.minduration
    }

    /// Returns the longest creative the impression accepts.
    pub(crate) const fn maxduration(&self) -> Option<u32> {
        self.maxduration
    }

    /// Returns the creative attributes the audio impression blocks.
    pub(crate) const fn battr(&self) -> &'static [Blocked<CreativeAttribute>] {
        self.battr
    }

    pub(crate) fn write<W: fmt::Write>(&self, f: &mut Object<'_, W>) -> fmt::Result {
        option_string_array(f, "mimes", self.mimes)?;
        option_number(f, "minduration", self.minduration)?;
        option_number(f, "maxduration", self.maxduration)?;
        option_number_array(f, "protocols", self.protocols)?;
        option_number(f, "startdelay", self.startdelay)?;
        option_number(f, "feed", self.feed)?;
        option_number(f, "stitched", self.stitched)?;
        option_number(f, "nvol", self.nvol)?;
        option_number_array(f, "api", self.api)?;
        option_number_array(f, "battr", self.battr)?;
        option_number_array(f, "delivery", self.delivery)?;
        option_raw(f, "ext", self.ext)
    }

    pub(crate) const fn maximal() -> Self {
        Self {
            mimes: &["audio/mp4"],
            minduration: Some(5),
            maxduration: Some(30),
            protocols: &[Protocol::DAAST_1_0, Protocol::DAAST_1_0_WRAPPER],
            startdelay: Some(-1),
            feed: Some(FeedType::MUSIC_STREAM),
            stitched: Some(Flag::Yes),
            nvol: Some(VolumeNormalization::AVERAGE),
            api: &[ApiFramework::MRAID_2],
            battr: MAXIMAL_BATTR,
            delivery: &[DeliveryMethod::PROGRESSIVE],
            ext: Some(RawJson::from_static(r#"{"k":1}"#)),
        }
    }
}

/// A native impression.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Native {
    request: &'static str,
    ver: &'static str,
    api: &'static [ApiFramework],
    battr: &'static [Blocked<CreativeAttribute>],
    ext: Option<RawJson>,
}

setters!(Native {
    set_request => request: &'static str,
    set_ver => ver: &'static str,
    set_api => api: &'static [ApiFramework],
    set_battr => battr: &'static [Blocked<CreativeAttribute>],
    set_ext => ext: Option<RawJson>,
});

impl Native {
    /// Returns the native request document this `imp.native` carries.
    pub(crate) const fn request(&self) -> &'static str {
        self.request
    }

    /// Returns the creative attributes the native impression blocks.
    pub(crate) const fn battr(&self) -> &'static [Blocked<CreativeAttribute>] {
        self.battr
    }

    pub(crate) fn write<W: fmt::Write>(&self, f: &mut Object<'_, W>) -> fmt::Result {
        crate::write::field_string(f, "request", self.request)?;
        crate::write::field_string(f, "ver", self.ver)?;
        option_number_array(f, "api", self.api)?;
        option_number_array(f, "battr", self.battr)?;
        option_raw(f, "ext", self.ext)
    }

    pub(crate) const fn maximal() -> Self {
        Self {
            request: r#"{"ver":"1.2","assets":[{"id":1,"required":1,"title":{"len":80}}]}"#,
            ver: "1.2",
            api: &[ApiFramework::MRAID_2],
            battr: MAXIMAL_BATTR,
            ext: Some(RawJson::from_static(r#"{"k":1}"#)),
        }
    }
}

//! Motion centerpieces. Each reel has exactly one, tied to its copy.
//!
//! Adding one: write `centerpieces/<id>.rs` with a `pub const INFO` and a type
//! implementing [`Centerpiece`], add one line to [`REGISTRY`], add a demo spec
//! under `specs/`. `reel new-centerpiece <id>` scaffolds the file and the spec.

use crate::brand::{BrandId, Tokens};
use crate::data::Data;
use crate::display::Node;
use crate::media::{MediaEntry, MediaIndex};
use crate::text::FontBook;
use anyhow::{Context, Result};
use serde::de::DeserializeOwned;

pub mod calendar_fill;
pub mod chart_build;
pub mod countup_calendar;
pub mod logo_snap;
pub mod meet_cards_stack;
pub mod number_countup;
pub mod device_handoff;
pub mod bar_race;
pub mod kg_odometer;
pub mod filmstrip_rewind;
pub mod clean_tiles_snap;
pub mod cell_breakdown;
pub mod slot_match_cut;
pub mod tempo_rest_drop;
pub mod data_story;

/// What a centerpiece knows when it is built (once per reel).
pub struct BuildCx<'a> {
    pub tokens: &'a Tokens,
    pub fonts: &'a FontBook,
    pub media: &'a MediaIndex,
    /// Default stage rect [x, y, w, h] below the hook.
    pub stage: [f32; 4],
    /// Settled bounds of every hook line [x0, y0, x1, y1].
    pub hook_box: [f32; 4],
    /// When each headline arrives, the hook first.
    pub beats: &'a [f32],
    /// The spec's `data` block.
    pub data: Option<&'a Data>,
    pub duration: f32,
    /// When the stage starts leaving for the end card.
    pub stage_out_at: f32,
}

impl BuildCx<'_> {
    pub fn media(&self, reference: &str) -> Result<&MediaEntry> {
        self.media.get(reference).with_context(|| format!("media {reference} was not resolved; check the spec"))
    }
}

/// What a centerpiece knows on each frame.
pub struct FrameCx<'a> {
    pub t: f32,
    pub frame: usize,
    pub tokens: &'a Tokens,
    pub fonts: &'a FontBook,
}

pub trait Centerpiece: Send + Sync + std::fmt::Debug {
    /// Pure: the nodes for time `cx.t`. No I/O.
    fn nodes(&self, cx: &FrameCx) -> Vec<Node>;

    /// When an on-screen pointer or button is pressed, in seconds. Lint checks that each
    /// press gets time to be seen; a centerpiece without presses keeps the default.
    fn clicks(&self) -> Vec<f32> {
        Vec::new()
    }
}

pub type BuildFn = fn(&serde_json::Value, &BuildCx) -> Result<Box<dyn Centerpiece>>;

pub struct CenterpieceInfo {
    pub id: &'static str,
    pub brands: &'static [BrandId],
    /// One line, used by `reel centerpieces`, lint and the ledger.
    pub summary: &'static str,
    pub default_duration: f32,
    pub build: BuildFn,
}

/// The registry. One line per centerpiece.
pub static REGISTRY: &[CenterpieceInfo] = &[
    logo_snap::INFO,
    chart_build::INFO,
    number_countup::INFO,
    calendar_fill::INFO,
    meet_cards_stack::INFO,
    countup_calendar::INFO,
    device_handoff::INFO,
    bar_race::INFO,
    kg_odometer::INFO,
    filmstrip_rewind::INFO,
    clean_tiles_snap::INFO,
    cell_breakdown::INFO,
    slot_match_cut::INFO,
    tempo_rest_drop::INFO,
    data_story::INFO,
];

/// Look up an id, or a [`Spec::look`](crate::spec::Spec::look), which may name a variant after a colon.
pub fn find(id: &str) -> Option<&'static CenterpieceInfo> {
    let id = id.split(':').next().unwrap_or(id);
    REGISTRY.iter().find(|c| c.id == id)
}

/// Parse a centerpiece's params, treating a missing block as `{}`.
pub fn params<T: DeserializeOwned>(v: &serde_json::Value) -> Result<T> {
    let v = if v.is_null() { serde_json::json!({}) } else { v.clone() };
    serde_json::from_value(v).context("invalid centerpiece params")
}

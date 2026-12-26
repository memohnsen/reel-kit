//! A reel plan: the spec resolved against tokens, fonts and media into
//! components with fixed timings. `nodes_at` is pure and is what both the
//! renderer and the manifest read.

use crate::affine::Affine;
use crate::brand::{BrandId, Tokens};
use crate::centerpieces::{self, BuildCx, Centerpiece, FrameCx};
use crate::components::endcard::{EndCard, STAGE_OUT_FOR, STAGE_OUT_LEAD};
use crate::components::hook::HookBlock;
use crate::components::{canvas, safezones};
use crate::display::Node;
use crate::ease::{ease_in_out_cubic, lerp, progress};
use crate::media::MediaIndex;
use crate::spec::{LoadedSpec, Spec};
use crate::text::FontBook;
use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};

pub const FPS: f32 = 30.0;
pub const STAGE_RECEDE_SCALE: f32 = 0.95;
pub const STAGE_RECEDE_ORIGIN: (f32, f32) = (540.0, 1000.0);

#[derive(Debug)]
pub struct Plan {
    pub spec: Spec,
    pub spec_hash: String,
    pub spec_dir: PathBuf,
    pub brand: BrandId,
    pub tokens: Tokens,
    pub fonts: FontBook,
    pub media: MediaIndex,
    pub duration: f32,
    pub frames: usize,
    pub stage_out_at: f32,
    pub hook: HookBlock,
    pub end_card: Option<EndCard>,
    pub centerpiece: Box<dyn Centerpiece>,
    pub safe_zone_overlay: bool,
}

impl Plan {
    pub fn load(kit_root: &Path, spec_path: &Path) -> Result<Plan> {
        let loaded = crate::spec::load(spec_path)?;
        Plan::from_loaded(kit_root, loaded)
    }

    pub fn from_loaded(kit_root: &Path, loaded: LoadedSpec) -> Result<Plan> {
        let LoadedSpec { spec, dir, hash, .. } = loaded;
        let brand = spec.brand_id().with_context(|| format!("unknown brand {:?}", spec.brand))?;
        let tokens = Tokens::load(kit_root, brand)?;
        let media = MediaIndex::resolve(kit_root, &dir, &spec, &tokens)?;
        Plan::build(spec, hash, dir, tokens, media)
    }

    pub fn build(spec: Spec, spec_hash: String, spec_dir: PathBuf, tokens: Tokens, media: MediaIndex) -> Result<Plan> {
        let brand = tokens.brand;
        let info = centerpieces::find(&spec.centerpiece).with_context(|| format!("unknown centerpiece {:?}", spec.centerpiece))?;
        if !info.brands.contains(&brand) {
            bail!("centerpiece {} is not registered for {}", info.id, brand);
        }
        let fonts = FontBook::load(&tokens)?;
        let duration = spec.duration.unwrap_or(info.default_duration);
        let frames = (duration * FPS).round() as usize;
        let stage_out_at = if spec.end_card { duration - tokens.end_card.seconds - STAGE_OUT_LEAD } else { duration + 1.0 };
        let hook = HookBlock::build(&spec, &tokens, &fonts);
        let end_card = if spec.end_card { Some(EndCard::build(&tokens, &fonts, &media, duration)?) } else { None };
        let s = tokens.stage;
        let cx = BuildCx { tokens: &tokens, fonts: &fonts, media: &media, stage: [s.x, s.y, s.w, s.h], hook_box: hook.bbox(), beats: &hook.beat_starts, data: spec.data.as_ref(), duration, stage_out_at };
        let centerpiece = (info.build)(&spec.params, &cx).with_context(|| format!("building centerpiece {}", info.id))?;
        Ok(Plan { spec, spec_hash, spec_dir, brand, tokens, fonts, media, duration, frames, stage_out_at, hook, end_card, centerpiece, safe_zone_overlay: false })
    }

    pub fn time_of(frame: usize) -> f32 {
        frame as f32 / FPS
    }

    pub fn stage_opacity(&self, t: f32) -> f32 {
        1.0 - ease_in_out_cubic(progress(t, self.stage_out_at, STAGE_OUT_FOR))
    }

    pub fn nodes_at(&self, frame: usize) -> Vec<Node> {
        let t = Plan::time_of(frame);
        let mut out = canvas::nodes(&self.tokens);
        let shown = self.stage_opacity(t);
        if shown > 0.002 {
            let cx = FrameCx { t, frame, tokens: &self.tokens, fonts: &self.fonts };
            let mut kids = self.centerpiece.nodes(&cx);
            kids.extend(self.hook.nodes(t));
            let s = lerp(STAGE_RECEDE_SCALE, 1.0, shown);
            let recede = Affine::scale_about(s, s, STAGE_RECEDE_ORIGIN.0, STAGE_RECEDE_ORIGIN.1);
            out.push(Node::group(kids).opacity(shown).transform(recede).node());
        }
        if let Some(ec) = &self.end_card {
            out.extend(ec.nodes(t));
        }
        if self.safe_zone_overlay {
            out.extend(safezones::overlay());
        }
        out
    }
}

//! `reel new-centerpiece <id>`: a new file implementing the trait, one line in
//! the registry, and a demo spec. Nothing else.

use anyhow::{Context, Result, bail};
use std::path::Path;

const TEMPLATE: &str = r#"//! # __ID__
//!
//! One paragraph: what moves, and how it ties to the reel's copy.
//!
//! When to use: ...
//!
//! ## How to remix
//! - `startAt`, `travel`: ... (list every parameter that changes the look)

use super::{BuildCx, Centerpiece, CenterpieceInfo, FrameCx, params};
use crate::brand::BrandId;
use crate::display::{Anchor, Node, RectNode, Role, TextStyle, text};
use crate::ease::{ease_out_cubic, progress};
use anyhow::Result;
use serde::Deserialize;

pub const INFO: CenterpieceInfo = CenterpieceInfo {
    id: "__ID__",
    brands: &[BrandId::__BRAND__],
    summary: "One line for `reel centerpieces`, lint and the ledger",
    default_duration: 10.0,
    build,
};

fn d_start() -> f32 {
    0.8
}
fn d_travel() -> f32 {
    120.0
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Params {
    label: String,
    #[serde(default = "d_start")]
    start_at: f32,
    #[serde(default = "d_travel")]
    travel: f32,
}

#[derive(Debug)]
pub struct __TYPE__ {
    p: Params,
    stage: [f32; 4],
}

fn build(v: &serde_json::Value, cx: &BuildCx) -> Result<Box<dyn Centerpiece>> {
    Ok(Box::new(__TYPE__ { p: params(v)?, stage: cx.stage }))
}

impl Centerpiece for __TYPE__ {
    fn nodes(&self, cx: &FrameCx) -> Vec<Node> {
        let k = ease_out_cubic(progress(cx.t, self.p.start_at, 0.6));
        let [x, y, w, _] = self.stage;
        let style = TextStyle { size: 56.0, weight: cx.tokens.font.display_weight, letter_spacing_em: 0.0, fill: cx.tokens.colors.ink };
        vec![
            RectNode::new("__ID__.bar", Role::Centerpiece, x, y + 200.0 + self.p.travel * (1.0 - k), w * k, 12.0).fill(cx.tokens.colors.accent).rx(6.0).into(),
            text(cx.fonts, "__ID__.label", Role::Centerpiece, x, y + 160.0, &self.p.label, style, Anchor::Start).opacity(k).into(),
        ]
    }
}
"#;

/// For a reel that tours real screens: the shared scene does the screens, camera and
/// pointer, so the file holds only the hero move.
const SCREENS_TEMPLATE: &str = r#"//! # __ID__
//!
//! One paragraph: what moves, and how it ties to the reel's copy.
//!
//! When to use: ...
//!
//! ## How to remix
//! - `hero`: `{layer, media, at, stagger, dur?, rects, until?}`: the regions of `media`
//!   that land on the layer one after another. `Enter` in `build` sets how they land.
//! - `layers`, `pointers`: the screens, camera and pointer, see `components/scene.rs`.

use super::{BuildCx, Centerpiece, CenterpieceInfo, FrameCx, params};
use crate::brand::BrandId;
use crate::components::scene::{Enter, HeroP, Scene, SceneP};
use crate::display::Node;
use anyhow::Result;
use serde::Deserialize;

pub const INFO: CenterpieceInfo = CenterpieceInfo {
    id: "__ID__",
    brands: &[BrandId::__BRAND__],
    summary: "One line for `reel centerpieces`, lint and the ledger",
    default_duration: 18.0,
    build,
};

#[derive(Clone, Debug, Deserialize)]
struct Params {
    hero: HeroP,
    #[serde(flatten)]
    scene: SceneP,
}

#[derive(Debug)]
pub struct __TYPE__ {
    scene: Scene,
}

fn build(v: &serde_json::Value, cx: &BuildCx) -> Result<Box<dyn Centerpiece>> {
    let p: Params = params(v)?;
    Ok(Box::new(__TYPE__ { scene: Scene::build(p.scene, Some((p.hero, Enter::Pop)), cx)? }))
}

impl Centerpiece for __TYPE__ {
    fn clicks(&self) -> Vec<f32> {
        self.scene.clicks()
    }

    fn nodes(&self, cx: &FrameCx) -> Vec<Node> {
        // Something drawn on a screen follows its camera through `self.scene.layers[0].pose(cx.t)`.
        self.scene.nodes(cx.t)
    }
}
"#;

pub fn new_centerpiece(kit: &Path, id: &str, brand: &str, screens: bool) -> Result<()> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
        bail!("centerpiece ids are kebab-case, e.g. ring-sweep");
    }
    if reelkit::centerpieces::find(id).is_some() {
        bail!("{id} is already registered");
    }
    let brand_variant = match brand {
        "atlas" => "Atlas",
        "meetcal" => "Meetcal",
        _ => bail!("--brand must be atlas or meetcal"),
    };
    let module = id.replace('-', "_");
    let ty: String = id.split('-').map(|p| p[..1].to_uppercase() + &p[1..]).collect();
    let dir = kit.join("crates/reelkit/src/centerpieces");
    let file = dir.join(format!("{module}.rs"));
    if file.exists() {
        bail!("{} exists", file.display());
    }
    let template = if screens { SCREENS_TEMPLATE } else { TEMPLATE };
    std::fs::write(&file, template.replace("__ID__", id).replace("__TYPE__", &ty).replace("__BRAND__", brand_variant))?;
    let mod_rs = dir.join("mod.rs");
    let mut src = std::fs::read_to_string(&mod_rs)?;
    let last_mod = src.rfind("\npub mod ").context("no pub mod lines in mod.rs")?;
    let line_end = src[last_mod + 1..].find('\n').map(|i| last_mod + 1 + i).context("mod.rs")?;
    src.insert_str(line_end + 1, &format!("pub mod {module};\n"));
    let close = src.find("\n];").context("REGISTRY not found in mod.rs")?;
    src.insert_str(close + 1, &format!("    {module}::INFO,\n"));
    std::fs::write(&mod_rs, src)?;
    let mut spec = serde_json::json!({
        "brand": brand,
        "slug": format!("demo-{id}"),
        "centerpiece": id,
        "params": { "label": "Replace me" },
        "hook": [{ "text": "Setup line" }, { "text": "Punch line", "accent": true }],
        "names": "none",
        "duration": 10,
        "out": "../out/demos"
    });
    if screens {
        // stand-in captures: a console the pointer edits, and the phone that shows the result
        let stand_in = |id: &str, file: &str| serde_json::json!({ "id": id, "path": format!("captures/tempo-rest-drop/{file}.png"), "role": "stand-in capture, replace with real app frames" });
        spec["captures"] = serde_json::json!([
            stand_in("console", "console-before"),
            stand_in("consoleAfter", "console-after"),
            stand_in("phone", "phone-before"),
            stand_in("phoneAfter", "phone-after"),
            stand_in("bezel", "bezel-standin"),
        ]);
        spec["params"] = serde_json::json!({
            "hero": { "layer": 0, "media": "capture:consoleAfter", "at": 6.0, "stagger": 0.3, "rects": [[1640, 540, 120, 54], [1640, 626, 120, 54], [1640, 712, 120, 54]] },
            "layers": [
                {
                    "frames": [{ "media": "capture:console" }],
                    "keys": [{ "x": 100, "y": 640, "w": 850, "crop": [320, 350, 1500, 440] }, { "at": 2.0, "dur": 1.2, "crop": [1100, 500, 750, 290] }, { "at": 8.5, "dur": 1.0, "crop": [320, 350, 1500, 440] }],
                    "show": [0.2, 0.5, 99, 1]
                },
                {
                    "device": { "bezel": "capture:bezel", "screen": [75, 66, 1320, 2868], "radius": 195 },
                    "frames": [{ "media": "capture:phone" }, { "at": 10.5, "media": "capture:phoneAfter", "fade": 0.25 }],
                    "keys": [{ "x": 380, "y": 930, "w": 286, "crop": [0, 0, 1320, 2868] }],
                    "show": [9.0, 0.6, 99, 1],
                    "rings": [{ "at": 11.0, "until": 14.0, "rect": [100, 1100, 1120, 560] }]
                }
            ],
            "pointers": [{ "at": 3.2, "out": 7.4, "layer": 0, "from": [1300, 900], "stops": [{ "x": 1690, "y": 566, "at": 4.4, "move": 0.9, "click": true }] }]
        });
        spec["demoData"] = true.into();
        spec["duration"] = 18.into();
    }
    let spec_path = kit.join("specs").join(format!("demo-{id}.json"));
    std::fs::write(&spec_path, serde_json::to_string_pretty(&spec)? + "\n")?;
    println!("created {}", file.display());
    println!("registered {module}::INFO in {}", mod_rs.display());
    println!("created {}", spec_path.display());
    println!("next: cargo build --release && target/release/reel check --spec {}", spec_path.display());
    Ok(())
}

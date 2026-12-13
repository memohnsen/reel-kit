//! Media resolution and staging. Spec and params refer to media as
//! `brand:<path>` (under brands/<brand>/), `kit:<path>` (under the kit root),
//! `capture:<id>` (a spec capture) or a path relative to the spec file.
//! Everything is staged into one flat folder fframes loads at runtime.

use crate::brand::Tokens;
use crate::spec::Spec;
use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const LOGO_REF: &str = "brand:logo";

#[derive(Clone, Debug)]
pub struct MediaEntry {
    pub reference: String,
    pub name: String,
    pub source: PathBuf,
    pub w: u32,
    pub h: u32,
    pub is_video: bool,
    pub mips: bool,
    pub duration: Option<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct MediaIndex {
    pub entries: Vec<MediaEntry>,
}

pub fn is_video_path(p: &Path) -> bool {
    matches!(
        p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(),
        Some("mp4" | "mov" | "m4v" | "webm" | "mkv")
    )
}

fn sanitize(reference: &str, ext: &str) -> String {
    let stem: String = reference
        .rsplit_once('.')
        .map(|(s, _)| s)
        .unwrap_or(reference)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
        .collect();
    format!("{stem}.{ext}")
}

/// Every string in the params tree that names media.
pub fn media_refs(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::String(s) => {
            let lower = s.to_ascii_lowercase();
            let looks_like_file = [".png", ".jpg", ".jpeg", ".mp4", ".mov", ".m4v", ".webm"].iter().any(|e| lower.ends_with(e));
            if s.starts_with("brand:") || s.starts_with("kit:") || s.starts_with("capture:") || looks_like_file {
                out.push(s.clone());
            }
        }
        serde_json::Value::Array(a) => a.iter().for_each(|v| media_refs(v, out)),
        serde_json::Value::Object(o) => o.values().for_each(|v| media_refs(v, out)),
        _ => {}
    }
}

impl MediaIndex {
    pub fn get(&self, reference: &str) -> Option<&MediaEntry> {
        self.entries.iter().find(|e| e.reference == reference)
    }

    pub fn by_name(&self, name: &str) -> Option<&MediaEntry> {
        self.entries.iter().find(|e| e.name == name)
    }

    pub fn logo(&self) -> Option<&MediaEntry> {
        self.get(LOGO_REF)
    }

    pub fn resolve_path(reference: &str, kit_root: &Path, spec_dir: &Path, tokens: &Tokens, spec: &Spec) -> Result<PathBuf> {
        if reference == LOGO_REF {
            return Ok(tokens.logo_path());
        }
        if let Some(rest) = reference.strip_prefix("brand:") {
            return Ok(tokens.dir.join(rest));
        }
        if let Some(rest) = reference.strip_prefix("kit:") {
            return Ok(kit_root.join(rest));
        }
        if let Some(id) = reference.strip_prefix("capture:") {
            let cap = spec.captures.iter().find(|c| c.id == id).with_context(|| format!("params name capture:{id} but the spec has no capture with that id"))?;
            return Ok(resolve_relative(&cap.path, spec_dir));
        }
        Ok(resolve_relative(reference, spec_dir))
    }

    pub fn resolve(kit_root: &Path, spec_dir: &Path, spec: &Spec, tokens: &Tokens) -> Result<MediaIndex> {
        let mut refs = vec![LOGO_REF.to_string()];
        for cap in &spec.captures {
            refs.push(format!("capture:{}", cap.id));
        }
        media_refs(&spec.params, &mut refs);
        let mut index = MediaIndex::default();
        for reference in refs {
            if index.get(&reference).is_some() {
                continue;
            }
            let source = Self::resolve_path(&reference, kit_root, spec_dir, tokens, spec)?;
            if !source.is_file() {
                bail!("media {reference} not found at {}", source.display());
            }
            let is_video = is_video_path(&source);
            let (w, h, duration) = if is_video {
                probe_video(&source)?
            } else {
                let size = imagesize::size(&source).with_context(|| format!("reading image size of {}", source.display()))?;
                (size.width as u32, size.height as u32, None)
            };
            let is_capture = reference.starts_with("capture:");
            let ext = if is_video { "mp4".to_string() } else { source.extension().and_then(|e| e.to_str()).unwrap_or("png").to_ascii_lowercase() };
            index.entries.push(MediaEntry {
                name: sanitize(&reference, &ext),
                reference,
                source,
                w,
                h,
                is_video,
                mips: !is_video && !is_capture,
                duration,
            });
        }
        Ok(index)
    }

    /// Copy (or transcode) every entry into `dir`, with mip copies for icons and logos.
    /// Decoded/transcoded captures and mips are cached under `cache_dir` by content hash.
    pub fn stage(&self, dir: &Path, cache_dir: &Path) -> Result<()> {
        std::fs::create_dir_all(dir)?;
        std::fs::create_dir_all(cache_dir)?;
        for e in &self.entries {
            let bytes = std::fs::read(&e.source).with_context(|| format!("reading {}", e.source.display()))?;
            let hash = hex_digest(&bytes);
            if e.is_video {
                let cached = cache_dir.join(format!("capture-{}.mp4", &hash[..16]));
                if !cached.is_file() {
                    let tmp = cache_dir.join(format!("capture-{}.tmp.mp4", &hash[..16]));
                    run(Command::new("ffmpeg").args(["-v", "error", "-y", "-i"]).arg(&e.source).args([
                        "-an", "-r", "30", "-vf", "scale='min(1080,iw)':-2", "-c:v", "libx264", "-preset", "fast", "-crf", "12", "-g", "15",
                        "-pix_fmt", "yuv420p",
                    ]).arg(&tmp))?;
                    std::fs::rename(&tmp, &cached)?;
                }
                std::fs::copy(&cached, dir.join(&e.name))?;
            } else {
                std::fs::write(dir.join(&e.name), &bytes)?;
                if e.mips {
                    for level in crate::svg::MIP_LEVELS {
                        if level >= e.w.max(e.h) {
                            continue;
                        }
                        let cached = cache_dir.join(format!("mip-{}-{level}.png", &hash[..16]));
                        if !cached.is_file() {
                            run(Command::new("magick").arg(&e.source).args(["-filter", "Lanczos", "-resize", &format!("{level}x{level}")]).arg(format!("PNG32:{}", cached.display())))?;
                        }
                        std::fs::copy(&cached, dir.join(crate::svg::mip_name(&e.name, level)))?;
                    }
                }
            }
        }
        Ok(())
    }
}

pub fn resolve_relative(p: &str, base: &Path) -> PathBuf {
    let path = PathBuf::from(p);
    let joined = if path.is_absolute() { path } else { base.join(path) };
    joined.components().filter(|c| !matches!(c, std::path::Component::CurDir)).collect()
}

pub fn hex_digest(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

pub fn run(cmd: &mut Command) -> Result<()> {
    let out = cmd.output().with_context(|| format!("starting {cmd:?}"))?;
    if !out.status.success() {
        bail!("{cmd:?} failed: {}", String::from_utf8_lossy(&out.stderr));
    }
    Ok(())
}

fn probe_video(p: &Path) -> Result<(u32, u32, Option<f32>)> {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height:format=duration", "-of", "json"])
        .arg(p)
        .output()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    let w = v["streams"][0]["width"].as_u64().unwrap_or(0) as u32;
    let h = v["streams"][0]["height"].as_u64().unwrap_or(0) as u32;
    let d = v["format"]["duration"].as_str().and_then(|s| s.parse().ok());
    if w == 0 || h == 0 {
        bail!("could not read video size of {}", p.display());
    }
    let scale = (1080.0 / w as f32).min(1.0);
    Ok(((w as f32 * scale) as u32, ((h as f32 * scale) as u32) & !1, d))
}

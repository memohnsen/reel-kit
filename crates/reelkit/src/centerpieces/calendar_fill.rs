//! # calendar-fill
//!
//! A month (or N-week) calendar grid draws in, then its meet days (or
//! training days) fill with the accent in a staggered, eased wave; filled cells
//! show their count. One date can take a highlight ring and a caption, and an
//! optional count above the grid tracks the fills as they land.
//!
//! When to use: "how busy is March", "your meets this season", a training
//! week at a glance. MeetCal-first; on Atlas it reads as a training block.
//!
//! ## How to remix
//! - `order`: `diagonal` (default, a sweep), `row`, `column`, or `count`
//!   (busiest days first) changes the wave completely.
//! - `fillFor` and `stagger`: slow and sparse vs a quick cascade.
//! - `month` or `start` + `weeks`; `weekStart` sun/mon.
//! - `highlight`: which day lands the ring, and its caption.
//! - `count`: show the running total above the grid (or leave it to a
//!   composite such as countup-calendar).
//! - `rect`: grid placement and size.

use super::{BuildCx, Centerpiece, CenterpieceInfo, FrameCx, params};
use crate::affine::Affine;
use crate::brand::BrandId;
use crate::components::dates::{MONTHS, civil_from_days, days_in_month, parse_date, weekday};
use crate::components::numbers::format_number;
use crate::display::{Anchor, Node, RectNode, Role, Stroke, TextStyle, tabular_text, text};
use crate::ease::{ease_out_cubic, lerp, progress, spring_critical};
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::collections::BTreeMap;

pub const INFO: CenterpieceInfo = CenterpieceInfo {
    id: "calendar-fill",
    brands: &[BrandId::Meetcal, BrandId::Atlas],
    summary: "A calendar grid whose meet or training days fill in a staggered wave, with a highlighted date and a running count",
    default_duration: 10.0,
    build,
};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HighlightDay {
    pub date: String,
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CountHeader {
    pub label: String,
}

fn d_start() -> f32 {
    0.9
}
fn d_fill_for() -> f32 {
    0.45
}
fn d_stagger() -> f32 {
    0.05
}
fn d_order() -> String {
    "diagonal".into()
}
fn d_week_start() -> String {
    "sun".into()
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Params {
    #[serde(default)]
    pub month: Option<String>,
    #[serde(default)]
    pub start: Option<String>,
    #[serde(default)]
    pub weeks: Option<usize>,
    #[serde(default = "d_week_start")]
    pub week_start: String,
    /// Date -> count (1 if you only mark the day).
    pub filled: BTreeMap<String, u32>,
    #[serde(default)]
    pub highlight: Option<HighlightDay>,
    #[serde(default)]
    pub count: Option<CountHeader>,
    #[serde(default)]
    pub rect: Option<[f32; 4]>,
    #[serde(default = "d_start")]
    pub start_at: f32,
    #[serde(default = "d_fill_for")]
    pub fill_for: f32,
    #[serde(default = "d_stagger")]
    pub stagger: f32,
    #[serde(default = "d_order")]
    pub order: String,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Clone, Debug)]
struct Cell {
    day: i64,
    row: usize,
    col: usize,
    in_month: bool,
    count: u32,
    fill_at: Option<f32>,
}

#[derive(Debug)]
pub struct CalendarFill {
    p: Params,
    cells: Vec<Cell>,
    rows: usize,
    grid: [f32; 4],
    cell: f32,
    gap: f32,
    header_y: f32,
    count_y: f32,
    highlight: Option<(usize, f32)>,
    pub fills_done: f32,
}

pub fn build_calendar(p: Params, cx: &BuildCx) -> Result<CalendarFill> {
    let mon_first = p.week_start.eq_ignore_ascii_case("mon");
    let (first, last, month) = match (&p.month, &p.start) {
        (Some(m), _) => {
            let d = parse_date(&format!("{m}-01")).with_context(|| format!("bad month {m:?}, use YYYY-MM"))?;
            let (y, mo, _) = civil_from_days(d);
            (d, d + days_in_month(y, mo) as i64 - 1, Some(mo))
        }
        (None, Some(s)) => {
            let d = parse_date(s).with_context(|| format!("bad start date {s:?}"))?;
            (d, d + 7 * p.weeks.unwrap_or(4) as i64 - 1, None)
        }
        _ => bail!("calendar-fill needs `month` (YYYY-MM) or `start` + `weeks`"),
    };
    let lead = |d: i64| if mon_first { (weekday(d) + 6) % 7 } else { weekday(d) } as i64;
    let grid_start = first - lead(first);
    let grid_end = last + (6 - lead(last));
    let total = (grid_end - grid_start + 1) as usize;
    let rows = total / 7;
    let mut filled = BTreeMap::new();
    for (k, v) in &p.filled {
        filled.insert(parse_date(k).with_context(|| format!("bad filled date {k:?}"))?, *v);
    }
    let mut cells: Vec<Cell> = (0..total)
        .map(|i| {
            let day = grid_start + i as i64;
            let in_range = day >= first && day <= last;
            let in_month = in_range && month.map(|m| civil_from_days(day).1 == m).unwrap_or(true);
            Cell { day, row: i / 7, col: i % 7, in_month, count: if in_month { filled.get(&day).copied().unwrap_or(0) } else { 0 }, fill_at: None }
        })
        .collect();
    let mut order: Vec<usize> = (0..cells.len()).filter(|&i| cells[i].count > 0).collect();
    match p.order.as_str() {
        "row" => order.sort_by_key(|&i| (cells[i].row, cells[i].col)),
        "column" => order.sort_by_key(|&i| (cells[i].col, cells[i].row)),
        "count" => order.sort_by_key(|&i| std::cmp::Reverse(cells[i].count)),
        _ => order.sort_by_key(|&i| (cells[i].row + cells[i].col, cells[i].row)),
    }
    let grid_in = 0.6;
    for (k, &i) in order.iter().enumerate() {
        cells[i].fill_at = Some(p.start_at + grid_in + k as f32 * p.stagger);
    }
    let fills_done = p.start_at + grid_in + order.len().saturating_sub(1) as f32 * p.stagger + p.fill_for;
    let stage = cx.stage;
    let rect = p.rect.unwrap_or(stage);
    let gap = 10.0;
    let head = if p.count.is_some() { 250.0 } else { 0.0 } + if p.title.is_some() { 70.0 } else { 0.0 };
    let cell_w = (rect[2] - gap * 6.0) / 7.0;
    let caption = if p.highlight.as_ref().is_some_and(|h| h.label.is_some()) { 96.0 } else { 0.0 };
    let cell_h_avail = (rect[3] - head - 60.0 - caption - gap * (rows as f32 - 1.0)) / rows as f32;
    let cell = cell_w.min(cell_h_avail);
    let grid_w = cell * 7.0 + gap * 6.0;
    let grid_h = cell * rows as f32 + gap * (rows as f32 - 1.0);
    let grid = [rect[0], rect[1] + head + 60.0, grid_w, grid_h];
    let highlight = match &p.highlight {
        Some(h) => {
            let d = parse_date(&h.date).with_context(|| format!("bad highlight date {:?}", h.date))?;
            let i = cells.iter().position(|c| c.day == d && c.in_month).with_context(|| format!("highlight {} is not in the grid", h.date))?;
            Some((i, fills_done + 0.15))
        }
        None => None,
    };
    Ok(CalendarFill { header_y: rect[1] + head + 40.0, count_y: rect[1] + if p.title.is_some() { 70.0 } else { 0.0 }, p, cells, rows, grid, cell, gap, highlight, fills_done })
}

fn build(v: &serde_json::Value, cx: &BuildCx) -> Result<Box<dyn Centerpiece>> {
    Ok(Box::new(build_calendar(params(v)?, cx)?))
}

impl CalendarFill {
    fn fill_k(&self, c: &Cell, t: f32) -> f32 {
        c.fill_at.map(|a| ease_out_cubic(progress(t, a, self.p.fill_for))).unwrap_or(0.0)
    }

    /// Running total of the fills at `t` (eased, so a header can count with them).
    pub fn total_at(&self, t: f32) -> f64 {
        self.cells.iter().map(|c| c.count as f64 * self.fill_k(c, t) as f64).sum()
    }

    pub fn total(&self) -> u32 {
        self.cells.iter().map(|c| c.count).sum()
    }

    pub fn grid_rect(&self) -> [f32; 4] {
        self.grid
    }

    pub fn highlight_at(&self) -> Option<f32> {
        self.highlight.map(|h| h.1)
    }

    pub fn grid_nodes(&self, cx: &FrameCx) -> Vec<Node> {
        let t = cx.t;
        let tokens = cx.tokens;
        let p = &self.p;
        let grid_k = ease_out_cubic(progress(t, p.start_at, 0.6));
        if grid_k <= 0.0 {
            return Vec::new();
        }
        let mut v = Vec::new();
        let label_weight = tokens.font.label_weight;
        let head_style = TextStyle { size: 24.0, weight: label_weight, letter_spacing_em: 0.0, fill: tokens.colors.secondary };
        let names = if p.week_start.eq_ignore_ascii_case("mon") { ["M", "T", "W", "T", "F", "S", "S"] } else { ["S", "M", "T", "W", "T", "F", "S"] };
        for (i, n) in names.iter().enumerate() {
            let x = self.grid[0] + i as f32 * (self.cell + self.gap) + self.cell / 2.0;
            v.push(text(cx.fonts, format!("calendar.head{i}"), Role::Centerpiece, x, self.header_y, n, head_style, Anchor::Middle).opacity(grid_k).into());
        }
        if let Some(title) = &p.title {
            let st = TextStyle { size: 34.0, weight: tokens.font.display_weight, letter_spacing_em: 0.0, fill: tokens.colors.ink };
            v.push(text(cx.fonts, "calendar.title", Role::Centerpiece, self.grid[0], self.count_y - 24.0, title, st, Anchor::Start).opacity(grid_k).into());
        }
        let num_style = TextStyle { size: (self.cell * 0.24).max(18.0), weight: label_weight, letter_spacing_em: 0.0, fill: tokens.colors.secondary };
        let count_style = TextStyle { size: (self.cell * 0.3).max(20.0), weight: tokens.font.display_weight, letter_spacing_em: 0.0, fill: tokens.colors.ink };
        let rx = (self.cell * 0.16).min(16.0);
        for (i, c) in self.cells.iter().enumerate() {
            let x = self.grid[0] + c.col as f32 * (self.cell + self.gap);
            let y = self.grid[1] + c.row as f32 * (self.cell + self.gap);
            let wave = ease_out_cubic(progress(t, p.start_at + (c.row + c.col) as f32 * 0.03, 0.5));
            if wave <= 0.0 {
                continue;
            }
            let rise = 18.0 * (1.0 - wave);
            let alpha = if c.in_month { wave } else { wave * 0.35 };
            let mut kids: Vec<Node> = vec![RectNode::new(format!("calendar.cell{i}"), Role::Centerpiece, x, y, self.cell, self.cell).stroke(Stroke::solid(tokens.colors.border, 1.5)).rx(rx).into()];
            let k = self.fill_k(c, t);
            if k > 0.0 {
                let s = lerp(0.55, 1.0, k);
                let fill = RectNode::new(format!("calendar.fill{i}"), Role::Centerpiece, x, y, self.cell, self.cell).fill(tokens.colors.accent).rx(rx).opacity(k);
                kids.push(Node::group(vec![fill.into()]).transform(Affine::scale_about(s, s, x + self.cell / 2.0, y + self.cell / 2.0)).node());
            }
            let (_, _, dom) = civil_from_days(c.day);
            let ns = TextStyle { fill: tokens.colors.secondary.mix(tokens.colors.ink, k), ..num_style };
            kids.push(text(cx.fonts, format!("calendar.day{i}"), Role::Centerpiece, x + 12.0, y + 12.0 + num_style.size * 0.75, &dom.to_string(), ns, Anchor::Start).into());
            if c.count > 1 && k > 0.0 {
                kids.push(text(cx.fonts, format!("calendar.count{i}"), Role::Centerpiece, x + self.cell - 12.0, y + self.cell - 14.0, &c.count.to_string(), count_style, Anchor::End).opacity(k).into());
            }
            v.push(Node::group(kids).opacity(alpha).transform(Affine::translate(0.0, rise)).node());
        }
        if let (Some((i, at)), Some(h)) = (self.highlight, &p.highlight) {
            let k = spring_critical(t - at, 11.0);
            if k > 0.0 {
                let c = &self.cells[i];
                let x = self.grid[0] + c.col as f32 * (self.cell + self.gap);
                let y = self.grid[1] + c.row as f32 * (self.cell + self.gap);
                let s = lerp(1.35, 1.0, k);
                let ring = RectNode::new("calendar.highlight.ring", Role::Centerpiece, x - 7.0, y - 7.0, self.cell + 14.0, self.cell + 14.0)
                    .stroke(Stroke::solid(tokens.colors.ink, 4.0))
                    .rx(rx + 6.0)
                    .opacity(k);
                v.push(Node::group(vec![ring.into()]).transform(Affine::scale_about(s, s, x + self.cell / 2.0, y + self.cell / 2.0)).node());
                if let Some(label) = &h.label {
                    let st = TextStyle { size: 40.0, weight: tokens.font.display_weight, letter_spacing_em: tokens.font.display_letter_spacing_em, fill: tokens.colors.ink };
                    let ly = self.grid[1] + self.grid[3] + 70.0 + 16.0 * (1.0 - k);
                    v.push(text(cx.fonts, "calendar.highlight.label", Role::Centerpiece, self.grid[0], ly, label, st, Anchor::Start).opacity(k).into());
                }
            }
        }
        v
    }

    pub fn count_nodes(&self, cx: &FrameCx) -> Vec<Node> {
        let Some(c) = &self.p.count else { return Vec::new() };
        let k = ease_out_cubic(progress(cx.t, self.p.start_at, 0.5));
        if k <= 0.0 {
            return Vec::new();
        }
        let tokens = cx.tokens;
        let ns = TextStyle { size: 150.0, weight: tokens.font.display_weight, letter_spacing_em: tokens.font.display_letter_spacing_em, fill: tokens.colors.ink };
        let ls = TextStyle { size: 40.0, weight: tokens.font.display_weight, letter_spacing_em: tokens.font.display_letter_spacing_em, fill: tokens.colors.accent };
        let base = self.count_y + 140.0;
        let value = format_number(self.total_at(cx.t).round(), 0);
        vec![Node::group(vec![
            tabular_text(cx.fonts, "calendar.total", Role::Centerpiece, self.grid[0], base, &value, ns, Anchor::Start).into(),
            text(cx.fonts, "calendar.total.label", Role::Centerpiece, self.grid[0], base + 58.0, &c.label, ls, Anchor::Start).into(),
        ])
        .opacity(k)
        .node()]
    }

    pub fn month_name(&self) -> Option<&'static str> {
        self.p.month.as_ref().and_then(|m| parse_date(&format!("{m}-01"))).map(|d| MONTHS[(civil_from_days(d).1 - 1) as usize])
    }

    pub fn rows(&self) -> usize {
        self.rows
    }
}

impl Centerpiece for CalendarFill {
    fn nodes(&self, cx: &FrameCx) -> Vec<Node> {
        let mut v = self.count_nodes(cx);
        v.extend(self.grid_nodes(cx));
        v
    }
}

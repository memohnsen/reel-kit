//! # countup-calendar (composite of number-countup + calendar-fill)
//!
//! A big MeetCal-style stat counts up in step with a calendar filling below
//! it: every meet day that lands adds to the number, and the progress line
//! under the number fills with the calendar. Then one date takes the
//! highlight ring and its caption. Registered as one centerpiece so the reuse
//! lint stays meaningful.
//!
//! When to use: "N meets in <month>", a busy season, a data reel that needs
//! both the number and where it comes from.
//!
//! ## How to remix
//! - Everything in `calendar` (order, stagger, month, highlight) changes the
//!   wave and therefore the count's rhythm.
//! - `stat.label`, `size`, `y`: the number's size and how high it sits.
//! - `progress`: hide the line for a cleaner look.
//! - `calendarRect`: move the grid lower or make it narrower.

use super::calendar_fill::{CalendarFill, Params as CalParams, build_calendar};
use super::number_countup::stat_nodes;
use super::{BuildCx, Centerpiece, CenterpieceInfo, FrameCx, params};
use crate::brand::BrandId;
use crate::components::numbers::format_number;
use crate::display::{Node, RectNode, Role};
use crate::ease::{ease_out_cubic, progress};
use anyhow::{Result, bail};
use serde::Deserialize;

pub const INFO: CenterpieceInfo = CenterpieceInfo {
    id: "countup-calendar",
    brands: &[BrandId::Meetcal, BrandId::Atlas],
    summary: "Composite: a big stat counts up in step with a calendar whose meet days fill below it, then one date is highlighted",
    default_duration: 11.0,
    build,
};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StatParams {
    label: String,
    #[serde(default)]
    suffix: Option<String>,
}

fn d_size() -> f32 {
    190.0
}
fn d_label() -> f32 {
    44.0
}
fn yes() -> bool {
    true
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Params {
    stat: StatParams,
    calendar: CalParams,
    #[serde(default = "d_size")]
    size: f32,
    #[serde(default = "d_label")]
    label_size: f32,
    #[serde(default)]
    y: Option<f32>,
    #[serde(default)]
    calendar_rect: Option<[f32; 4]>,
    #[serde(default = "yes")]
    progress: bool,
}

#[derive(Debug)]
pub struct CountupCalendar {
    p: Params,
    cal: CalendarFill,
    x: f32,
    y: f32,
    line_y: f32,
    width: f32,
}

fn build(v: &serde_json::Value, cx: &BuildCx) -> Result<Box<dyn Centerpiece>> {
    let mut p: Params = params(v)?;
    if p.calendar.count.is_some() {
        bail!("countup-calendar draws its own count; drop `calendar.count`");
    }
    let s = cx.stage;
    let y = p.y.unwrap_or(s[1] + cx.fonts.vmetrics(cx.tokens.font.display_weight).cap * p.size + 20.0);
    let line_y = y + p.label_size * 1.55 + 34.0;
    let cal_rect = p.calendar_rect.unwrap_or([s[0], line_y + 10.0 - 60.0 + 40.0, s[2], s[1] + s[3] - (line_y + 10.0 - 60.0 + 40.0)]);
    p.calendar.rect = Some(cal_rect);
    let cal = build_calendar(p.calendar.clone(), cx)?;
    Ok(Box::new(CountupCalendar { x: s[0], y, line_y, width: s[2], p, cal }))
}

impl Centerpiece for CountupCalendar {
    fn nodes(&self, cx: &FrameCx) -> Vec<Node> {
        let t = cx.t;
        let k = ease_out_cubic(progress(t, self.p.calendar.start_at - 0.2, 0.5));
        let mut v = Vec::new();
        if k > 0.0 {
            let value = format!("{}{}", format_number(self.cal.total_at(t).round(), 0), self.p.stat.suffix.clone().unwrap_or_default());
            let kids = stat_nodes(cx, "countup-calendar.stat", self.x, self.y + 60.0 * (1.0 - k), &value, &self.p.stat.label, self.p.size, self.p.label_size);
            v.push(Node::group(kids).opacity(k).node());
            if self.p.progress {
                let total = self.cal.total().max(1) as f32;
                let fill = (self.cal.total_at(t) as f32 / total).clamp(0.0, 1.0);
                v.push(RectNode::new("countup-calendar.track", Role::Centerpiece, self.x, self.line_y, self.width, 6.0).fill(cx.tokens.colors.border).rx(3.0).opacity(k).into());
                if fill > 0.0 {
                    v.push(RectNode::new("countup-calendar.fill", Role::Centerpiece, self.x, self.line_y, self.width * fill, 6.0).fill(cx.tokens.colors.accent).rx(3.0).opacity(k).into());
                }
            }
        }
        v.extend(self.cal.grid_nodes(cx));
        v
    }
}

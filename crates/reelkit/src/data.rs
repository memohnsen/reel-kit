//! The numbers behind a data reel, written once in the spec's `data` block. Charts draw
//! from it, headlines quote it as `{series.row}`, and any number typed into the copy
//! instead is checked against it, so a headline cannot disagree with its chart.
//!
//! ```json
//! "data": {
//!   "filter": "Adults at local meets, 2014 to 2021",
//!   "series": {
//!     "second-meet": {
//!       "counted": "athletes",
//!       "rows": [{ "label": "Bombed out", "count": 56, "n": 87 }]
//!     }
//!   }
//! }
//! ```
//!
//! - `filter`: which results were counted. It stays on screen for the whole reel.
//! - `counted`: what `n` counts (athletes, attempts, classes). Shown with the sample size.
//! - A row is a `count` out of `n`, which works out its own percentage, or a `value`.
//!   Every row needs a sample size: its own `n`, or one `n` for the whole series.
//! - `unit`: written after each value (default `%`). `decimals`: default 0.
//! - `name`: the series' name in a chart that compares two. `note`: a row's small print.

use crate::components::numbers::format_number;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Data {
    pub filter: String,
    pub series: BTreeMap<String, Series>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(try_from = "SeriesSpec")]
pub struct Series {
    pub name: Option<String>,
    pub counted: String,
    pub unit: String,
    pub decimals: usize,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Row {
    pub label: String,
    pub value: f64,
    /// The sample behind `value`.
    pub n: u64,
    pub count: Option<u64>,
    pub note: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SeriesSpec {
    name: Option<String>,
    counted: String,
    #[serde(default = "percent")]
    unit: String,
    #[serde(default)]
    decimals: usize,
    n: Option<u64>,
    rows: Vec<RowSpec>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RowSpec {
    label: String,
    value: Option<f64>,
    count: Option<u64>,
    n: Option<u64>,
    note: Option<String>,
}

fn percent() -> String {
    "%".into()
}

impl TryFrom<SeriesSpec> for Series {
    type Error = anyhow::Error;

    fn try_from(s: SeriesSpec) -> Result<Series> {
        if s.rows.is_empty() || s.counted.trim().is_empty() {
            bail!("a series needs `rows`, and `counted` to say what its sample size counts");
        }
        let mut rows: Vec<Row> = Vec::new();
        for r in s.rows {
            let label = r.label;
            let n = r.n.or(s.n).filter(|n| *n > 0).with_context(|| format!("row {label:?} needs a sample size: give it `n`, or give the series one"))?;
            let value = match (r.value, r.count) {
                (Some(v), None) => v,
                (None, Some(count)) if s.unit == "%" && count <= n => 100.0 * count as f64 / n as f64,
                (None, Some(_)) => bail!("row {label:?}: `count` is a part of `n` and gives a percentage; use `value` for anything else"),
                _ => bail!("row {label:?} needs either `value` or `count`"),
            };
            if !value.is_finite() || value < 0.0 || (s.unit == "%" && value > 100.0) {
                bail!("row {label:?} has the value {value}{}", s.unit);
            }
            if rows.iter().any(|x| x.label == label) {
                bail!("two rows are labelled {label:?}");
            }
            rows.push(Row { label, value, n, count: r.count, note: r.note });
        }
        Ok(Series { name: s.name, counted: s.counted, unit: s.unit, decimals: s.decimals, rows })
    }
}

impl Series {
    /// A value of this series as it is written on screen.
    pub fn format(&self, value: f64) -> String {
        format!("{}{}", format_number(value, self.decimals), self.unit)
    }

    pub fn position(&self, label: &str) -> Result<usize> {
        self.rows.iter().position(|r| r.label == label).with_context(|| format!("no row is labelled {label:?}"))
    }

    /// The sample behind these rows: `7,949 athletes`, or `87 to 2,989 athletes`.
    pub fn sample(&self) -> String {
        let n = |v: u64| format_number(v as f64, 0);
        let (min, max) = self.rows.iter().fold((u64::MAX, 0), |(lo, hi), r| (lo.min(r.n), hi.max(r.n)));
        if min == max { format!("{} {}", n(max), self.counted) } else { format!("{} to {} {}", n(min), n(max), self.counted) }
    }
}

/// A number the copy states as a fact about the data.
enum Claim {
    /// `41%`, kept as written so it compares at its own precision.
    Percent(String),
    /// `1 in 4`, `8 out of 10`, `56 of 87`.
    Ratio(u64, u64),
    /// `12,367`.
    Count(u64),
}

fn claims(text: &str) -> Vec<(String, Claim)> {
    let words: Vec<&str> = text.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric() && c != '%')).collect();
    let word = |i: usize| words.get(i).copied().unwrap_or("");
    let mut out = Vec::new();
    for (i, w) in words.iter().enumerate() {
        let number = w.trim_end_matches('%');
        if (number != *w || word(i + 1) == "percent") && number.parse::<f64>().is_ok() {
            out.push((format!("{number}%"), Claim::Percent(number.to_string())));
            continue;
        }
        let whole = |w: &str| w.replace(',', "").parse::<u64>().ok();
        let Some(a) = whole(w) else { continue };
        let of = match (word(i + 1), word(i + 2)) {
            ("in" | "of", b) => whole(b),
            ("out", "of") => whole(word(i + 3)),
            _ => None,
        };
        match of {
            // A second number under the first is not a share, e.g. "80 in 2".
            Some(b) if a <= b && b > 0 => out.push((format!("{a} in {b}"), Claim::Ratio(a, b))),
            _ if w.contains(',') => out.push((w.to_string(), Claim::Count(a))),
            _ => {}
        }
    }
    out
}

impl Data {
    pub fn series(&self, id: &str) -> Result<&Series> {
        self.series.get(id).with_context(|| format!("data has no series {id:?}"))
    }

    /// `text` with every `{series.row}` replaced by that row's value.
    pub fn fill(&self, text: &str) -> Result<String> {
        let mut out = String::new();
        let mut rest = text;
        while let Some((before, after)) = rest.split_once('{') {
            let (quoted, tail) = after.split_once('}').with_context(|| format!("{text:?} has a {{ without a }}"))?;
            let (id, label) = quoted.split_once('.').with_context(|| format!("{{{quoted}}} should be {{series.row}}"))?;
            let series = self.series(id)?;
            out.push_str(before);
            out.push_str(&series.format(series.rows[series.position(label)?].value));
            rest = tail;
        }
        Ok(out + rest)
    }

    /// The numbers `text` states that no row backs up. A percentage may also be what a row
    /// leaves over (36% missed, from 64% made), and a ratio may be rounded by up to a tenth.
    /// `rules` are percentages a chart marks as a reference, such as the 80% rule.
    pub fn unsupported(&self, text: &str, rules: &[f64]) -> Vec<String> {
        let drawn = || self.series.values().filter(|s| s.unit == "%").flat_map(|s| &s.rows).flat_map(|r| [r.value, 100.0 - r.value]);
        let shares = || drawn().chain(rules.iter().copied());
        let rows = || self.series.values().flat_map(|s| &s.rows);
        claims(text)
            .into_iter()
            .filter(|(_, claim)| match claim {
                Claim::Percent(p) => {
                    let decimals = p.split_once('.').map_or(0, |(_, d)| d.len());
                    !shares().any(|v| format_number(v, decimals) == *p)
                }
                // `56 of 87` names the people counted; `6 in 10` rounds a share.
                Claim::Ratio(a, b) if *a > 1 && *b > 10 => rows().all(|r| r.count != Some(*a) || r.n != *b),
                Claim::Ratio(a, b) => {
                    let share = 100.0 * *a as f64 / *b as f64;
                    !shares().any(|v| (share - v).abs() <= v * 0.1)
                }
                Claim::Count(c) => !rows().any(|r| r.n == *c || r.count == Some(*c) || r.value.round() == *c as f64),
            })
            .map(|(said, _)| said)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> Data {
        serde_json::from_value(serde_json::json!({
            "filter": "Test meets",
            "series": {
                "made": { "counted": "attempts", "n": 5000, "rows": [{ "label": "2nd", "value": 64.4 }] },
                "back": { "counted": "athletes", "rows": [{ "label": "Bombed out", "count": 56, "n": 87 }, { "label": "Everyone else", "count": 1886, "n": 2989 }] },
                "tight": { "counted": "classes", "rows": [{ "label": "1 kg", "value": 23.9, "n": 660 }] },
                "loads": { "counted": "attempts", "unit": "", "n": 90000, "rows": [{ "label": "140 kg", "value": 12367 }] }
            }
        }))
        .unwrap()
    }

    #[test]
    fn headlines_quote_the_charts_numbers() {
        let d = data();
        assert_eq!(d.fill("{back.Bombed out} return, {loads.140 kg} loads").unwrap(), "64% return, 12,367 loads");
        assert!(d.fill("{back.Bombed}").is_err());
        assert!(d.fill("{gone.2nd}").is_err());
        assert_eq!(d.series["back"].sample(), "87 to 2,989 athletes");
    }

    #[test]
    fn typed_numbers_must_come_from_the_data() {
        let d = data();
        let bad = |s: &str| d.unsupported(s, &[]);
        for ok in ["64% make it", "36% miss it", "64.4%, not more", "1 in 4 medals", "6 in 10", "2 out of 3", "56 of 87 came back", "140 kg: 12,367.", "Snatch 100 kg in 2026", "From your 7th meet"] {
            assert_eq!(bad(ok), Vec::<String>::new(), "{ok}");
        }
        // The headline that passed lint over a chart of 64%: "41% missed their second".
        assert_eq!(bad("41% missed their second"), ["41%"]);
        assert_eq!(bad("65 percent"), ["65%"]);
        assert_eq!(d.unsupported("The 80% rule, not 85%", &[80.0]), ["85%"]);
        assert_eq!(bad("64.5% make it"), ["64.5%"]);
        assert_eq!(bad("1 in 3 medals"), Vec::<String>::new()); // 36% miss
        assert_eq!(bad("1 in 5 medals"), ["1 in 5"]);
        assert_eq!(bad("57 of 87 came back"), ["57 in 87"]);
        assert_eq!(bad("12,376 attempts"), ["12,376"]);
    }

    #[test]
    fn rows_without_a_sample_or_with_two_values_are_refused() {
        let parse = |row: serde_json::Value| serde_json::from_value::<Series>(serde_json::json!({ "counted": "athletes", "rows": [row] })).map_err(|e| e.to_string());
        assert!(parse(serde_json::json!({ "label": "a", "value": 10 })).unwrap_err().contains("sample size"));
        assert!(parse(serde_json::json!({ "label": "a", "count": 9, "n": 8 })).is_err());
        assert!(parse(serde_json::json!({ "label": "a", "value": 10, "count": 1, "n": 8 })).is_err());
        assert!(parse(serde_json::json!({ "label": "a", "value": 101, "n": 8 })).is_err());
        assert!(parse(serde_json::json!({ "label": "a", "value": 10, "n": 8, "x": 1 })).is_err());
    }
}

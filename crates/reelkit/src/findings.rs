//! Lint and validation findings.

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Level {
    Error,
    Warn,
    Info,
}

#[derive(Clone, Debug, Serialize)]
pub struct Finding {
    pub level: Level,
    pub code: String,
    pub message: String,
}

impl Finding {
    pub fn error(code: &str, message: impl Into<String>) -> Finding {
        Finding { level: Level::Error, code: code.into(), message: message.into() }
    }
    pub fn warn(code: &str, message: impl Into<String>) -> Finding {
        Finding { level: Level::Warn, code: code.into(), message: message.into() }
    }
    pub fn info(code: &str, message: impl Into<String>) -> Finding {
        Finding { level: Level::Info, code: code.into(), message: message.into() }
    }
}

pub fn has_errors(f: &[Finding]) -> bool {
    f.iter().any(|x| x.level == Level::Error)
}

pub fn codes(f: &[Finding], level: Level) -> Vec<String> {
    f.iter().filter(|x| x.level == level).map(|x| x.code.clone()).collect()
}

/// A short, readable report.
pub fn report(title: &str, findings: &[Finding]) -> String {
    let mut out = format!("{title}\n");
    let errors = findings.iter().filter(|f| f.level == Level::Error).count();
    let warns = findings.iter().filter(|f| f.level == Level::Warn).count();
    for level in [Level::Error, Level::Warn, Level::Info] {
        for f in findings.iter().filter(|f| f.level == level) {
            let tag = match level {
                Level::Error => "ERROR",
                Level::Warn => "WARN ",
                Level::Info => "INFO ",
            };
            out.push_str(&format!("  {tag} [{}] {}\n", f.code, f.message));
        }
    }
    out.push_str(&format!("  => {} error(s), {} warning(s): {}\n", errors, warns, if errors == 0 { "PASS" } else { "FAIL" }));
    out
}

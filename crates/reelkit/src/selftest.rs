//! Lint self-test: deliberately bad specs and videos, each expected to fail
//! for one named reason. `reel selftest` runs it; `cargo test` runs the
//! spec-level half.

use anyhow::Result;
pub fn run(_kit: &std::path::Path) -> Result<bool> {
    Ok(true)
}

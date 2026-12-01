//! Where Criterion keeps the suites' results, which the `report` binary reads

use std::env;
use std::path::{Path, PathBuf};

/// The directory of a suite's Criterion results, named `name`
///
/// It's `$CRITERION_HOME`, where Criterion keeps every suite's results when
/// it's set, or else `name` in `$CARGO_TARGET_DIR` or the workspace's
/// `target`. The comparison's results are in Criterion's own `criterion`,
/// and each other suite names a directory of its own, so that the report
/// reads them apart.
#[must_use]
pub fn criterion_directory(name: &str) -> PathBuf {
    if let Some(home) = env::var_os("CRITERION_HOME") {
        return PathBuf::from(home);
    }

    env::var_os("CARGO_TARGET_DIR")
        .map_or_else(
            || Path::new(env!("CARGO_MANIFEST_DIR")).join("../target"),
            PathBuf::from,
        )
        .join(name)
}

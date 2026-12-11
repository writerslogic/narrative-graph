use anyhow::{ensure, Result};
use serde::Deserialize;

use super::scene::Span;

#[derive(Deserialize)]
pub struct Clause {
    pub head: Span,
    pub nominal: Span,
    pub verb: Span,
    pub lemma: String,
    pub complement: bool,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Evidence {
    pub clusters: Vec<Vec<Span>>,
    pub clauses: Vec<Clause>,
}

impl Evidence {
    pub(super) fn validate(&self, len: usize) -> Result<()> {
        let valid = |[a, b]: Span| a < b && b <= len;
        ensure!(
            self.clusters.iter().flatten().copied().all(valid)
                && self.clauses.iter().all(|clause| {
                    valid(clause.head)
                        && valid(clause.nominal)
                        && valid(clause.verb)
                        && clause.nominal[0] <= clause.head[0]
                        && clause.head[1] <= clause.nominal[1]
                }),
            "local model returned an invalid source range"
        );
        Ok(())
    }
}

//! The move and borrow checks of the typed program (`carrot_check`), through a memo.

use crate::stats::RevisionStats;
use carrot_diag::{Diagnostics, SourceMap};
use carrot_sema::Edit;
use carrot_tir::Program;

#[derive(Default)]
pub(crate) struct MemoryCache {}

impl MemoryCache {
    pub(crate) fn apply_edits(&mut self, _edits: &[Edit], _sources: &SourceMap) {}

    pub(crate) fn clear(&mut self) {}

    pub(crate) fn check(&mut self, program: &mut Program, diags: &mut Diagnostics, _stats: &mut RevisionStats) {
        carrot_check::check(program, diags);
    }
}

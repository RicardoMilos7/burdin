//! The move and borrow checks of the typed program (`carrot_check`), through a memo (`spec/query.md`, QL3).
//!
//! What the checks find in a body depends on its code, on the rest of the program apart from its bodies, and on the
//! return-origin summaries of the functions it calls. The body cache ([`carrot_sema::CheckCache`]) already says the
//! first two: every function and closure of a checked program comes from one of its entries, and the program has a
//! fingerprint of its declarations, generic instances, and registries ([`carrot_sema::BodyKeys`]). So the memo keeps
//! each body's outcome under the entry it came from, and hands it back when the next program has the same fingerprint
//! and takes the body from the same entry; `carrot_check` decides from the summaries whether it still holds. The
//! outcomes hold spans, which [`MemoryCache::apply_edits`] moves with the text, as the body cache moves its own.

use crate::stats::RevisionStats;
use carrot_check::{Body, Earlier, Outcome, Summary};
use carrot_diag::{Diagnostics, Span};
use carrot_sema::{BodyKeys, Edit};
use carrot_tir::Program;
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct MemoryCache {
    /// The fingerprint of the program the outcomes were found in.
    program: Option<u128>,
    /// The outcome of each function body, by the body cache entry it came from.
    functions: HashMap<u128, Outcome>,
    /// The outcome of each closure, by the entry of the body that created it and its place among that body's closures.
    closures: HashMap<(u128, usize), Outcome>,
    /// The final return-origin summary of every function the checks looked at, by its index.
    summaries: HashMap<usize, Summary>,
}

impl MemoryCache {
    /// Moves every span an outcome holds across the edits, and drops the outcomes an edit touches.
    pub(crate) fn apply_edits(&mut self, edits: &[Edit]) {
        if edits.is_empty() {
            return;
        }
        let keep = |outcome: &mut Outcome| {
            let mut keep = true;
            outcome.for_each_span_mut(&mut |span: &mut Span| {
                for edit in edits.iter().filter(|e| e.file == span.file) {
                    if span.hi <= edit.lo {
                        // before the edit: unchanged
                    } else if span.lo >= edit.hi {
                        let delta = i64::from(edit.new_len) - i64::from(edit.hi - edit.lo);
                        span.lo = (i64::from(span.lo) + delta) as u32;
                        span.hi = (i64::from(span.hi) + delta) as u32;
                    } else {
                        keep = false;
                    }
                }
            });
            keep
        };
        self.functions.retain(|_, outcome| keep(outcome));
        self.closures.retain(|_, outcome| keep(outcome));
    }

    pub(crate) fn clear(&mut self) {
        *self = MemoryCache::default();
    }

    /// Runs the checks on `program`, whose bodies came from the body cache entries `keys` names, reusing what an
    /// earlier program with the same fingerprint found for the bodies it shares with this one.
    pub(crate) fn check(
        &mut self,
        program: &mut Program,
        keys: &BodyKeys,
        diags: &mut Diagnostics,
        stats: &mut RevisionStats,
    ) {
        let Some(fingerprint) = keys.program else {
            // A program the body cache did not see (a run with the cache off) is checked in full, and the memo stays
            // as it was for the next program the cache sees.
            let run = carrot_check::check_reusing(program, diags, None);
            stats.memory_checked = run.checked.iter().map(|&i| program.functions[i].name.clone()).collect();
            return;
        };
        if self.program != Some(fingerprint) {
            self.clear();
        }
        let MemoryCache { functions, closures, summaries, .. } = self;
        let mut outcome = |body: Body| match body {
            Body::Function(i) => keys.functions.get(&i).and_then(|key| functions.remove(key)),
            Body::Closure(c) => keys.closures.get(&c).and_then(|key| closures.remove(key)),
        };
        let summary = |i: usize| summaries.get(&i).cloned();
        let run =
            carrot_check::check_reusing(program, diags, Some(Earlier { outcome: &mut outcome, summary: &summary }));

        // The memo now holds what this program found: an outcome the program did not use is gone with it.
        *self = MemoryCache { program: Some(fingerprint), ..MemoryCache::default() };
        let mut looked_at = 0usize;
        for (body, outcome) in run.outcomes {
            match body {
                Body::Function(i) => {
                    looked_at += 1;
                    if let Some(last) = outcome.summaries.last() {
                        self.summaries.insert(i, last.clone());
                    }
                    if let Some(&key) = keys.functions.get(&i) {
                        self.functions.insert(key, outcome);
                    }
                }
                Body::Closure(c) => {
                    if let Some(&key) = keys.closures.get(&c) {
                        self.closures.insert(key, outcome);
                    }
                }
            }
        }
        stats.memory_reused = looked_at - run.checked.len();
        stats.memory_checked = run.checked.iter().map(|&i| program.functions[i].name.clone()).collect();
    }
}

//! The move and borrow checks of the typed program (`carrot_check`), through a memo (`spec/query.md`, QL3).
//!
//! What the checks find in a body depends on its code, on the rest of the program apart from its bodies, and on the
//! return-origin summaries of the functions it calls. The body cache ([`carrot_sema::CheckCache`]) already says the
//! first two: every function and closure of a checked program comes from one of its entries, and the program has a
//! fingerprint of its declarations, generic instances, and registries ([`carrot_sema::BodyKeys`]). So the memo keeps
//! each body's outcome under the entry it came from, and hands it back when the next program has the same fingerprint
//! and takes the body from the same entry; `carrot_check` decides from the summaries whether it still holds. The
//! outcomes hold spans, which [`MemoryCache::apply_edits`] moves with the text, as the body cache moves its own.
//!
//! A build keeps the memo on disk beside the body cache's entries (`spec/query.md`, QL13), one record per body.

use crate::stats::RevisionStats;
use carrot_check::{Body, Earlier, Outcome, Summary};
use carrot_ctlib::codec::{Context, DResult, Decode, Decoder, Encode, Encoder};
use carrot_diag::{Diagnostics, SourceMap, Span};
use carrot_sema::{BodyKeys, Edit, Stored};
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
    /// The records an earlier process kept, by the entry and, for a closure, its place.
    stored: HashMap<(u128, Option<usize>), Stored>,
    /// What reads them.
    context: Option<Context>,
}

/// Where each body of a program is, which a record is relative to.
pub(crate) struct Places {
    functions: HashMap<u128, Span>,
    closures: HashMap<(u128, usize), Span>,
}

impl Places {
    /// The places of the bodies of `program`, which came from the entries `keys` names.
    pub(crate) fn of(program: &Program, keys: &BodyKeys) -> Places {
        Places {
            functions: keys.functions.iter().map(|(&i, &key)| (key, program.functions[i].span)).collect(),
            closures: keys.closures.iter().map(|(&c, &key)| (key, program.closures[c].func.span)).collect(),
        }
    }
}

fn put(outcome: &Outcome, e: &mut Encoder) {
    let Outcome { callees, summaries, origin_diags, move_diags, borrow_diags, facts, kept: _ } = outcome;
    callees.encode(e);
    summaries.encode(e);
    origin_diags.encode(e);
    move_diags.encode(e);
    borrow_diags.encode(e);
    facts.encode(e);
}

fn get(d: &mut Decoder<'static>) -> DResult<Outcome> {
    Ok(Outcome {
        callees: Decode::decode(d)?,
        summaries: Decode::decode(d)?,
        origin_diags: Decode::decode(d)?,
        move_diags: Decode::decode(d)?,
        borrow_diags: Decode::decode(d)?,
        facts: Decode::decode(d)?,
        kept: false,
    })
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

    /// Reads what [`MemoryCache::write`] wrote in an earlier process for the same files, as
    /// [`carrot_sema::CheckCache::read`] does.
    pub(crate) fn read(&mut self, d: &mut Decoder<'static>, edits: &[Edit], sources: &SourceMap) -> DResult<()> {
        let program = Decode::decode(d)?;
        let summaries = Decode::decode(d)?;
        let count = d.count()?;
        let mut stored = HashMap::with_capacity(count);
        for _ in 0..count {
            let key = (u128::from_le_bytes(d.fixed()?), Decode::decode(d)?);
            let mut record = Stored::read(d)?;
            if record.apply_edits(edits, sources) {
                stored.insert(key, record);
            }
        }
        *self = MemoryCache { program, summaries, stored, context: Some(d.context()), ..MemoryCache::default() };
        Ok(())
    }

    /// Writes the outcomes of the last program for [`MemoryCache::read`]: one that the program took over unchanged as
    /// the bytes it was read from.
    pub(crate) fn write(&self, places: &Places, e: &mut Encoder) {
        self.program.encode(e);
        self.summaries.encode(e);
        type Key = (u128, Option<usize>);
        let functions = self.functions.iter().map(|(&key, outcome)| {
            let key: Key = (key, None);
            (key, places.functions.get(&key.0), outcome)
        });
        let closures = self.closures.iter().map(|(&key, outcome)| {
            let place: Key = (key.0, Some(key.1));
            (place, places.closures.get(&key), outcome)
        });
        let mut records: Vec<(Key, &Span, &Outcome)> =
            functions.chain(closures).filter_map(|(key, place, outcome)| Some((key, place?, outcome))).collect();
        records.sort_unstable_by_key(|(key, ..)| *key);
        e.uint(records.len() as u128);
        for (key, &place, outcome) in records {
            e.buf.extend_from_slice(&key.0.to_le_bytes());
            key.1.encode(e);
            match self.stored.get(&key).filter(|_| outcome.kept) {
                Some(stored) => stored.rewrite(e),
                None => Stored::write(e, place, false, |e| put(outcome, e)),
            }
        }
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
        let MemoryCache { functions, closures, summaries, stored, context, .. } = self;
        let read = |key| stored.get(&key)?.value(context.as_ref()?, get);
        let mut outcome = |body: Body| match body {
            Body::Function(i) => {
                let key = keys.functions.get(&i)?;
                functions.remove(key).or_else(|| read((*key, None)))
            }
            Body::Closure(c) => {
                let key = keys.closures.get(&c)?;
                closures.remove(key).or_else(|| read((key.0, Some(key.1))))
            }
        };
        let summary = |i: usize| summaries.get(&i).cloned();
        let run =
            carrot_check::check_reusing(program, diags, Some(Earlier { outcome: &mut outcome, summary: &summary }));

        // The memo now holds what this program found: an outcome the program did not use is gone with it.
        let (stored, context) = (std::mem::take(&mut self.stored), self.context.take());
        *self = MemoryCache { program: Some(fingerprint), stored, context, ..MemoryCache::default() };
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

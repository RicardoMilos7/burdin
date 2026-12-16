//! Memoized body checks: the cache the query library (`carrot_query`) keeps between revisions of a program
//! (`spec/query.md`).
//!
//! Checking one body reads the declarations of the whole program (its signatures, types, impls) and writes a few
//! append-only registries (generic instance requests, `any` vtables and type identities, allocator types, embedded
//! files). So a body's result is a function of four things, and the cache key is a fingerprint of exactly these:
//!
//! 1. the *item*: which function or constant, and what its type parameters stand for;
//! 2. the *text* of the declaration (the body itself);
//! 3. the *declarations*: the text of every file with the function bodies removed ([`declaration_fingerprint`]),
//!    so an edit outside a body invalidates every entry and an edit inside one invalidates only its own;
//! 4. the *registry chain*: a fingerprint of the registries as the item finds them. It starts from the content of
//!    the registries at the beginning of a pass and absorbs what each item appends, so an item whose predecessors
//!    registered something different finds a different chain and is checked again.
//!
//! A hit replays what the live check did to shared state (diagnostics, closures, instance requests, and the
//! registry entries) so the rest of the pass cannot tell the difference. Entries hold spans, and spans are byte
//! offsets: [`CheckCache::apply_edits`] moves them when a file changes, and drops the entries an edit touches.

use crate::consteval::ConstExpr;
use crate::generics::Request;
use crate::globals::Globals;
use crate::stored::Stored;
use carrot_ctlib::codec::{Context, DResult, Decode, Decoder, Encode, Encoder};
use carrot_diag::{Diagnostic, Diagnostics, FileId, SourceMap, Span};
use carrot_tir::{self as tir, AnyVTable, FnSig, FxHashMap as HashMap, FxHashSet as HashSet, Ty, visit};
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// A 128-bit fingerprint: two differently salted hashes of the same bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Fp(u64, u64);

impl Fp {
    fn wide(self) -> u128 {
        (u128::from(self.0) << 64) | u128::from(self.1)
    }
}

/// Where the bodies of the last run's program came from (`spec/query.md`, QL3): the cache entry that gave each function
/// and closure, and a fingerprint of everything around them. The memory checks keep what they found under these, so a
/// body that comes from the same entry, in a program with the same fingerprint, is not checked again.
#[derive(Clone, Debug, Default)]
pub struct BodyKeys {
    /// The program apart from its bodies: the declarations, the generic instances and the concrete types behind
    /// `impl Interface` returns, and the registries the bodies filled. `None` when the run did not use the cache.
    pub program: Option<u128>,
    /// The entry each function's body came from, by its index in the program.
    pub functions: HashMap<usize, u128>,
    /// The entry whose body created each closure, and the closure's place among the ones that body created, by its
    /// index in the program.
    pub closures: HashMap<usize, (u128, usize)>,
}

/// Feeds a value to both halves of a [`Fp`].
///
/// Each half is a folded-multiply hash (the construction of `foldhash` and `rapidhash`) with its own seed. A body edit
/// fingerprints the text of every body again, and SipHash, `std`'s default, made that a visible share of a keystroke
/// (issue #1482). The fingerprints only key the memo of one process, and the file a build keeps it in
/// (`spec/query.md`, QL13), so they need to be well mixed, not keyed against an adversary.
pub(crate) struct Fingerprinter {
    a: Lane,
    b: Lane,
}

/// One 64-bit half of a [`Fingerprinter`].
#[derive(Clone, Copy)]
struct Lane {
    h: u64,
    len: u64,
}

const MUL_A: u64 = 0x2d35_8dcc_aa6c_78a5;
const MUL_B: u64 = 0x8bb8_4b93_962e_acc9;

/// The high and low halves of the 128-bit product, folded together.
#[inline]
fn folded_multiply(x: u64, y: u64) -> u64 {
    let full = u128::from(x).wrapping_mul(u128::from(y));
    (full as u64) ^ ((full >> 64) as u64)
}

impl Lane {
    #[inline]
    fn word(&mut self, word: u64, mul: u64) {
        // The rotated old state keeps the history when `h ^ word` happens to be zero, which a product alone loses.
        self.h = folded_multiply(self.h ^ word, mul) ^ self.h.rotate_left(23);
    }

    fn write(&mut self, bytes: &[u8], mul: u64) {
        self.len = self.len.wrapping_add(bytes.len() as u64);
        let (words, rest) = bytes.as_chunks::<8>();
        for &word in words {
            self.word(u64::from_le_bytes(word), mul);
        }
        if !rest.is_empty() {
            let mut last = [0u8; 8];
            last[..rest.len()].copy_from_slice(rest);
            // The length of the tail keeps `ab` + `` apart from `a` + `b`.
            self.word(u64::from_le_bytes(last) ^ ((rest.len() as u64) << 59), mul);
        }
    }

    fn finish(&self, mul: u64) -> u64 {
        folded_multiply(self.h ^ self.len.rotate_left(32), mul ^ 0x9e37_79b9_7f4a_7c15)
    }
}

impl Fingerprinter {
    pub(crate) fn new() -> Fingerprinter {
        Fingerprinter { a: Lane { h: 0x243f_6a88_85a3_08d3, len: 0 }, b: Lane { h: 0x1319_8a2e_0370_7344, len: 0 } }
    }

    pub(crate) fn finish_fp(&self) -> Fp {
        Fp(self.a.finish(MUL_A), self.b.finish(MUL_B))
    }

    pub(crate) fn fp(&mut self, fp: Fp) {
        self.write_u64(fp.0);
        self.write_u64(fp.1);
    }
}

impl Hasher for Fingerprinter {
    fn write(&mut self, bytes: &[u8]) {
        self.a.write(bytes, MUL_A);
        self.b.write(bytes, MUL_B);
    }

    fn write_u8(&mut self, i: u8) {
        self.write_u64(u64::from(i));
    }

    fn write_u32(&mut self, i: u32) {
        self.write_u64(u64::from(i));
    }

    fn write_u64(&mut self, i: u64) {
        self.a.len = self.a.len.wrapping_add(8);
        self.b.len = self.b.len.wrapping_add(8);
        self.a.word(i, MUL_A);
        self.b.word(i, MUL_B);
    }

    fn write_usize(&mut self, i: usize) {
        self.write_u64(i as u64);
    }

    fn finish(&self) -> u64 {
        self.a.finish(MUL_A)
    }
}

/// The fingerprint of a string.
pub(crate) fn fp_of_str(text: &str) -> Fp {
    let mut h = Fingerprinter::new();
    text.hash(&mut h);
    h.finish_fp()
}

/// The fingerprint of the contents of a file a body read.
pub(crate) fn fp_of_bytes(bytes: &[u8]) -> Fp {
    let mut h = Fingerprinter::new();
    bytes.hash(&mut h);
    h.finish_fp()
}

/// The fingerprint of the files at `paths`: what the declarations were made from beside the sources, such as the
/// cases of `#[cases_from]`.
pub(crate) fn fp_of_files(paths: &[String]) -> Fp {
    let mut h = Fingerprinter::new();
    for path in paths {
        (path, std::fs::read(carrot_diag::resolve_portable(path)).ok()).hash(&mut h);
    }
    h.finish_fp()
}

/// What the checker has been asked to do and what it did, for the revision that just ran. A test (or a tool that
/// wants to show progress) reads it through [`CheckCache::stats`].
#[derive(Clone, Debug, Default)]
pub struct CheckStats {
    /// The name of every body checked from scratch, in order. Generic code is checked once per pass that needs it,
    /// so a name can repeat; [`CheckStats::distinct_checked`] is the set.
    pub checked: Vec<String>,
    /// How many bodies were taken from the cache, or from a checked library.
    pub reused: usize,
    /// How many passes over the bodies the run took (a pass that allocates a generic instance asks for another).
    pub passes: usize,
    /// Wall time spent declaring, resolving signatures/impls, and finishing (everything in sema outside `check_bodies`).
    pub resolve_time: std::time::Duration,
    /// Wall time spent checking function and constant bodies (`Sema::check_bodies`).
    pub check_bodies_time: std::time::Duration,
}

impl CheckStats {
    /// The names of the bodies checked from scratch, each once, in the order they were first checked.
    pub fn distinct_checked(&self) -> Vec<String> {
        let mut seen = HashSet::default();
        self.checked.iter().filter(|name| seen.insert(name.as_str())).cloned().collect()
    }
}

/// A byte-range replacement in one file: bytes `lo..hi` of the old text became `new_len` bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edit {
    pub file: FileId,
    pub lo: u32,
    pub hi: u32,
    pub new_len: u32,
    /// Whether the replacement changed the number of lines. A diagnostic or trace frame that records a line number
    /// is stale when it did.
    pub lines_changed: bool,
    /// The (zero-based) line of the new text where the replacement ends. Columns on that line moved.
    pub end_line: u32,
}

impl Edit {
    fn delta(&self) -> i64 {
        i64::from(self.new_len) - i64::from(self.hi - self.lo)
    }

    /// `span`, which lies after the edit, in the new text.
    pub(crate) fn shift(&self, span: Span) -> Span {
        let delta = self.delta();
        Span::new(span.file, (i64::from(span.lo) + delta) as u32, (i64::from(span.hi) + delta) as u32)
    }

    /// Whether the edit changes the line number or a column of something after it, at `moved` in the new text.
    pub(crate) fn renumbers(&self, moved: Span, sources: &SourceMap) -> bool {
        self.lines_changed || sources.get(moved.file).line_col(moved.lo).0.saturating_sub(1) <= self.end_line
    }
}

/// The values a checked body produces: a function or a constant.
#[derive(Clone)]
pub(crate) enum Value {
    Function(tir::Function),
    Const(tir::Const),
}

/// What a body reaches, so a later pass or run need not read its code to find out: the functions and the structs and
/// enums (`true` for an enum) it names, as the demand walk records them.
pub(crate) type Reaches = (Vec<tir::FuncId>, Vec<(bool, usize)>);

/// What the checker wants to know about a checked body without reading it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Facts {
    pub(crate) reaches: Reaches,
    /// The same for each closure the body created, and whether the closure has a compile-time `if`.
    pub(crate) closures: Vec<(Reaches, bool)>,
    /// The body holds an error type.
    pub(crate) has_error: bool,
    /// The body has a compile-time `if`, which evaluation rewrites.
    pub(crate) const_conds: bool,
}

carrot_ctlib::codec_struct!(Facts { reaches, closures, has_error, const_conds });
carrot_ctlib::codec_tuple_struct!(Fp(a, b));
carrot_ctlib::codec_enum!(Value {
    0 => Function(f0),
    1 => Const(f0),
});
carrot_ctlib::codec_struct!(Delta {
    requests,
    calls,
    ifaces,
    uses,
    type_ids,
    vtables,
    allocator,
    fn_bounds,
    sym_exprs
});

/// What a live check appended to the registries, so a hit can append it again.
#[derive(Clone, Default)]
struct Delta {
    requests: Vec<Request>,
    /// The calls that made the requests, where an error in an instance may be reported.
    calls: Vec<(crate::globals::InstanceKey, Span)>,
    ifaces: Vec<((usize, Vec<Ty>), String)>,
    uses: Vec<(usize, Span)>,
    type_ids: Vec<Ty>,
    vtables: Vec<AnyVTable>,
    allocator: Vec<Ty>,
    fn_bounds: Vec<FnSig>,
    sym_exprs: Vec<ConstExpr>,
}

/// The lengths of the registries and the shared closure list before an item is checked.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Mark {
    requests: usize,
    ifaces: usize,
    uses: usize,
    type_ids: usize,
    vtables: usize,
    allocator: usize,
    embedded: usize,
    fn_bounds: usize,
    sym_exprs: usize,
    diags: usize,
    closures: usize,
}

impl Mark {
    pub(crate) fn take(globals: &Globals, diags: &Diagnostics, closures: usize) -> Mark {
        let any = globals.any.borrow();
        Mark {
            requests: globals.requests.borrow().len(),
            ifaces: any.ifaces.len(),
            uses: any.uses.len(),
            type_ids: any.type_ids.len(),
            vtables: any.vtables.len(),
            allocator: globals.allocator_requests.borrow().len(),
            embedded: globals.embedded.borrow().len(),
            fn_bounds: globals.fn_bounds.borrow().len(),
            sym_exprs: globals.sym_exprs.borrow().len(),
            diags: diags.len(),
            closures,
        }
    }

    /// Whether the registries and diagnostics stayed identical since this mark was taken (closures excluded).
    pub(crate) fn registries_and_diags_unchanged(&self, globals: &Globals, diags: &Diagnostics) -> bool {
        let after = Mark::take(globals, diags, self.closures);
        *self == after
    }
}

impl Delta {
    fn capture(globals: &Globals, mark: &Mark) -> Delta {
        let any = globals.any.borrow();
        Delta {
            requests: globals.requests.borrow()[mark.requests..].to_vec(),
            calls: globals.asked.take(),
            ifaces: (mark.ifaces..any.ifaces.len()).map(|i| (any.ifaces[i].clone(), any.names[i].clone())).collect(),
            uses: any.uses[mark.uses..].to_vec(),
            type_ids: any.type_ids[mark.type_ids..].to_vec(),
            vtables: any.vtables[mark.vtables..].to_vec(),
            allocator: globals.allocator_requests.borrow()[mark.allocator..].to_vec(),
            fn_bounds: globals.fn_bounds.borrow()[mark.fn_bounds..].to_vec(),
            sym_exprs: globals.sym_exprs.borrow()[mark.sym_exprs..].to_vec(),
        }
    }

    /// Appends what the live check appended. The registries are in the state the live check found them in (that is
    /// what the chain fingerprint guarantees), so every entry lands at the index it had.
    fn apply(&self, globals: &Globals) {
        globals.requests.borrow_mut().extend(self.requests.iter().cloned());
        self.calls.iter().for_each(|(key, call)| globals.note_call(key.clone(), *call));
        {
            let mut any = globals.any.borrow_mut();
            for (key, name) in &self.ifaces {
                let id = any.ifaces.len();
                any.iface_index.insert(key.clone(), id);
                any.ifaces.push(key.clone());
                any.names.push(name.clone());
                any.methods.push(None);
                any.supers.push(None);
            }
            for entry in &self.uses {
                if !any.uses.contains(entry) {
                    any.uses.push(*entry);
                }
            }
            for ty in &self.type_ids {
                let id = any.type_ids.len();
                any.type_id_index.insert(ty.clone(), id);
                any.type_ids.push(ty.clone());
            }
            for vtable in &self.vtables {
                let id = any.vtables.len();
                any.vtable_index.insert((vtable.concrete.clone(), vtable.iface), id);
                any.vtables.push(vtable.clone());
            }
        }
        globals.allocator_requests.borrow_mut().extend(self.allocator.iter().cloned());
        globals.fn_bounds.borrow_mut().extend(self.fn_bounds.iter().cloned());
        globals.sym_exprs.borrow_mut().extend(self.sym_exprs.iter().cloned());
    }

    /// Whether a later item finds the registries as this one did: the chain does not move, so adding or removing an
    /// item that registers nothing leaves the keys of the items after it as they were.
    fn is_invisible(&self) -> bool {
        let Delta { requests: _, calls: _, ifaces, uses: _, type_ids, vtables, allocator, fn_bounds, sym_exprs } = self;
        ifaces.is_empty()
            && type_ids.is_empty()
            && vtables.is_empty()
            && allocator.is_empty()
            && fn_bounds.is_empty()
            && sym_exprs.is_empty()
    }

    /// What this delta adds to the chain: everything a later item can observe, and nothing a span or a request
    /// (outputs no item reads) could change.
    fn absorb_into(&self, h: &mut Fingerprinter) {
        self.ifaces.hash(h);
        self.type_ids.hash(h);
        for v in &self.vtables {
            v.concrete.hash(h);
            v.type_id.hash(h);
            v.iface.hash(h);
            v.entries.iter().for_each(|f| f.0.hash(h));
        }
        self.allocator.hash(h);
        self.fn_bounds.hash(h);
        format!("{:?}", self.sym_exprs).hash(h);
    }
}

/// The fingerprint of the registries as a pass finds them: the chain starts here.
fn registry_fingerprint(globals: &Globals) -> Fp {
    let mut h = Fingerprinter::new();
    let any = globals.any.borrow();
    any.ifaces.hash(&mut h);
    any.type_ids.hash(&mut h);
    for v in &any.vtables {
        v.concrete.hash(&mut h);
        v.type_id.hash(&mut h);
        v.iface.hash(&mut h);
        v.entries.iter().for_each(|f| f.0.hash(&mut h));
    }
    globals.allocator_requests.borrow().hash(&mut h);
    globals.fn_bounds.borrow().hash(&mut h);
    format!("{:?}", globals.sym_exprs.borrow()).hash(&mut h);
    h.finish_fp()
}

/// One memoized body.
struct Entry {
    /// Where the declaration was when the entry was made, kept current by [`CheckCache::apply_edits`]. A hit
    /// needs the declaration to be where the entry says it is.
    span: Span,
    value: Value,
    /// The closures the body created, and the length of the shared list they were appended to.
    closures: Vec<tir::Closure>,
    closure_base: usize,
    diags: Vec<Diagnostic>,
    delta: Delta,
    /// The chain after this item.
    chain_out: Fp,
    /// The body recorded a source line or column (a trace frame or an assertion's location).
    located: bool,
    /// The files any span of the entry points into (almost always one file, so a tiny `Vec` avoids a `HashSet` per entry).
    files: Vec<FileId>,
    /// The last revision that used the entry, for [`CheckCache::evict`].
    used: u64,
    facts: Option<Rc<Facts>>,
    /// The files `embed` read for the body. A hit needs them to be what they were.
    embeds: Vec<(String, Fp)>,
    /// The record the entry was read from, when it was.
    stored: Option<Stored>,
}

/// The bodies an earlier process kept, still encoded, and what reads them.
struct Kept {
    entries: HashMap<Fp, Stored>,
    context: Context,
}

/// The cache of checked bodies a [`crate::check_cached`] run reads and fills.
pub struct CheckCache {
    enabled: bool,
    entries: HashMap<Fp, Entry>,
    /// The declaration fingerprint the entries were made under.
    declarations: Option<Fp>,
    generation: u64,
    stats: CheckStats,
    cancel: Option<Arc<AtomicBool>>,
    keys: BodyKeys,
    /// What [`CheckCache::read`] read, until a run asks for it.
    kept: Option<Kept>,
    /// The entries are written to disk at the end of the run, and never edited.
    one_run: bool,
}

impl CheckCache {
    /// A cache that remembers bodies between runs.
    pub fn new() -> CheckCache {
        CheckCache {
            enabled: true,
            entries: HashMap::default(),
            declarations: None,
            generation: 0,
            stats: CheckStats::default(),
            cancel: None,
            keys: BodyKeys::default(),
            kept: None,
            one_run: false,
        }
    }

    /// Says that the cache serves one run, whose bodies [`CheckCache::write`] keeps for the next process: the entries
    /// are never moved by [`CheckCache::apply_edits`].
    pub fn set_one_run(&mut self) {
        self.one_run = true;
    }

    /// A cache that stores nothing: every run checks every body, as [`crate::check`] does.
    pub fn disabled() -> CheckCache {
        let mut cache = CheckCache::new();
        cache.enabled = false;
        cache
    }

    /// Turns storing and reuse on or off for the runs that follow. The query library turns it off for a program it
    /// does not return (one with syntax errors), so that such a run leaves the answers of the last checked program in
    /// place for the next edit to reuse.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Whether runs store and reuse bodies.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// The flag a run polls between bodies; setting it makes [`crate::check_cached`] return `None`.
    pub fn set_cancel(&mut self, cancel: Option<Arc<AtomicBool>>) {
        self.cancel = cancel;
    }

    /// What the last run checked and reused.
    pub fn stats(&self) -> &CheckStats {
        &self.stats
    }

    /// Records the wall time spent in resolution vs body checks for the revision that just ran.
    pub(crate) fn record_timings(&mut self, resolve_time: std::time::Duration, check_bodies_time: std::time::Duration) {
        self.stats.resolve_time = resolve_time;
        self.stats.check_bodies_time = check_bodies_time;
    }

    /// Counts the bodies the program took from its checked libraries (`spec/ctlib.md`, CL11).
    pub(crate) fn record_library_bodies(&mut self, count: usize) {
        self.stats.reused += count;
    }

    /// Counts a body served from the persistent standard-library cache (`spec/query.md`, QL11) or kept by an earlier
    /// pass. It registers nothing, so the pass chain stays where it is, as for a checked body that registers nothing.
    pub(crate) fn record_std_cache_hit(&mut self) {
        self.stats.reused += 1;
    }

    /// How many bodies are remembered.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Forgets every body.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.declarations = None;
    }

    /// Keeps the `keep` most recently used bodies and forgets the rest. A run uses every body it needs, so after a
    /// run the entries it did not touch are the ones no revision of the program asks for any more.
    pub fn evict(&mut self, keep: usize) {
        if self.entries.len() <= keep {
            return;
        }
        let mut used: Vec<u64> = self.entries.values().map(|e| e.used).collect();
        used.sort_unstable_by(|a, b| b.cmp(a));
        let cutoff = used[keep - 1];
        let mut kept = 0usize;
        self.entries.retain(|_, e| {
            if e.used > cutoff {
                kept += 1;
                return true;
            }
            if e.used == cutoff && kept < keep {
                kept += 1;
                return true;
            }
            false
        });
    }

    /// Moves every span an entry holds across the edits, and drops the entries an edit touches. Call it before a
    /// run that follows a change to a file's text, with one edit per changed file; `sources` is the new text.
    pub fn apply_edits(&mut self, edits: &[Edit], sources: &SourceMap) {
        if edits.is_empty() || self.entries.is_empty() {
            return;
        }
        let touched: HashSet<FileId> = edits.iter().map(|e| e.file).collect();
        self.entries.retain(|_, entry| {
            if !entry.files.iter().any(|f| touched.contains(f)) {
                return true;
            }
            // A body that recorded a line or column must not move across a change that renumbers lines or shifts
            // columns on its own line.
            if entry.located {
                for edit in edits.iter().filter(|e| entry.files.contains(&e.file)) {
                    let after = entry.span.file == edit.file && entry.span.lo >= edit.hi;
                    // Nothing of the entry is after an edit that comes after the only declaration it points into.
                    let before = entry.files.len() == 1 && entry.span.hi <= edit.lo;
                    if (edit.lines_changed && !before) || (after && edit.renumbers(edit.shift(entry.span), sources)) {
                        return false;
                    }
                }
            }
            let mut keep = true;
            let mut files = Vec::new();
            let mut shift = |span: &mut Span| {
                for edit in edits {
                    if span.file != edit.file {
                        continue;
                    }
                    if span.hi <= edit.lo {
                        // before the edit: unchanged
                    } else if span.lo >= edit.hi {
                        let delta = edit.delta();
                        span.lo = (i64::from(span.lo) + delta) as u32;
                        span.hi = (i64::from(span.hi) + delta) as u32;
                    } else {
                        keep = false;
                    }
                }
                if !files.contains(&span.file) {
                    files.push(span.file);
                }
            };
            entry.map_spans(&mut shift);
            if keep {
                entry.files = files;
            }
            keep
        });
    }
}

impl Default for CheckCache {
    fn default() -> Self {
        CheckCache::new()
    }
}

impl Entry {
    /// Writes everything but what [`Stored`] holds.
    fn put(&self, e: &mut Encoder) {
        let Entry {
            span: _,
            value,
            closures,
            closure_base,
            diags,
            delta,
            chain_out,
            located,
            files: _,
            used: _,
            facts,
            embeds,
            stored: _,
        } = self;
        value.encode(e);
        closures.encode(e);
        closure_base.encode(e);
        diags.encode(e);
        delta.encode(e);
        chain_out.encode(e);
        located.encode(e);
        facts.as_deref().cloned().encode(e);
        embeds.encode(e);
    }

    /// Reads what [`Entry::put`] wrote for the declaration at `span`.
    fn get(d: &mut Decoder<'static>, span: Span) -> DResult<Entry> {
        Ok(Entry {
            span,
            value: Decode::decode(d)?,
            closures: Decode::decode(d)?,
            closure_base: Decode::decode(d)?,
            diags: Decode::decode(d)?,
            delta: Decode::decode(d)?,
            chain_out: Decode::decode(d)?,
            located: Decode::decode(d)?,
            files: Vec::new(),
            used: 0,
            facts: Option::<Facts>::decode(d)?.map(Rc::new),
            embeds: Decode::decode(d)?,
            stored: None,
        })
    }

    /// Visits every span the entry holds.
    fn map_spans(&mut self, f: &mut dyn FnMut(&mut Span)) {
        f(&mut self.span);
        match &mut self.value {
            Value::Function(func) => map_function_spans(func, f),
            Value::Const(c) => {
                f(&mut c.span);
                c.locals.iter_mut().for_each(|l| f(&mut l.span));
                map_expr_spans(&mut c.value, f);
            }
        }
        for closure in &mut self.closures {
            f(&mut closure.span);
            map_function_spans(&mut closure.func, f);
        }
        for d in &mut self.diags {
            f(&mut d.span);
            for n in &mut d.notes {
                if let Some(span) = &mut n.span {
                    f(span);
                }
            }
            for l in &mut d.labels {
                f(&mut l.span);
            }
            for e in d.suggestions.iter_mut().flat_map(|s| s.edits.iter_mut()) {
                f(&mut e.span);
            }
        }
        self.delta.uses.iter_mut().for_each(|(_, span)| f(span));
        self.delta.calls.iter_mut().for_each(|(_, call)| f(call));
    }
}

fn map_function_spans(func: &mut tir::Function, f: &mut dyn FnMut(&mut Span)) {
    f(&mut func.span);
    func.locals.iter_mut().for_each(|l| f(&mut l.span));
    let mut walker = SpanWalker { f };
    visit::VisitMut::block(&mut walker, &mut func.body);
}

fn map_expr_spans(expr: &mut tir::Expr, f: &mut dyn FnMut(&mut Span)) {
    let mut walker = SpanWalker { f };
    visit::VisitMut::expr(&mut walker, expr);
}

struct SpanWalker<'a> {
    f: &'a mut dyn FnMut(&mut Span),
}

impl visit::VisitMut for SpanWalker<'_> {
    fn expr(&mut self, e: &mut tir::Expr) {
        (self.f)(&mut e.span);
        visit::walk_expr_mut(self, e);
    }
    fn block(&mut self, b: &mut tir::Block) {
        // The closing brace is where the scope's values drop (`spec/check.md`, CK10).
        (self.f)(&mut b.close);
        visit::walk_block_mut(self, b);
    }
}

/// The fingerprint of everything in the program but the function bodies: the package layout, the file paths, the
/// options that change what a body produces, and the text of every file with each body removed. A body edit leaves
/// it alone; any other edit changes it. `keys` are the keys of the libraries the program is checked on top of, which
/// cover their packages; `packages` are the others. `lazy` says whether methods are created on demand.
pub(crate) fn declaration_fingerprint(
    keys: &[String],
    packages: &[crate::Package<'_>],
    lazy: bool,
    entry: (usize, usize),
    mode: crate::EntryMode,
    traces: bool,
    sources: &SourceMap,
) -> Fp {
    let mut h = Fingerprinter::new();
    (keys, lazy, entry, mode, traces).hash(&mut h);
    for package in packages {
        (&package.name, package.is_root, package.edition, &package.deps, package.root_module).hash(&mut h);
        for module in &package.modules {
            let file = sources.get(module.file);
            (&module.path, &file.path).hash(&mut h);
            let text = &*file.text;
            let mut bodies: Vec<Span> = module.ast.bodies.clone();
            bodies.sort_by_key(|s| s.lo);
            let mut at = 0usize;
            for body in bodies {
                let (lo, hi) = (body.lo as usize, body.hi as usize);
                // A body nested in another (not in the grammar today) is already removed with its parent.
                if lo < at || hi > text.len() {
                    continue;
                }
                text[at..lo].hash(&mut h);
                // The body is gone, but a declaration's text must not run into the next one.
                0xB0D1u16.hash(&mut h);
                at = hi;
            }
            text[at..].hash(&mut h);
        }
    }
    h.finish_fp()
}

/// The state of one pass over the bodies: the chain fingerprint the next item finds the registries in.
pub(crate) struct Pass {
    chain: Fp,
    /// The chain the pass started from.
    begin: Fp,
    /// The entry the last item [`CheckCache::run`] checked came from or went into; `None` when it was not stored.
    pub(crate) last: Option<Fp>,
}

impl CheckCache {
    /// The facts of the body `key` names, when they are known.
    pub(crate) fn facts(&self, key: Option<Fp>) -> Option<Rc<Facts>> {
        self.entries.get(&key?)?.facts.clone()
    }

    /// Keeps what `facts` says about the body `key` names.
    pub(crate) fn note_facts(&mut self, key: Option<Fp>, facts: impl FnOnce() -> Facts) -> Option<Rc<Facts>> {
        let entry = self.entries.get_mut(&key?)?;
        entry.facts = Some(Rc::new(facts()));
        entry.facts.clone()
    }

    /// Reads what [`CheckCache::write`] wrote in an earlier process for the same files. `edits` turn the texts of that
    /// time into the ones of `sources`; a body one of them touches is left out.
    pub fn read(&mut self, d: &mut Decoder<'static>, edits: &[Edit], sources: &SourceMap) -> DResult<()> {
        let declarations: Option<Fp> = Decode::decode(d)?;
        let count = d.count()?;
        let mut entries = HashMap::with_capacity_and_hasher(count, Default::default());
        for _ in 0..count {
            let key = Fp::decode(d)?;
            let mut stored = Stored::read(d)?;
            if stored.apply_edits(edits, sources) {
                entries.insert(key, stored);
            }
        }
        self.declarations = declarations;
        self.kept = Some(Kept { entries, context: d.context() });
        Ok(())
    }

    /// Whether the last run checked a body [`CheckCache::read`] did not give it.
    pub fn has_news(&self) -> bool {
        !self.stats.checked.is_empty()
    }

    /// Writes every body the last run used, for [`CheckCache::read`]. A body the run read and did not look into is
    /// written as the bytes it was read from; `e` continues the table of that file.
    pub fn write(&self, e: &mut Encoder) {
        self.declarations.encode(e);
        let mut used: Vec<(&Fp, &Entry)> =
            self.entries.iter().filter(|(_, entry)| entry.used == self.generation).collect();
        used.sort_unstable_by_key(|(key, _)| (key.0, key.1));
        e.uint(used.len() as u128);
        for (key, entry) in used {
            key.encode(e);
            match &entry.stored {
                Some(stored) => stored.rewrite(e),
                None => Stored::write(e, entry.span, entry.located, |e| entry.put(e)),
            }
        }
    }

    /// Takes the body `key` names from what an earlier process kept into the entries of this one.
    fn take_kept(&mut self, key: Fp) {
        let Some(kept) = &mut self.kept else { return };
        let Some(stored) = kept.entries.remove(&key) else { return };
        if let Some(entry) = stored.value(&kept.context, |d| Entry::get(d, stored.anchor())) {
            self.entries.insert(key, Entry { stored: Some(stored), ..entry });
        }
    }

    /// Starts a run: forgets the entries a different set of declarations made, and resets the counters. A run with
    /// the cache switched off stores and reads nothing, so it keeps the entries of the last run: they are valid again
    /// when the declarations of that run come back (a partial program's declarations differ only while it is partial).
    pub(crate) fn begin(&mut self, declarations: impl FnOnce() -> Fp) {
        self.generation += 1;
        self.stats = CheckStats::default();
        self.keys = BodyKeys::default();
        if !self.enabled {
            return;
        }
        let declarations = declarations();
        if self.declarations != Some(declarations) {
            self.entries.clear();
            self.kept = None;
            self.declarations = Some(declarations);
        }
    }

    /// Starts a pass over the bodies. `instances` fingerprints the generic instances allocated so far: bodies read
    /// the methods and signatures of instances, so a body checked before an instance existed is not the same body
    /// checked after it. `files` is the fingerprint of the files the declarations were made from ([`fp_of_files`]).
    pub(crate) fn begin_pass(&mut self, globals: &Globals, files: Fp, instances: impl FnOnce() -> Fp) -> Pass {
        self.stats.passes += 1;
        if !self.enabled {
            return Pass { chain: Fp(0, 0), begin: Fp(0, 0), last: None };
        }
        let mut h = Fingerprinter::new();
        h.fp(registry_fingerprint(globals));
        h.fp(files);
        h.fp(instances());
        let chain = h.finish_fp();
        Pass { chain, begin: chain, last: None }
    }

    /// Ends a pass over the bodies: `functions` and `closures` say which entry each body came from. The last pass of a
    /// run is the one whose program is returned, so its record is the one [`CheckCache::body_keys`] gives.
    pub(crate) fn end_pass(
        &mut self,
        pass: &Pass,
        functions: HashMap<usize, Fp>,
        closures: HashMap<usize, (Fp, usize)>,
    ) {
        if !self.enabled {
            self.keys = BodyKeys::default();
            return;
        }
        let mut h = Fingerprinter::new();
        h.fp(self.declarations.unwrap_or(Fp(0, 0)));
        h.fp(pass.begin);
        h.fp(pass.chain);
        self.keys = BodyKeys {
            program: Some(h.finish_fp().wide()),
            functions: functions.into_iter().map(|(i, key)| (i, key.wide())).collect(),
            closures: closures.into_iter().map(|(c, (key, k))| (c, (key.wide(), k))).collect(),
        };
    }

    /// Where the bodies of the last run's program came from.
    pub fn body_keys(&self) -> &BodyKeys {
        &self.keys
    }

    /// A cache that stores nothing and is cancelled with this one: what a library round runs with, whose results are
    /// stored in the library (`spec/ctlib.md`, CL12).
    pub(crate) fn detached(&self) -> CheckCache {
        let mut cache = CheckCache::disabled();
        cache.set_cancel(self.cancel.clone());
        cache
    }

    pub(crate) fn cancelled(&self) -> bool {
        self.cancel.as_ref().is_some_and(|flag| flag.load(Ordering::Relaxed))
    }
}

/// Which body is being checked.
pub(crate) struct ItemKey {
    /// The item and what its type parameters stand for.
    pub(crate) identity: Fp,
    /// The text of its declaration.
    pub(crate) text: Fp,
    /// Where the declaration is.
    pub(crate) span: Span,
    /// The name [`CheckStats`] reports.
    pub(crate) name: String,
    /// A symbolic body's closures are discarded, so they neither occupy the shared list nor depend on it.
    pub(crate) symbolic: bool,
}

type ClosureSink = std::rc::Rc<std::cell::RefCell<Vec<tir::Closure>>>;

impl CheckCache {
    /// Checks one item through the cache. `live` runs the real check when there is no usable entry.
    pub(crate) fn run(
        &mut self,
        pass: &mut Pass,
        globals: &Globals,
        key: &ItemKey,
        diags: &mut Diagnostics,
        sink: &ClosureSink,
        live: impl FnOnce(&mut Diagnostics) -> Value,
    ) -> Value {
        let sink_len = if key.symbolic { 0 } else { sink.borrow().len() };
        let mut h = Fingerprinter::new();
        h.fp(key.identity);
        h.fp(key.text);
        h.fp(self.declarations.unwrap_or(Fp(0, 0)));
        h.fp(pass.chain);
        let entry_key = h.finish_fp();
        if self.enabled && !self.entries.contains_key(&entry_key) {
            self.take_kept(entry_key);
        }
        if self.enabled
            && let Some(entry) = self.entries.get_mut(&entry_key)
            && entry.span == key.span
            && (entry.closures.is_empty() || entry.closure_base == sink_len)
            && entry.embeds.iter().all(|(path, fp)| {
                std::fs::read(carrot_diag::resolve_portable(path)).is_ok_and(|bytes| fp_of_bytes(&bytes) == *fp)
            })
        {
            entry.used = self.generation;
            for d in &entry.diags {
                diags.push(d.clone());
            }
            if !key.symbolic {
                sink.borrow_mut().extend(entry.closures.iter().cloned());
            }
            entry.delta.apply(globals);
            entry.embeds.iter().for_each(|(path, _)| globals.note_embedded(path));
            pass.chain = entry.chain_out;
            pass.last = Some(entry_key);
            self.stats.reused += 1;
            return entry.value.clone();
        }
        globals.impure.set(false);
        globals.embeds.borrow_mut().clear();
        globals.asked.borrow_mut().clear();
        globals.located.set(false);
        let mark = Mark::take(globals, diags, sink_len);
        let value = live(diags);
        self.stats.checked.push(key.name.clone());
        let delta = Delta::capture(globals, &mark);
        let chain_out = if delta.is_invisible() {
            pass.chain
        } else {
            let mut h = Fingerprinter::new();
            h.fp(pass.chain);
            delta.absorb_into(&mut h);
            h.finish_fp()
        };
        pass.last = None;
        // A file `embed` could not read may be there the next time, and an error moved to a call is the caller's.
        if self.enabled && !globals.impure.get() {
            let closures = if key.symbolic { Vec::new() } else { sink.borrow()[mark.closures..].to_vec() };
            let mut entry = Entry {
                span: key.span,
                value: value.clone(),
                closures,
                closure_base: sink_len,
                diags: diags.iter().skip(mark.diags).cloned().collect(),
                delta,
                chain_out,
                located: globals.located.get(),
                files: Vec::new(),
                used: self.generation,
                facts: None,
                embeds: globals.embeds.take(),
                stored: None,
            };
            if !self.one_run {
                let mut files = Vec::new();
                entry.map_spans(&mut |span: &mut Span| {
                    if !files.contains(&span.file) {
                        files.push(span.file);
                    }
                });
                entry.files = files;
            }
            self.entries.insert(entry_key, entry);
            pass.last = Some(entry_key);
        }
        pass.chain = chain_out;
        value
    }
}

#[cfg(test)]
mod tests {
    use super::{Fingerprinter, fp_of_str};
    use std::hash::Hash;

    #[test]
    fn fingerprints_are_deterministic_and_tell_texts_apart() {
        assert_eq!(fp_of_str("fn main() {}"), fp_of_str("fn main() {}"));
        let texts =
            ["", "a", "b", "ab", "ba", "a\0", "\0a", "abcdefgh", "abcdefghi", "abcdefgh\0", "total = total +  v"];
        let mut seen = std::collections::HashSet::new();
        for text in texts {
            assert!(seen.insert(fp_of_str(text)), "two texts share a fingerprint: {text:?}");
        }
        // Splitting the same bytes differently is a different sequence of values.
        let split = |parts: &[&str]| {
            let mut h = Fingerprinter::new();
            parts.iter().for_each(|p| p.hash(&mut h));
            h.finish_fp()
        };
        assert_ne!(split(&["ab", ""]), split(&["a", "b"]));
        assert_ne!(split(&["abcdefgh", "i"]), split(&["abcdefghi"]));
    }

    #[test]
    fn a_zeroing_word_does_not_forget_what_came_before() {
        let mut a = Fingerprinter::new();
        let mut b = Fingerprinter::new();
        std::hash::Hasher::write_u64(&mut a, 1);
        std::hash::Hasher::write_u64(&mut b, 2);
        for h in [&mut a, &mut b] {
            for _ in 0..4 {
                std::hash::Hasher::write_u64(h, 0);
            }
        }
        assert_ne!(a.finish_fp(), b.finish_fp());
    }
}

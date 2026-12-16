//! The file that keeps the memo between processes (`spec/query.md`, QL13): the syntax trees of the program's own
//! files, its checked bodies, and their memory checks.
//!
//! The file is a cache. One that is missing, damaged, or of another compiler or other options is no file, and the
//! program is checked from nothing. Each tree and each body in it stays encoded until something reads it, and what
//! the build does not change is written back as the bytes it was read from.

use crate::Db;
use crate::memory::{MemoryCache, Places};
use carrot_ctlib::codec::{Context, DResult, Decode, Decoder, Encode, Encoder};
use carrot_ctlib::format::hash64;
use carrot_diag::{FileId, SourceMap};
use carrot_sema::{CheckCache, Edit};
use carrot_tir::Program;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

const MAGIC: &[u8; 8] = b"ctincr\0\x01";

/// How many builds in a row continue one table of strings. What an edit removes stays in the table, so after this many
/// the bodies are checked again and the table starts anew.
const GENERATIONS: u32 = 256;

/// What an earlier process kept.
pub(crate) struct Kept {
    /// The encoded tree of each file whose text is the one it was made from.
    syntax: HashMap<String, &'static [u8]>,
    /// The bodies, when they are of the same files under the same options.
    bodies: Option<Decoder<'static>>,
    context: Context,
    generation: u32,
}

impl Kept {
    /// Moves the bodies into the caches. `edits` turn the texts of that time into the current ones, `sources`. Gives
    /// whether the file had bodies to read.
    pub(crate) fn read_bodies(
        &mut self,
        bodies: &mut CheckCache,
        memory: &mut MemoryCache,
        edits: &[Edit],
        sources: &SourceMap,
    ) -> bool {
        let Some(mut d) = self.bodies.take() else { return false };
        let read = bodies.read(&mut d, edits, sources).and_then(|()| memory.read(&mut d, edits, sources));
        if read.is_err() {
            bodies.clear();
            memory.clear();
        }
        read.is_ok()
    }
}

/// Opens the file at `path` for the program in `db`: gives each unchanged file its tree, and each changed one the text
/// its bodies were checked with.
pub(crate) fn open(path: &Path, db: &mut Db) -> Option<Kept> {
    let bytes = std::fs::read(path).ok()?;
    let (magic, rest) = bytes.split_first_chunk::<8>()?;
    let (checksum, payload) = rest.split_first_chunk::<8>()?;
    if magic != MAGIC || u64::from_le_bytes(*checksum) != hash64(payload) {
        return None;
    }
    // One program is opened per run, and its bodies are read from the file until the run ends.
    let bytes: &'static [u8] = Box::leak(bytes.into_boxed_slice());
    read(&bytes[16..], db).ok().flatten()
}

fn read(payload: &'static [u8], db: &mut Db) -> DResult<Option<Kept>> {
    let mut d = Decoder::with_table(payload, FileId(0), std::rc::Rc::from([]), Default::default())?;
    let generation = u32::decode(&mut d)?;
    if String::decode(&mut d)? != compiler() {
        return Ok(None);
    }
    let same_program = String::decode(&mut d)? == db.identity;
    let mut files = Vec::new();
    for _ in 0..d.count()? {
        let (path, text) = (String::decode(&mut d)?, d.bytes()?);
        files.push((path, text, if bool::decode(&mut d)? { Some(d.bytes()?) } else { None }));
    }
    let mut syntax = HashMap::new();
    for (path, text, tree) in files {
        let Some(slot) = db.slot_of(&path) else { continue };
        if db.files[slot].text.as_bytes() == text {
            if let Some(tree) = tree {
                db.load_syntax(FileId(slot as u32), tree);
                syntax.insert(path, tree);
            }
        } else if same_program {
            db.files[slot].analyzed = Arc::from(&*String::from_utf8_lossy(text));
        }
    }
    let context = d.context();
    let bodies = (same_program && generation < GENERATIONS).then_some(d);
    Ok(Some(Kept { syntax, bodies, context, generation }))
}

/// Writes what the next process needs of `db`, whose analysis made `program`. `kept` is the file this one started from.
/// A file that cannot be written is not an error: the next build checks what this one did.
pub(crate) fn save(path: &Path, db: &Db, program: &Program, kept: Option<&Kept>) {
    // Bodies that are written back as they were need the table they were written with.
    let continued = kept.filter(|kept| kept.generation < GENERATIONS);
    let mut e = match continued {
        Some(kept) => Encoder::with_table_of(FileId(0), &kept.context),
        None => Encoder::with_table(FileId(0)),
    };
    continued.map_or(0, |kept| kept.generation + 1).encode(&mut e);
    compiler().encode(&mut e);
    db.identity.encode(&mut e);
    let files = db.program_files();
    e.uint(files.len() as u128);
    for slot in files {
        let file = &db.files[slot];
        file.path.encode(&mut e);
        e.bytes(file.text.as_bytes());
        // A tree with diagnostics is parsed again, to report them.
        let parsed = file.parsed.as_ref().filter(|parsed| parsed.diags.is_empty());
        parsed.is_some().encode(&mut e);
        if let Some(parsed) = parsed {
            match kept.and_then(|kept| kept.syntax.get(&file.path)) {
                Some(tree) => e.bytes(tree),
                None => e.bytes(&carrot_ctlib::ast_codec::encode_file(FileId(slot as u32), &parsed.ast)),
            }
        }
    }
    db.check_cache.write(&mut e);
    db.memory.write(&Places::of(program, db.check_cache.body_keys()), &mut e);
    let payload = e.finish_table();
    let _ = carrot_sema::library::store(path, |staged| {
        use std::io::Write;
        let mut file = std::fs::File::create(staged).map_err(|e| e.to_string())?;
        let written = (file.write_all(MAGIC))
            .and_then(|()| file.write_all(&hash64(&payload).to_le_bytes()))
            .and_then(|()| file.write_all(&payload));
        written.map_err(|e| e.to_string())
    });
}

/// The compiler that wrote the file: another one may encode a tree or check a body in another way.
fn compiler() -> String {
    carrot_sema::library::compiler_identity()
}

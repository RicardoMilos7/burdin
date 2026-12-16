//! The binary container of a `.ctlib` file (`spec/ctlib.md`, CL1-CL4).
//!
//! A library is one byte buffer: a fixed header, a table of sections, and the sections themselves. Every number is
//! little-endian, every section starts at a multiple of 8, and every record is a run of `u32`s, so a reader answers a
//! question by reading the few words it needs from the buffer, without deserializing the file first. The buffer can
//! be a file read into memory, a memory map, or bytes compiled into the executable (the embedded `std.ctlib`).
//!
//! ```text
//! header        48 bytes   magic, format version, section count, file length, checksum of the section table
//! section table 24 bytes   per section: tag, offset, length, reserved, checksum
//! sections                 META STRX MODS SYMS STRS SRCS SYNT, then the sections a compiler adds
//! ```
//!
//! Each section has a checksum of its own, so a reader that wants one section of a file reads and verifies only that
//! one ([`LibraryFile`]).
//!
//! Strings are interned once in `STRS` and named everywhere else by their index in `STRX`. `SYMS` is sorted by the
//! name's bytes, so a name is found by binary search, and the definers of one name are adjacent. A reader ignores a
//! section it does not know, so a later format may add sections without a version change; changing a record's
//! layout changes [`VERSION`].

use std::collections::HashMap;
use std::fmt;
use std::io::{Read, Seek};

/// The first 8 bytes of every library. The `\r\n` makes a copy that went through a text-mode transfer unreadable
/// instead of subtly wrong.
pub const MAGIC: [u8; 8] = *b"CTLIB\x00\r\n";
/// The layout of the records. A reader rejects any other version.
pub const VERSION: u32 = 4;

const HEADER_LEN: usize = 48;
const SECTION_ENTRY_LEN: usize = 24;
/// The string id that means "none" in a record.
pub const NONE: u32 = u32::MAX;

/// The section tags.
pub(crate) mod tag {
    pub const STRX: [u8; 4] = *b"STRX";
    pub const STRS: [u8; 4] = *b"STRS";
    pub const META: [u8; 4] = *b"META";
    pub const MODS: [u8; 4] = *b"MODS";
    pub const SYMS: [u8; 4] = *b"SYMS";
    pub const SRCS: [u8; 4] = *b"SRCS";
    pub const SYNT: [u8; 4] = *b"SYNT";
    /// The sections of the package itself, which [`super::write`] writes first.
    pub const PACKAGE: [[u8; 4]; 7] = [META, STRX, MODS, SYMS, STRS, SRCS, SYNT];
}

/// The checked state of the package and of everything it is checked on top of (`spec/ctlib.md`, CL12).
pub const CHECKED: [u8; 4] = *b"CHCK";
/// What else the package was built from and links: the files its `embed` items read, and its native libraries (CL9).
pub const INPUTS: [u8; 4] = *b"INPT";

/// The words of one module record in `MODS`: path, file, source offset, source length.
const MODULE_WORDS: usize = 4;
/// The words of one symbol record in `SYMS`: name, module, kind.
const SYMBOL_WORDS: usize = 3;
/// The words of the package record in `META`, before the two hashes.
const META_WORDS: usize = 8;

/// Why a buffer is not a library this compiler reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The buffer does not start with [`MAGIC`].
    NotALibrary,
    /// A library of another format version.
    Version(u32),
    /// The buffer is shorter than the length the header records: a partial write or a truncated copy.
    Truncated,
    /// The checksum does not match the contents.
    Checksum,
    /// A section or record points outside the buffer, or a required section is missing.
    Malformed(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotALibrary => f.write_str("not a Carrot library (bad magic number)"),
            Error::Version(v) => {
                write!(f, "library format version {v} is not {VERSION}, the version this compiler reads")
            }
            Error::Truncated => f.write_str("the library is truncated"),
            Error::Checksum => f.write_str("the library's checksum does not match its contents"),
            Error::Malformed(what) => write!(f, "the library is malformed: {what}"),
        }
    }
}

impl std::error::Error for Error {}

/// What a symbol names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SymbolKind {
    /// A top-level item every module of a program can name: a function, type, interface, constant, alias,
    /// annotation, or extern function.
    Item = 0,
    /// A module, by its whole path (`a.b`).
    Module = 1,
    /// A top-level item another module reaches only through a `use` of its module or a qualified path: a `priv` item,
    /// or a value of a module the prelude does not copy (`target`, `build`, `testing`).
    Private = 2,
}

impl SymbolKind {
    fn from_u32(value: u32) -> Option<SymbolKind> {
        match value {
            0 => Some(SymbolKind::Item),
            1 => Some(SymbolKind::Module),
            2 => Some(SymbolKind::Private),
            _ => None,
        }
    }
}

/// A 64-bit hash of `data` for the checksum: fast and well mixed, not cryptographic. It detects a truncated,
/// partially written, or corrupted file; the cache key, not the checksum, decides whether a library is current.
pub fn hash64(data: &[u8]) -> u64 {
    const K: u64 = 0x9E37_79B9_7F4A_7C15;
    let mix = |h: u64, word: &[u8; 8]| (h ^ u64::from_le_bytes(*word)).wrapping_mul(K).rotate_left(29);
    let mut h: u64 = 0xCBF2_9CE4_8422_2325 ^ (data.len() as u64).wrapping_mul(K);
    // Four lanes at a time: a multiplication waits for the one before it in its lane only.
    let (blocks, data) = data.as_chunks::<32>();
    let mut lanes = [h, h.rotate_left(16), h.rotate_left(32), h.rotate_left(48)];
    for block in blocks {
        let (words, _) = block.as_chunks::<8>();
        for (lane, word) in lanes.iter_mut().zip(words) {
            *lane = mix(*lane, word);
        }
    }
    for lane in lanes {
        h = mix(h, &lane.to_le_bytes());
    }
    let (chunks, remainder) = data.as_chunks::<8>();
    for chunk in chunks {
        h = mix(h, chunk);
    }
    let mut tail = [0u8; 8];
    tail[..remainder.len()].copy_from_slice(remainder);
    h = (h ^ u64::from_le_bytes(tail)).wrapping_mul(K);
    // Final avalanche (the murmur3 finalizer), so every input bit reaches every output bit.
    h ^= h >> 33;
    h = h.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    h ^= h >> 33;
    h = h.wrapping_mul(0xC4CE_B9FE_1A85_EC53);
    h ^ (h >> 33)
}

// ---------------------------------------------------------------------------------------------------------------
// The model a writer serializes.

/// One module of a library, as the writer receives it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModuleData {
    /// The module path inside `src/`: `["geometry", "shapes"]`. Empty for a one-file package.
    pub path: Vec<String>,
    /// The path diagnostics show for the module's file (`<std>/io.ct` for the embedded standard library).
    pub file: String,
    /// The source text.
    pub source: String,
    /// The names the module declares at the top level that every module can write (see [`SymbolKind::Item`]).
    pub items: Vec<String>,
    /// The names the module declares that only a module naming it can reach (see [`SymbolKind::Private`]).
    pub private_items: Vec<String>,
    /// The module's syntax tree, encoded by [`crate::ast_codec::encode_file`] (CL7). `None` when the library does
    /// not store it, and then a reader parses the source.
    pub syntax: Option<Vec<u8>>,
}

/// A whole library, as the writer receives it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LibraryData {
    /// The package name.
    pub name: String,
    /// The edition the package is written against (`2027`).
    pub edition: String,
    /// The module other packages reach as `use <package>`, as an index into `modules`.
    pub root_module: Option<usize>,
    /// What the library was built from and by: a cache uses it to decide whether the library is current.
    pub key: String,
    /// The hash of the package's interface: everything but the function bodies (CL6).
    pub interface_hash: [u8; 32],
    /// The hash of the whole package: every byte of every module (CL6).
    pub implementation_hash: [u8; 32],
    pub modules: Vec<ModuleData>,
    /// Sections a compiler adds, each with a tag of its own ([`CHECKED`], [`INPUTS`]). They come last in the file.
    pub extra: Vec<([u8; 4], Vec<u8>)>,
}

// ---------------------------------------------------------------------------------------------------------------
// Writing.

struct Strings {
    ids: HashMap<String, u32>,
    list: Vec<String>,
}

impl Strings {
    fn id(&mut self, text: &str) -> u32 {
        if let Some(&id) = self.ids.get(text) {
            return id;
        }
        let id = self.list.len() as u32;
        self.list.push(text.to_string());
        self.ids.insert(text.to_string(), id);
        id
    }
}

fn push_words(out: &mut Vec<u8>, words: &[u32]) {
    for word in words {
        out.extend_from_slice(&word.to_le_bytes());
    }
}

fn to_u32(value: usize, what: &'static str) -> u32 {
    u32::try_from(value).unwrap_or_else(|_| panic!("a library's {what} must fit in 32 bits"))
}

/// Serializes `lib`. The result is deterministic: the same data gives the same bytes, so a library built twice from
/// the same source is identical (the release build is reproducible).
pub fn write(lib: &LibraryData) -> Vec<u8> {
    let mut strings = Strings { ids: HashMap::new(), list: Vec::new() };
    let mut mods: Vec<u32> = Vec::new();
    let mut symbols: Vec<(u32, u32, u32)> = Vec::new();
    let mut sources: Vec<u8> = Vec::new();
    let syntax = blobs(lib.modules.iter().map(|m| m.syntax.as_deref()));

    let name = strings.id(&lib.name);
    let edition = strings.id(&lib.edition);
    let key = strings.id(&lib.key);
    for (index, module) in lib.modules.iter().enumerate() {
        let index = to_u32(index, "module count");
        let path = strings.id(&module.path.join("."));
        let file = strings.id(&module.file);
        let src_off = to_u32(sources.len(), "source size");
        sources.extend_from_slice(module.source.as_bytes());
        let src_len = to_u32(module.source.len(), "source size");
        mods.extend_from_slice(&[path, file, src_off, src_len]);
        for item in &module.items {
            symbols.push((strings.id(item), index, SymbolKind::Item as u32));
        }
        for item in &module.private_items {
            symbols.push((strings.id(item), index, SymbolKind::Private as u32));
        }
        if !module.path.is_empty() {
            symbols.push((path, index, SymbolKind::Module as u32));
        }
    }
    // Sorted by the name's bytes, then module and kind, so lookups binary-search and the output is deterministic.
    symbols.sort_by(|a, b| {
        strings.list[a.0 as usize]
            .as_bytes()
            .cmp(strings.list[b.0 as usize].as_bytes())
            .then((a.1, a.2).cmp(&(b.1, b.2)))
    });
    symbols.dedup();
    let mut syms: Vec<u32> = Vec::with_capacity(symbols.len() * SYMBOL_WORDS);
    for (name, module, kind) in symbols {
        syms.extend_from_slice(&[name, module, kind]);
    }

    let mut strs: Vec<u8> = Vec::new();
    let mut strx: Vec<u32> = Vec::with_capacity(strings.list.len() * 2);
    for text in &strings.list {
        strx.push(to_u32(strs.len(), "string size"));
        strx.push(to_u32(text.len(), "string size"));
        strs.extend_from_slice(text.as_bytes());
    }
    let mut meta: Vec<u8> = Vec::new();
    push_words(
        &mut meta,
        &[
            name,
            edition,
            lib.root_module.map_or(NONE, |m| to_u32(m, "module count")),
            to_u32(lib.modules.len(), "module count"),
            key,
            0,
            0,
            0,
        ],
    );
    meta.extend_from_slice(&lib.interface_hash);
    meta.extend_from_slice(&lib.implementation_hash);

    let words = |list: &[u32]| {
        let mut out = Vec::with_capacity(list.len() * 4);
        push_words(&mut out, list);
        out
    };
    let (strx, mods, syms) = (words(&strx), words(&mods), words(&syms));
    let mut sections: Vec<([u8; 4], &[u8])> = vec![
        (tag::META, &meta),
        (tag::STRX, &strx),
        (tag::MODS, &mods),
        (tag::SYMS, &syms),
        (tag::STRS, &strs),
        (tag::SRCS, &sources),
        (tag::SYNT, &syntax),
    ];
    sections.extend(lib.extra.iter().map(|(tag, body)| (*tag, body.as_slice())));

    let table_len = sections.len() * SECTION_ENTRY_LEN;
    let mut offset = align8(HEADER_LEN + table_len);
    let mut table: Vec<u8> = Vec::with_capacity(table_len);
    for (tag, body) in &sections {
        table.extend_from_slice(tag);
        push_words(&mut table, &[to_u32(offset, "file size"), to_u32(body.len(), "file size"), 0]);
        table.extend_from_slice(&hash64(body).to_le_bytes());
        offset = align8(offset + body.len());
    }
    let mut out = vec![0u8; HEADER_LEN];
    out.extend_from_slice(&table);
    for (_, body) in &sections {
        out.resize(align8(out.len()), 0);
        out.extend_from_slice(body);
    }
    out.resize(align8(out.len()), 0);
    out[0..8].copy_from_slice(&MAGIC);
    out[8..12].copy_from_slice(&VERSION.to_le_bytes());
    out[12..16].copy_from_slice(&to_u32(sections.len(), "section count").to_le_bytes());
    let len = out.len() as u64;
    out[16..24].copy_from_slice(&len.to_le_bytes());
    let checksum = hash64(&table);
    out[24..32].copy_from_slice(&checksum.to_le_bytes());
    out
}

/// A section of one optional blob per module: a word pair (offset, length) per module, the offset `NONE` for a
/// module without one, then the blobs.
fn blobs<'b>(list: impl Iterator<Item = Option<&'b [u8]>>) -> Vec<u8> {
    let list: Vec<Option<&[u8]>> = list.collect();
    let mut index: Vec<u32> = Vec::with_capacity(list.len() * 2);
    let mut data: Vec<u8> = Vec::new();
    for blob in &list {
        match blob {
            Some(bytes) => {
                index.push(to_u32(data.len(), "blob size"));
                index.push(to_u32(bytes.len(), "blob size"));
                data.extend_from_slice(bytes);
            }
            None => index.extend_from_slice(&[NONE, 0]),
        }
    }
    let mut out = Vec::with_capacity(index.len() * 4 + data.len());
    push_words(&mut out, &index);
    out.extend_from_slice(&data);
    out
}

fn align8(n: usize) -> usize {
    (n + 7) & !7
}

// ---------------------------------------------------------------------------------------------------------------
// Reading.

/// A section's bytes.
#[derive(Clone, Copy)]
struct Section<'a> {
    bytes: &'a [u8],
}

impl<'a> Section<'a> {
    fn word(&self, index: usize) -> u32 {
        let at = index * 4;
        u32::from_le_bytes(self.bytes[at..at + 4].try_into().expect("a 4-byte word"))
    }

    fn words(&self) -> usize {
        self.bytes.len() / 4
    }
}

/// One entry of the section table.
#[derive(Clone, Copy)]
struct Entry {
    tag: [u8; 4],
    offset: u32,
    len: u32,
    checksum: u64,
}

impl Entry {
    fn range(&self) -> std::ops::Range<usize> {
        self.offset as usize..self.offset as usize + self.len as usize
    }
}

/// The section table of a library, read from the start of its bytes.
struct Table {
    entries: Vec<Entry>,
}

impl Table {
    /// The length the header records, after checking that the bytes start a library of this version.
    fn file_len(bytes: &[u8]) -> Result<u64, Error> {
        if bytes.len() < HEADER_LEN || bytes[0..8] != MAGIC {
            return Err(Error::NotALibrary);
        }
        let version = word_at(bytes, 8);
        if version != VERSION {
            return Err(Error::Version(version));
        }
        Ok(long_at(bytes, 16))
    }

    /// The bytes before the first section: the header and the table.
    fn head_len(bytes: &[u8]) -> Result<usize, Error> {
        Table::file_len(bytes)?;
        let table = (word_at(bytes, 12) as usize).checked_mul(SECTION_ENTRY_LEN).ok_or(Error::Truncated)?;
        table.checked_add(HEADER_LEN).ok_or(Error::Truncated)
    }

    fn read(bytes: &[u8], verify: bool) -> Result<Table, Error> {
        let len = Table::file_len(bytes)?;
        let table = bytes.get(HEADER_LEN..Table::head_len(bytes)?).ok_or(Error::Truncated)?;
        if verify && hash64(table) != long_at(bytes, 24) {
            return Err(Error::Checksum);
        }
        let mut entries = Vec::new();
        for at in (0..table.len()).step_by(SECTION_ENTRY_LEN) {
            let entry = Entry {
                tag: table[at..at + 4].try_into().expect("a 4-byte tag"),
                offset: word_at(table, at + 4),
                len: word_at(table, at + 8),
                checksum: long_at(table, at + 16),
            };
            if !entry.offset.is_multiple_of(8) || u64::from(entry.offset) + u64::from(entry.len) > len {
                return Err(Error::Malformed("a section lies outside the file"));
            }
            entries.push(entry);
        }
        Ok(Table { entries })
    }

    fn find(&self, tag: [u8; 4]) -> Option<&Entry> {
        self.entries.iter().find(|e| e.tag == tag)
    }
}

fn word_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().expect("a 4-byte word"))
}

fn long_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().expect("an 8-byte word"))
}

/// A library on disk, read a section at a time: a build that needs a package's checked state does not read its
/// sources, and one that needs its syntax trees does not read its checked state.
pub struct LibraryFile {
    file: std::fs::File,
    head: Vec<u8>,
    table: Table,
}

impl LibraryFile {
    /// Opens the file and reads its section table. `None` when there is no such file or it is not a whole library.
    pub fn open(path: &std::path::Path) -> Option<LibraryFile> {
        let mut file = std::fs::File::open(path).ok()?;
        let mut head = vec![0u8; HEADER_LEN];
        file.read_exact(&mut head).ok()?;
        if file.metadata().ok()?.len() < Table::file_len(&head).ok()? {
            return None;
        }
        let head_len = Table::head_len(&head).ok()?;
        // A library has a handful of sections; a huge table is damage.
        if head_len > HEADER_LEN + 1024 * SECTION_ENTRY_LEN {
            return None;
        }
        head.resize(head_len, 0);
        file.read_exact(&mut head[HEADER_LEN..]).ok()?;
        let table = Table::read(&head, true).ok()?;
        Some(LibraryFile { file, head, table })
    }

    /// The length of one section, read from the section table alone. `None` when the file has no such section.
    pub fn section_len(&self, tag: [u8; 4]) -> Option<usize> {
        self.table.find(tag).map(|entry| entry.len as usize)
    }

    /// The bytes of one section, verified.
    pub fn section(&mut self, tag: [u8; 4]) -> Option<Vec<u8>> {
        let entry = *self.table.find(tag)?;
        self.file.seek(std::io::SeekFrom::Start(u64::from(entry.offset))).ok()?;
        let mut bytes = vec![0u8; entry.len as usize];
        self.file.read_exact(&mut bytes).ok()?;
        (hash64(&bytes) == entry.checksum).then_some(bytes)
    }

    /// The package itself (its modules, symbols, sources, and syntax trees), without the sections a compiler added.
    /// The bytes are kept for the rest of the run, so a syntax tree read from them may leave its function bodies
    /// encoded (CL8).
    pub fn package(&mut self) -> Option<Library<'static>> {
        let own = self.table.entries.iter().filter(|e| tag::PACKAGE.contains(&e.tag));
        let end = own.map(|e| e.range().end).max()?.max(self.head.len());
        let mut bytes = self.head.clone();
        bytes.resize(end, 0);
        self.file.seek(std::io::SeekFrom::Start(self.head.len() as u64)).ok()?;
        self.file.read_exact(&mut bytes[self.head.len()..]).ok()?;
        Library::open_prefix(Box::leak(bytes.into_boxed_slice()), true).ok()
    }
}

/// A library read from a buffer. Opening one checks the header and the section bounds and nothing else; every
/// question afterwards reads only the records it needs. All checks of record contents happen when the library is
/// opened ([`Library::open`]), so the accessors below cannot fail.
#[derive(Clone, Copy)]
pub struct Library<'a> {
    bytes: &'a [u8],
    strx: Section<'a>,
    strs: Section<'a>,
    meta: Section<'a>,
    mods: Section<'a>,
    syms: Section<'a>,
    srcs: Section<'a>,
    synt: Section<'a>,
}

/// One module of an opened library.
#[derive(Clone, Copy)]
pub struct Module<'a> {
    lib: Library<'a>,
    index: usize,
}

impl<'a> Library<'a> {
    /// Opens a library and verifies its checksums: what a reader of a file on disk does.
    pub fn open(bytes: &'a [u8]) -> Result<Library<'a>, Error> {
        Library::open_with(bytes, true)
    }

    /// Opens a library. `verify` checks the checksums, which reads every byte once; a library compiled into the
    /// executable was verified when it was built and is opened without it.
    pub fn open_with(bytes: &'a [u8], verify: bool) -> Result<Library<'a>, Error> {
        let len = Table::file_len(bytes)?;
        if (bytes.len() as u64) < len {
            return Err(Error::Truncated);
        }
        Library::open_prefix(&bytes[..len as usize], verify)
    }

    /// Opens a library from the start of its file. The package's own sections must be there; a section a compiler
    /// added may lie past the end of `bytes`.
    fn open_prefix(bytes: &'a [u8], verify: bool) -> Result<Library<'a>, Error> {
        let table = Table::read(bytes, verify)?;
        let get = |tag: [u8; 4]| -> Result<Option<Section<'a>>, Error> {
            let Some(entry) = table.find(tag) else { return Ok(None) };
            let Some(section) = bytes.get(entry.range()) else { return Err(Error::Truncated) };
            if verify && hash64(section) != entry.checksum {
                return Err(Error::Checksum);
            }
            Ok(Some(Section { bytes: section }))
        };
        let need = |tag: [u8; 4], what: &'static str| get(tag)?.ok_or(Error::Malformed(what));
        let lib = Library {
            bytes,
            strx: need(tag::STRX, "no string index")?,
            strs: need(tag::STRS, "no strings")?,
            meta: need(tag::META, "no package record")?,
            mods: need(tag::MODS, "no module table")?,
            syms: need(tag::SYMS, "no symbol table")?,
            srcs: need(tag::SRCS, "no sources")?,
            // A library without syntax trees is valid: its modules are parsed from source.
            synt: get(tag::SYNT)?.unwrap_or(Section { bytes: &[] }),
        };
        if verify {
            for entry in table.entries.iter().filter(|e| !tag::PACKAGE.contains(&e.tag)) {
                if let Some(section) = bytes.get(entry.range())
                    && hash64(section) != entry.checksum
                {
                    return Err(Error::Checksum);
                }
            }
        }
        lib.validate()?;
        Ok(lib)
    }

    /// A section a compiler added ([`LibraryData::extra`]).
    pub fn extra(&self, tag: [u8; 4]) -> Option<&'a [u8]> {
        let table = Table::read(self.bytes, false).expect("the table was read when the library was opened");
        self.bytes.get(table.find(tag)?.range())
    }

    /// Checks every record once, so the accessors can index without failing: the string index, the package record,
    /// the module table, and the symbol table.
    fn validate(&self) -> Result<(), Error> {
        let word_sized = |s: Section<'_>| s.bytes.len().is_multiple_of(4);
        if ![self.strx, self.meta, self.mods, self.syms].into_iter().all(word_sized) {
            return Err(Error::Malformed("a table is not a whole number of words"));
        }
        if !self.strx.words().is_multiple_of(2) || self.meta.bytes.len() != META_WORDS * 4 + 64 {
            return Err(Error::Malformed("a record has the wrong size"));
        }
        let strings = self.strx.words() / 2;
        for id in 0..strings {
            let (off, len) = (self.strx.word(id * 2) as usize, self.strx.word(id * 2 + 1) as usize);
            match self.strs.bytes.get(off..off + len) {
                Some(text) if std::str::from_utf8(text).is_ok() => {}
                _ => return Err(Error::Malformed("a string lies outside the string data or is not UTF-8")),
            }
        }
        let string = |id: u32| (id as usize) < strings;
        if !string(self.meta.word(0)) || !string(self.meta.word(1)) || !string(self.meta.word(4)) {
            return Err(Error::Malformed("the package record names a missing string"));
        }
        if !self.mods.words().is_multiple_of(MODULE_WORDS)
            || self.mods.words() / MODULE_WORDS != self.meta.word(3) as usize
        {
            return Err(Error::Malformed("the module table does not match the package record"));
        }
        let modules = self.module_count();
        if self.meta.word(2) != NONE && self.meta.word(2) as usize >= modules {
            return Err(Error::Malformed("the root module is out of range"));
        }
        for m in 0..modules {
            let w = |i: usize| self.mods.word(m * MODULE_WORDS + i);
            let src_end = (w(2) as usize).checked_add(w(3) as usize);
            let source_ok = src_end
                .and_then(|end| self.srcs.bytes.get(w(2) as usize..end))
                .is_some_and(|text| std::str::from_utf8(text).is_ok());
            if !(string(w(0)) && string(w(1)) && source_ok) {
                return Err(Error::Malformed("a module record is out of range"));
            }
        }
        if !self.synt.bytes.is_empty() {
            let index_len = modules * 8;
            if self.synt.bytes.len() < index_len {
                return Err(Error::Malformed("the syntax index is shorter than the module table"));
            }
            for m in 0..modules {
                let (off, len) = (self.synt.word(m * 2), self.synt.word(m * 2 + 1) as usize);
                if off == NONE {
                    continue;
                }
                let start = index_len.checked_add(off as usize);
                if start.and_then(|s| s.checked_add(len)).is_none_or(|end| end > self.synt.bytes.len()) {
                    return Err(Error::Malformed("a syntax tree lies outside its section"));
                }
            }
        }
        if !self.syms.words().is_multiple_of(SYMBOL_WORDS) {
            return Err(Error::Malformed("the symbol table is not a whole number of records"));
        }
        let mut previous: Option<&str> = None;
        for s in 0..self.syms.words() / SYMBOL_WORDS {
            let (name, module, kind) = (self.syms.word(s * 3), self.syms.word(s * 3 + 1), self.syms.word(s * 3 + 2));
            if !string(name) || module as usize >= modules || SymbolKind::from_u32(kind).is_none() {
                return Err(Error::Malformed("a symbol record is out of range"));
            }
            let text = self.string(name);
            if previous.is_some_and(|p| p > text) {
                return Err(Error::Malformed("the symbol table is not sorted"));
            }
            previous = Some(text);
        }
        Ok(())
    }

    /// The whole buffer, as it was opened (cut to the length the header records).
    pub fn bytes(&self) -> &'a [u8] {
        self.bytes
    }

    fn string(&self, id: u32) -> &'a str {
        let (off, len) = (self.strx.word(id as usize * 2) as usize, self.strx.word(id as usize * 2 + 1) as usize);
        std::str::from_utf8(&self.strs.bytes[off..off + len]).expect("strings are checked when the library is opened")
    }

    /// The package's name.
    pub fn name(&self) -> &'a str {
        self.string(self.meta.word(0))
    }

    /// The edition the package is written against.
    pub fn edition(&self) -> &'a str {
        self.string(self.meta.word(1))
    }

    /// The module other packages reach as `use <package>`.
    pub fn root_module(&self) -> Option<usize> {
        let root = self.meta.word(2);
        (root != NONE).then_some(root as usize)
    }

    /// What the library was built from and by (its cache key).
    pub fn key(&self) -> &'a str {
        self.string(self.meta.word(4))
    }

    /// The hash of the package's interface (CL6).
    pub fn interface_hash(&self) -> [u8; 32] {
        self.meta.bytes[META_WORDS * 4..META_WORDS * 4 + 32].try_into().expect("a 32-byte hash")
    }

    /// The hash of the whole package (CL6).
    pub fn implementation_hash(&self) -> [u8; 32] {
        self.meta.bytes[META_WORDS * 4 + 32..META_WORDS * 4 + 64].try_into().expect("a 32-byte hash")
    }

    pub fn module_count(&self) -> usize {
        self.mods.words() / MODULE_WORDS
    }

    pub fn module(&self, index: usize) -> Module<'a> {
        assert!(index < self.module_count(), "module {index} is out of range");
        Module { lib: *self, index }
    }

    pub fn modules(&self) -> impl Iterator<Item = Module<'a>> + '_ {
        (0..self.module_count()).map(|i| self.module(i))
    }

    fn symbol_count(&self) -> usize {
        self.syms.words() / SYMBOL_WORDS
    }

    fn symbol_name(&self, index: usize) -> &'a str {
        self.string(self.syms.word(index * SYMBOL_WORDS))
    }

    /// The modules that declare `name`, with what the name is there: a binary search of the symbol table, so the
    /// cost does not grow with the package (CL3).
    pub fn lookup(&self, name: &str) -> impl Iterator<Item = (usize, SymbolKind)> + '_ {
        let count = self.symbol_count();
        // The first symbol whose name is not less than `name`.
        let (mut lo, mut hi) = (0usize, count);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.symbol_name(mid).as_bytes() < name.as_bytes() {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let name = name.to_string();
        (lo..count).take_while(move |&i| self.symbol_name(i) == name).map(move |i| {
            let module = self.syms.word(i * SYMBOL_WORDS + 1) as usize;
            let kind = SymbolKind::from_u32(self.syms.word(i * SYMBOL_WORDS + 2)).expect("kinds are checked");
            (module, kind)
        })
    }

    /// Every symbol, in name order.
    pub fn symbols(&self) -> impl Iterator<Item = (&'a str, usize, SymbolKind)> + '_ {
        (0..self.symbol_count()).map(move |i| {
            let module = self.syms.word(i * SYMBOL_WORDS + 1) as usize;
            let kind = SymbolKind::from_u32(self.syms.word(i * SYMBOL_WORDS + 2)).expect("kinds are checked");
            (self.symbol_name(i), module, kind)
        })
    }

    /// Decodes the whole library back into its model. A tool and the tests use it; the compiler reads records.
    pub fn to_data(&self) -> LibraryData {
        LibraryData {
            name: self.name().to_string(),
            edition: self.edition().to_string(),
            root_module: self.root_module(),
            key: self.key().to_string(),
            interface_hash: self.interface_hash(),
            implementation_hash: self.implementation_hash(),
            modules: self
                .modules()
                .map(|m| {
                    let names = |wanted: SymbolKind| -> Vec<String> {
                        let mut names: Vec<String> = self
                            .symbols()
                            .filter(|&(_, module, kind)| module == m.index && kind == wanted)
                            .map(|(name, _, _)| name.to_string())
                            .collect();
                        names.sort();
                        names
                    };
                    ModuleData {
                        path: m.path(),
                        file: m.file().to_string(),
                        source: m.source().to_string(),
                        items: names(SymbolKind::Item),
                        private_items: names(SymbolKind::Private),
                        syntax: m.syntax().map(<[u8]>::to_vec),
                    }
                })
                .collect(),
            extra: (Table::read(self.bytes, false).iter())
                .flat_map(|table| &table.entries)
                .filter(|e| !tag::PACKAGE.contains(&e.tag))
                .filter_map(|e| Some((e.tag, self.bytes.get(e.range())?.to_vec())))
                .collect(),
        }
    }
}

impl<'a> Module<'a> {
    fn word(&self, i: usize) -> u32 {
        self.lib.mods.word(self.index * MODULE_WORDS + i)
    }

    pub fn index(&self) -> usize {
        self.index
    }

    /// The module path joined with `.` (empty for a one-file package).
    pub fn dotted_path(&self) -> &'a str {
        self.lib.string(self.word(0))
    }

    /// The module path, one segment per element.
    pub fn path(&self) -> Vec<String> {
        let dotted = self.dotted_path();
        if dotted.is_empty() { Vec::new() } else { dotted.split('.').map(str::to_string).collect() }
    }

    /// The path diagnostics show for the module's file.
    pub fn file(&self) -> &'a str {
        self.lib.string(self.word(1))
    }

    /// The module's encoded syntax tree (CL7), borrowed from the library's buffer; `None` when the library does not
    /// store one. [`crate::ast_codec::decode_file`] reads it.
    pub fn syntax(&self) -> Option<&'a [u8]> {
        let synt = self.lib.synt;
        if synt.bytes.is_empty() {
            return None;
        }
        let (off, len) = (synt.word(self.index * 2), synt.word(self.index * 2 + 1) as usize);
        if off == NONE {
            return None;
        }
        let start = self.lib.module_count() * 8 + off as usize;
        Some(&synt.bytes[start..start + len])
    }

    /// The module's source text, borrowed from the library's buffer.
    pub fn source(&self) -> &'a str {
        let (off, len) = (self.word(2) as usize, self.word(3) as usize);
        std::str::from_utf8(&self.lib.srcs.bytes[off..off + len])
            .expect("sources are checked when the library is opened")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> LibraryData {
        LibraryData {
            name: "geo".into(),
            edition: "2027".into(),
            root_module: Some(0),
            key: "key-1".into(),
            interface_hash: [1; 32],
            implementation_hash: [2; 32],
            modules: vec![
                ModuleData {
                    path: vec!["geo".into()],
                    file: "src/geo.ct".into(),
                    source: "fn area(): i32 { 1 }\n".into(),
                    items: vec!["area".into(), "Shape".into()],
                    private_items: vec!["helper".into()],
                    syntax: Some(vec![1, 2, 3, 4, 5]),
                },
                ModuleData {
                    path: vec!["shapes".into(), "point".into()],
                    file: "src/shapes/point.ct".into(),
                    source: "struct Point { x: i32 }\n".into(),
                    items: vec!["Point".into()],
                    private_items: Vec::new(),
                    syntax: None,
                },
            ],
            extra: vec![(CHECKED, vec![9; 40]), (INPUTS, b"inputs".to_vec())],
        }
    }

    #[test]
    fn a_library_round_trips() {
        let data = sample();
        let bytes = write(&data);
        let lib = Library::open(&bytes).expect("opens");
        let mut expected = data.clone();
        for m in &mut expected.modules {
            m.items.sort();
            m.private_items.sort();
        }
        assert_eq!(lib.to_data(), expected);
        assert_eq!(lib.module(1).source(), "struct Point { x: i32 }\n");
        assert_eq!(lib.module(1).path(), vec!["shapes".to_string(), "point".to_string()]);
    }

    #[test]
    fn a_library_file_is_read_a_section_at_a_time() {
        let path = std::env::temp_dir().join(format!("carrot-ctlib-{}.ctlib", std::process::id()));
        let mut bytes = write(&sample());
        // Damage in one section is seen by whoever reads that section, and by nobody else.
        let at = bytes.windows(40).position(|w| w == [9; 40]).expect("the checked state is stored as it is");
        bytes[at] = 8;
        std::fs::write(&path, &bytes).unwrap();
        let mut file = LibraryFile::open(&path).expect("opens");
        assert_eq!(file.section(INPUTS).as_deref(), Some(&b"inputs"[..]));
        assert_eq!(file.section(CHECKED), None);
        assert_eq!(file.section(*b"NONE"), None);
        let package = file.package().expect("the package's own sections are whole");
        assert_eq!((package.name(), package.module(0).syntax()), ("geo", Some(&[1, 2, 3, 4, 5][..])));
        assert_eq!(package.extra(CHECKED), None, "the package is read without the added sections");
        std::fs::write(&path, &bytes[..bytes.len() - 8]).unwrap();
        assert!(LibraryFile::open(&path).is_none(), "a truncated file opened");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn writing_is_deterministic() {
        assert_eq!(write(&sample()), write(&sample()));
    }

    #[test]
    fn lookup_finds_every_definer_by_binary_search() {
        let bytes = write(&sample());
        let lib = Library::open(&bytes).unwrap();
        assert_eq!(lib.lookup("helper").collect::<Vec<_>>(), vec![(0, SymbolKind::Private)]);
        let point: Vec<_> = lib.lookup("Point").collect();
        assert_eq!(point, vec![(1, SymbolKind::Item)]);
        assert_eq!(lib.lookup("shapes.point").collect::<Vec<_>>(), vec![(1, SymbolKind::Module)]);
        assert_eq!(lib.lookup("geo").collect::<Vec<_>>(), vec![(0, SymbolKind::Module)]);
        assert_eq!(lib.lookup("shapes").count(), 0);
        assert_eq!(lib.lookup("missing").count(), 0);
        assert_eq!(lib.lookup("").count(), 0);
    }

    #[test]
    fn a_damaged_library_is_rejected() {
        let bytes = write(&sample());
        assert_eq!(Library::open(&bytes[..bytes.len() - 8]).err(), Some(Error::Truncated));
        assert_eq!(Library::open(b"not a library at all, not at all, no no no no no").err(), Some(Error::NotALibrary));
        let mut flipped = bytes.clone();
        // The last section ends where its padding starts.
        let last = flipped.len() - 3;
        flipped[last] ^= 0x40;
        assert_eq!(Library::open(&flipped).err(), Some(Error::Checksum));
        let mut version = bytes.clone();
        version[8] = 99;
        assert_eq!(Library::open(&version).err(), Some(Error::Version(99)));
    }

    #[test]
    fn every_truncation_and_byte_flip_is_an_error_not_a_panic() {
        let bytes = write(&sample());
        for len in 0..bytes.len() {
            assert!(Library::open(&bytes[..len]).is_err(), "a library cut to {len} bytes opened");
        }
        // Without the checksum, the structural checks alone must still keep every accessor in bounds.
        for at in 0..bytes.len() {
            for bit in [0x01u8, 0x80] {
                let mut damaged = bytes.clone();
                damaged[at] ^= bit;
                if let Ok(lib) = Library::open_with(&damaged, false) {
                    let _ = lib.to_data();
                    for (name, _, _) in lib.symbols() {
                        let _ = lib.lookup(name).count();
                    }
                }
            }
        }
    }

    #[test]
    fn the_checksum_sees_every_byte() {
        let data: Vec<u8> = (0..1000u32).map(|i| (i * 7) as u8).collect();
        let base = hash64(&data);
        for at in [0, 1, 7, 8, 500, 998, 999] {
            let mut changed = data.clone();
            changed[at] ^= 1;
            assert_ne!(hash64(&changed), base, "a change at byte {at} was not seen");
        }
        assert_ne!(hash64(&data[..999]), base);
    }
}

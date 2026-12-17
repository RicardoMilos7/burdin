//! The binary codec of a library's metadata (`spec/ctlib.md`, CL7).
//!
//! A value is written as a run of LEB128 varints and raw bytes, in field order, with no names and no padding: the
//! reader knows the layout from the type it asks for. An enum is its variant's tag (a varint) followed by the
//! variant's fields. A span is relative to the file the value belongs to, so a decoded tree takes the file id of the
//! build that loads it. Every read is checked: a short or damaged buffer is an [`Error`], never a panic.
//!
//! [`codec_struct!`] and [`codec_enum!`] write the two impls for a type from the list of its fields, so the layout of
//! a type is the order its fields are named in one place.

use crate::format::Error;
use carrot_diag::{FileId, Span};

/// Writes values into a byte buffer.
pub struct Encoder {
    pub buf: Vec<u8>,
    /// The file whose spans are written without their file id.
    pub file: FileId,
    /// What the offsets of the spans in [`Encoder::file`] are relative to, so a value that is read back for a
    /// declaration that moved needs no change ([`Encoder::anchored`]).
    base: u32,
    /// While an anchored part is written, the bytes its spans cover in each file.
    covered: Option<Vec<Span>>,
    /// Files written as an index into a list the decoder supplies, so a value refers to them by position and not by
    /// the id one run gave them.
    pub files: Option<std::collections::HashMap<u32, u32>>,
    /// The shared values written so far, by address: a value an `Rc` shares is written once, and a reference to
    /// it after that, so the reader shares it too.
    shared: std::collections::HashMap<usize, u32>,
    shared_strs: std::collections::HashMap<usize, u32>,
    /// With a table, an `Rc<str>` is its number in it. Then a value refers to nothing written before it, and can be
    /// read on its own ([`Encoder::lazy`]).
    table: Option<StrTable>,
    /// The context of the parts this encoder may write back as their old bytes: what was seeded from
    /// [`Encoder::with_table_of`], when later parts can refer to the strings and files it already numbered.
    reuse: Option<Context>,
}

/// The strings of everything written with one table, by number.
#[derive(Default)]
struct StrTable {
    numbers: std::collections::HashMap<std::rc::Rc<str>, u32>,
    strs: Vec<std::rc::Rc<str>>,
}

impl StrTable {
    /// The number of `text` in the table, which takes it if it is new.
    fn number(&mut self, text: &str) -> u32 {
        if let Some(&n) = self.numbers.get(text) {
            return n;
        }
        let n = self.strs.len() as u32;
        let text: std::rc::Rc<str> = std::rc::Rc::from(text);
        self.numbers.insert(text.clone(), n);
        self.strs.push(text);
        n
    }
}

/// What an encoder was writing when a part that is read alone began.
pub struct Outer {
    buf: Vec<u8>,
    shared: std::collections::HashMap<usize, u32>,
    shared_strs: std::collections::HashMap<usize, u32>,
}

impl Encoder {
    /// Writes the value at `address` once (tag 1 and the value) and a reference after that (tag 0 and its number).
    fn shared_once(&mut self, address: usize, write: impl FnOnce(&mut Encoder)) {
        if let Some(&n) = self.shared.get(&address) {
            self.buf.push(0);
            self.uint(u128::from(n));
            return;
        }
        let n = self.shared.len() as u32;
        self.shared.insert(address, n);
        self.buf.push(1);
        write(self);
    }

    pub fn new(file: FileId) -> Encoder {
        Encoder {
            buf: Vec::new(),
            file,
            base: 0,
            covered: None,
            files: None,
            shared: Default::default(),
            shared_strs: Default::default(),
            table: None,
            reuse: None,
        }
    }

    /// An encoder whose `Rc<str>` values go to a table, for a reader that leaves parts of the value encoded. What it
    /// writes is finished by [`Encoder::finish_table`] and read by [`Decoder::with_table`].
    pub fn with_table(file: FileId) -> Encoder {
        Encoder { table: Some(StrTable::default()), ..Encoder::new(file) }
    }

    /// The table of strings, followed by what was written.
    pub fn finish_table(mut self) -> Vec<u8> {
        let table = self.table.take().unwrap_or_default();
        let mut whole = Encoder::new(self.file);
        whole.list(table.strs.len(), |e, i| e.buf.extend_from_slice(table.strs[i].as_bytes()));
        whole.buf.extend_from_slice(&self.buf);
        whole.buf
    }

    /// Writes a part that is read without what comes before it: what it shares with other parts is written again.
    pub fn apart(&mut self, write: impl FnOnce(&mut Encoder)) -> Vec<u8> {
        let outer = self.begin_apart();
        write(self);
        self.end_apart(outer)
    }

    /// An encoder that goes on with the table `context` reads, so parts written with that table can be written again
    /// as the bytes they are.
    pub fn with_table_of(file: FileId, context: &Context) -> Encoder {
        let mut table = StrTable::default();
        if let Some(read) = &context.table {
            for i in 0..read.strs.len() {
                // Every string is written, also one that does not decode, so the numbers stay what they were.
                table.number(&String::from_utf8_lossy(read.strs.get(i)));
            }
        }
        let reuse = context.table.as_ref().map(|_| context.clone());
        Encoder { table: Some(table), reuse, ..Encoder::new(file) }
    }

    /// Whether a part written with `source` can be copied into this encoder as it is: its strings keep their numbers
    /// in this encoder's table, its spans keep their file and base, and every file it names keeps its index.
    pub fn can_copy(&self, source: &Context) -> bool {
        let Some(seed) = &self.reuse else { return false };
        let (Some(a), Some(b)) = (&seed.table, &source.table) else { return false };
        if !std::rc::Rc::ptr_eq(a, b) || self.file != source.file || self.base != source.base {
            return false;
        }
        match &self.files {
            Some(files) => {
                source.files.iter().enumerate().all(|(i, file)| files.get(&file.0).copied() == Some(i as u32))
            }
            None => source.files.is_empty(),
        }
    }

    /// Writes a part whose spans in the file of `anchor` are relative to where `anchor` starts. Gives its bytes and
    /// what its spans cover: one span per file, the one of the anchor's file first.
    pub fn anchored(&mut self, anchor: Span, write: impl FnOnce(&mut Encoder)) -> (Vec<u8>, Vec<Span>) {
        let (file, base) =
            (std::mem::replace(&mut self.file, anchor.file), std::mem::replace(&mut self.base, anchor.lo));
        let outer = self.covered.replace(vec![anchor]);
        let bytes = self.apart(write);
        (self.file, self.base) = (file, base);
        let covered = std::mem::replace(&mut self.covered, outer).unwrap_or_default();
        (bytes, covered)
    }

    /// Starts a part, as [`Encoder::apart`] does; [`Encoder::end_apart`] takes what this gives.
    pub fn begin_apart(&mut self) -> Outer {
        Outer {
            buf: std::mem::take(&mut self.buf),
            shared: std::mem::take(&mut self.shared),
            shared_strs: std::mem::take(&mut self.shared_strs),
        }
    }

    /// Finishes the part [`Encoder::begin_apart`] started, and gives its bytes.
    pub fn end_apart(&mut self, outer: Outer) -> Vec<u8> {
        self.shared = outer.shared;
        self.shared_strs = outer.shared_strs;
        std::mem::replace(&mut self.buf, outer.buf)
    }

    /// Writes `len` parts that can each be read alone: their number, the offset where each ends (four bytes, so the
    /// reader finds one without reading the others), and the parts.
    pub fn list(&mut self, len: usize, mut write: impl FnMut(&mut Encoder, usize)) {
        let mut ends = Vec::with_capacity(4 * len);
        let bytes = self.apart(|e| {
            for i in 0..len {
                let part = e.apart(|e| write(e, i));
                e.buf.extend_from_slice(&part);
                ends.extend_from_slice(&u32::try_from(e.buf.len()).expect("a list is under 4 GiB").to_le_bytes());
            }
        });
        self.uint(len as u128);
        self.buf.extend_from_slice(&ends);
        self.bytes(&bytes);
    }

    pub fn uint(&mut self, mut v: u128) {
        loop {
            let byte = (v & 0x7f) as u8;
            v >>= 7;
            if v == 0 {
                self.buf.push(byte);
                return;
            }
            self.buf.push(byte | 0x80);
        }
    }

    pub fn bytes(&mut self, bytes: &[u8]) {
        self.uint(bytes.len() as u128);
        self.buf.extend_from_slice(bytes);
    }

    /// A key that orders the entries of a hash map by what they are, so the same map is always the same bytes.
    fn sort_key<T: Encode + ?Sized>(&mut self, key: &T) -> Vec<u8> {
        let mut alone = Encoder::new(self.file);
        alone.files = self.files.take();
        key.encode(&mut alone);
        self.files = alone.files;
        alone.buf
    }

    /// Encodes `value` into a fresh buffer.
    pub fn encode<T: Encode + ?Sized>(file: FileId, value: &T) -> Vec<u8> {
        let mut e = Encoder::new(file);
        value.encode(&mut e);
        e.buf
    }
}

/// Reads values from a byte buffer.
pub struct Decoder<'a> {
    data: &'a [u8],
    pos: usize,
    /// The file id the decoded spans take.
    pub file: FileId,
    /// What the offsets of the spans in [`Decoder::file`] are relative to ([`Encoder::anchored`]).
    base: u32,
    /// The same bytes as `data` when they live for the whole run (a library compiled into the compiler): then a
    /// function body is left encoded and decoded on first use (CL8).
    lazy: Option<&'static [u8]>,
    /// The files an index written by an encoder with [`Encoder::files`] stands for.
    pub files: std::rc::Rc<[FileId]>,
    /// The shared values read so far, in the order they were written.
    shared: Vec<std::rc::Rc<dyn std::any::Any>>,
    shared_strs: Vec<std::rc::Rc<str>>,
    /// The table an encoder with one wrote ([`Encoder::with_table`]).
    table: Option<std::rc::Rc<Table>>,
}

/// What every part of a value read with a table shares.
struct Table {
    strs: Parts,
    made: std::cell::RefCell<Vec<Option<std::rc::Rc<str>>>>,
    made_arc: std::cell::RefCell<Vec<Option<std::sync::Arc<str>>>>,
    leaked: Leaked,
}

/// The values that are kept for the whole run, by the address they were read from: reading the same bytes again finds
/// the same value, so a process that reads a library many times keeps one of each.
pub type Leaked = std::rc::Rc<std::cell::RefCell<std::collections::HashMap<usize, &'static dyn std::any::Any>>>;

/// A list written by [`Encoder::list`]: each part is found by its index.
#[derive(Clone, Copy)]
pub struct Parts {
    ends: &'static [u8],
    bytes: &'static [u8],
}

impl Parts {
    pub fn len(&self) -> usize {
        self.ends.len() / 4
    }

    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    fn end(&self, index: usize) -> usize {
        let at = 4 * index;
        u32::from_le_bytes(self.ends[at..at + 4].try_into().expect("four bytes")) as usize
    }

    /// The bytes of part `index`.
    pub fn get(&self, index: usize) -> &'static [u8] {
        let start = if index == 0 { 0 } else { self.end(index - 1) };
        &self.bytes[start..self.end(index)]
    }
}

/// What a part left encoded needs to be read later.
#[derive(Clone)]
pub struct Context {
    file: FileId,
    base: u32,
    files: std::rc::Rc<[FileId]>,
    table: Option<std::rc::Rc<Table>>,
}

/// The entries of an encoded [`carrot_tir::LazyVec`], kept so an entry that was never made can be written back as
/// the bytes it was read from.
#[derive(Clone)]
pub struct EncodedParts {
    parts: Parts,
    context: Context,
}

impl EncodedParts {
    pub fn new(parts: Parts, context: Context) -> Self {
        EncodedParts { parts, context }
    }

    pub fn len(&self) -> usize {
        self.parts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    pub fn get(&self, index: usize) -> Option<&'static [u8]> {
        (index < self.parts.len()).then(|| self.parts.get(index))
    }

    pub fn context(&self) -> &Context {
        &self.context
    }
}

/// The bytes of an encoded [`carrot_tir::Lazy`], kept so a value that was never made can be written back as it was.
#[derive(Clone)]
pub struct EncodedValue {
    bytes: &'static [u8],
    context: Context,
}

impl EncodedValue {
    pub fn new(bytes: &'static [u8], context: Context) -> Self {
        EncodedValue { bytes, context }
    }

    pub fn bytes(&self) -> &'static [u8] {
        self.bytes
    }

    pub fn context(&self) -> &Context {
        &self.context
    }
}

impl Context {
    /// The context of a part written by [`Encoder::anchored`], whose anchor is now at `lo` in `file`.
    pub fn anchored(&self, file: FileId, lo: u32) -> Context {
        Context { file, base: lo, ..self.clone() }
    }

    /// Reads the value that fills `bytes`, or says why they are not one.
    pub fn try_read<T>(
        &self,
        bytes: &'static [u8],
        read: impl FnOnce(&mut Decoder<'static>) -> DResult<T>,
    ) -> DResult<T> {
        let mut d = Decoder::new_lazy(bytes, self.file);
        d.base = self.base;
        d.files = self.files.clone();
        d.table = self.table.clone();
        let value = read(&mut d)?;
        if d.at_end() { Ok(value) } else { Err(Error::Malformed("trailing bytes after a value")) }
    }

    /// Reads the value that fills `bytes`. The checksum of the library was verified when it was opened, so bytes that
    /// do not decode are a bug in the codec.
    pub fn read<T>(&self, bytes: &'static [u8], read: impl FnOnce(&mut Decoder<'static>) -> DResult<T>) -> T {
        self.try_read(bytes, read).expect("a part of a library decodes")
    }

    /// The value that fills `bytes`, kept for the whole run and found again by the next read of the same bytes.
    pub fn leak<T: Decode + 'static>(&self, bytes: &'static [u8]) -> &'static T {
        let address = bytes.as_ptr() as usize;
        let leaked = self.table.as_ref().map(|t| t.leaked.clone());
        if let Some(found) = leaked.as_ref().and_then(|l| l.borrow().get(&address).copied()) {
            return found.downcast_ref().expect("the bytes at one address are one value");
        }
        let value: &'static T = Box::leak(Box::new(self.read(bytes, T::decode)));
        if let Some(leaked) = leaked {
            leaked.borrow_mut().insert(address, value);
        }
        value
    }
}

/// The result of a read.
pub type DResult<T> = Result<T, Error>;

impl<'a> Decoder<'a> {
    /// Reads what [`Encoder::shared_once`] wrote: a value `read` reads, or a clone of one read before.
    fn shared_once<V: Clone + 'static>(&mut self, read: impl FnOnce(&mut Self) -> DResult<V>) -> DResult<V> {
        match self.tag()? {
            0 => {
                let n = usize::decode(self)?;
                let shared = self.shared.get(n).ok_or(Error::Malformed("a shared value's number is out of range"))?;
                shared.downcast_ref::<V>().cloned().ok_or(Error::Malformed("a shared value has another type"))
            }
            1 => {
                // The number is taken before the value is read, as the writer took it.
                let n = self.shared.len();
                self.shared.push(std::rc::Rc::new(()));
                let value = read(self)?;
                self.shared[n] = std::rc::Rc::new(value.clone());
                Ok(value)
            }
            _ => Err(Error::Malformed("a shared value's mark is neither 0 nor 1")),
        }
    }

    pub fn new(data: &'a [u8], file: FileId) -> Decoder<'a> {
        Decoder {
            data,
            pos: 0,
            file,
            base: 0,
            lazy: None,
            files: std::rc::Rc::from([]),
            shared: Vec::new(),
            shared_strs: Vec::new(),
            table: None,
        }
    }

    /// A decoder of what [`Encoder::finish_table`] gave. `leaked` is the same for every read of the same bytes with
    /// the same `files`.
    pub fn with_table(
        data: &'static [u8],
        file: FileId,
        files: std::rc::Rc<[FileId]>,
        leaked: Leaked,
    ) -> DResult<Decoder<'static>> {
        let mut d = Decoder::new_lazy(data, file);
        d.files = files;
        let strs = d.parts()?;
        let made = std::cell::RefCell::new(vec![None; strs.len()]);
        let made_arc = std::cell::RefCell::new(vec![None; strs.len()]);
        d.table = Some(std::rc::Rc::new(Table { strs, made, made_arc, leaked }));
        Ok(d)
    }

    /// What reading a part later needs.
    pub fn context(&self) -> Context {
        Context { file: self.file, base: self.base, files: self.files.clone(), table: self.table.clone() }
    }

    /// A list written by [`Encoder::list`], with its parts left encoded. Only a lazy decoder reads one.
    pub fn parts(&mut self) -> DResult<Parts> {
        let len = self.count()?;
        let size = len.checked_mul(4).filter(|&size| size <= self.data.len() - self.pos);
        let size = size.ok_or(Error::Malformed("a list ends early"))?;
        let ends = &self.data[self.pos..self.pos + size];
        self.pos += size;
        let bytes = self.bytes()?;
        let lazy = |bytes: &[u8]| self.lazy_slice(bytes).ok_or(Error::Malformed("a list needs bytes that stay"));
        let parts = Parts { ends: lazy(ends)?, bytes: lazy(bytes)? };
        let mut last = 0;
        for i in 0..parts.len() {
            let end = parts.end(i);
            if end < last || end > parts.bytes.len() {
                return Err(Error::Malformed("the parts of a list are out of order"));
            }
            last = end;
        }
        Ok(parts)
    }

    /// A list written by [`Encoder::list`], every part of it read now.
    pub fn read_list<T>(&mut self, read: impl Fn(&mut Decoder) -> DResult<T>) -> DResult<Vec<T>> {
        let len = self.count()?;
        let ends: Vec<usize> =
            (0..len).map(|_| self.fixed::<4>().map(|end| u32::from_le_bytes(end) as usize)).collect::<DResult<_>>()?;
        let bytes = self.bytes()?;
        let mut start = 0;
        let mut items = Vec::with_capacity(len);
        for end in ends {
            let part = bytes.get(start..end).ok_or(Error::Malformed("the parts of a list are out of order"))?;
            items.push(self.inner(part, &read)?);
            start = end;
        }
        if start == bytes.len() { Ok(items) } else { Err(Error::Malformed("trailing bytes after a list")) }
    }

    /// Reads a value that fills `bytes`, part of this decoder's, and shares nothing with what surrounds it but the
    /// files and the table.
    pub fn inner<T>(&self, bytes: &'a [u8], read: impl FnOnce(&mut Decoder) -> DResult<T>) -> DResult<T> {
        let mut d = match self.lazy_slice(bytes) {
            Some(bytes) => Decoder::new_lazy(bytes, self.file),
            None => Decoder::new(bytes, self.file),
        };
        d.base = self.base;
        d.files = self.files.clone();
        d.table = self.table.clone();
        let value = read(&mut d)?;
        if d.at_end() { Ok(value) } else { Err(Error::Malformed("trailing bytes after a value")) }
    }

    /// A value that lives for the whole run, written as a byte string of its own. With a table, the value read from
    /// these bytes before is found again.
    fn leak<T: 'static>(&mut self, read: impl FnOnce(&mut Decoder) -> DResult<T>) -> DResult<&'static T> {
        let bytes = self.bytes()?;
        let address = bytes.as_ptr() as usize;
        let leaked = self.table.as_ref().map(|t| t.leaked.clone());
        if let Some(found) = leaked.as_ref().and_then(|l| l.borrow().get(&address).copied()) {
            return found.downcast_ref::<T>().ok_or(Error::Malformed("a kept value has another type"));
        }
        let value: &'static T = Box::leak(Box::new(self.inner(bytes, read)?));
        if let Some(leaked) = leaked {
            leaked.borrow_mut().insert(address, value);
        }
        Ok(value)
    }

    /// A decoder over bytes that live for the whole run, so a part of the value may be left encoded and read on
    /// first use ([`Decoder::lazy_slice`]).
    pub fn new_lazy(data: &'static [u8], file: FileId) -> Decoder<'static> {
        Decoder {
            data,
            pos: 0,
            file,
            base: 0,
            lazy: Some(data),
            files: std::rc::Rc::from([]),
            shared: Vec::new(),
            shared_strs: Vec::new(),
            table: None,
        }
    }

    /// Decodes one `T` that must fill `data` exactly, leaving function bodies encoded until they are read.
    pub fn decode_lazy<T: Decode>(data: &'static [u8], file: FileId) -> DResult<T> {
        let mut d = Decoder {
            data,
            pos: 0,
            file,
            base: 0,
            lazy: Some(data),
            files: std::rc::Rc::from([]),
            shared: Vec::new(),
            shared_strs: Vec::new(),
            table: None,
        };
        let value = T::decode(&mut d)?;
        if d.pos != data.len() {
            return Err(Error::Malformed("trailing bytes after a value"));
        }
        Ok(value)
    }

    /// The `'static` copy of the bytes just read, when the decoder is lazy.
    pub fn lazy_slice(&self, bytes: &[u8]) -> Option<&'static [u8]> {
        let base = self.lazy?;
        let start = bytes.as_ptr() as usize - self.data.as_ptr() as usize;
        Some(&base[start..start + bytes.len()])
    }

    /// Decodes one `T` that must fill `data` exactly.
    pub fn decode<T: Decode>(data: &'a [u8], file: FileId) -> DResult<T> {
        let mut d = Decoder::new(data, file);
        let value = T::decode(&mut d)?;
        if d.pos != data.len() {
            return Err(Error::Malformed("trailing bytes after a value"));
        }
        Ok(value)
    }

    /// A number below 128 is its one byte, and most numbers are.
    #[inline]
    pub fn uint(&mut self) -> DResult<u128> {
        match self.data.get(self.pos) {
            Some(&byte) if byte < 0x80 => {
                self.pos += 1;
                Ok(u128::from(byte))
            }
            _ => self.long_uint(),
        }
    }

    fn long_uint(&mut self) -> DResult<u128> {
        let mut value: u128 = 0;
        let mut shift = 0u32;
        loop {
            let &byte = self.data.get(self.pos).ok_or(Error::Malformed("a value ends early"))?;
            self.pos += 1;
            if shift >= 128 || (shift == 126 && byte > 0x03) {
                return Err(Error::Malformed("a number is too long"));
            }
            value |= u128::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
            shift += 7;
        }
    }

    /// A number that must fit in `u64`.
    #[inline]
    pub fn u64(&mut self) -> DResult<u64> {
        let mut value = 0;
        for (i, &byte) in self.data[self.pos..].iter().take(9).enumerate() {
            value |= u64::from(byte & 0x7f) << (7 * i);
            if byte < 0x80 {
                self.pos += i + 1;
                return Ok(value);
            }
        }
        u64::try_from(self.long_uint()?).map_err(|_| Error::Malformed("a number is out of range"))
    }

    pub fn bytes(&mut self) -> DResult<&'a [u8]> {
        let len = usize::try_from(self.u64()?).map_err(|_| Error::Malformed("a length is out of range"))?;
        let end = self.pos.checked_add(len).filter(|&end| end <= self.data.len());
        let end = end.ok_or(Error::Malformed("a byte string ends early"))?;
        let bytes = &self.data[self.pos..end];
        self.pos = end;
        Ok(bytes)
    }

    /// A count of elements to follow: each takes at least one byte, so a count larger than what is left is damage,
    /// and is rejected before anything is allocated for it.
    pub fn count(&mut self) -> DResult<usize> {
        let n = self.u64()?;
        if n > (self.data.len() - self.pos) as u64 {
            return Err(Error::Malformed("a count is larger than the data"));
        }
        Ok(n as usize)
    }

    /// An enum tag.
    pub fn tag(&mut self) -> DResult<u64> {
        self.u64()
    }

    /// `N` raw bytes.
    pub fn fixed<const N: usize>(&mut self) -> DResult<[u8; N]> {
        let end = self.pos.checked_add(N).filter(|&end| end <= self.data.len());
        let end = end.ok_or(Error::Malformed("a value ends early"))?;
        let bytes: [u8; N] = self.data[self.pos..end].try_into().expect("N bytes");
        self.pos = end;
        Ok(bytes)
    }

    /// Skips `len` raw bytes.
    fn fixed_run(&mut self, len: usize) -> DResult<()> {
        if len > self.data.len() - self.pos {
            return Err(Error::Malformed("a value ends early"));
        }
        self.pos += len;
        Ok(())
    }

    /// Reads a part an encoder wrote with [`Encoder::apart`], at its place.
    fn apart<T>(&mut self, read: impl FnOnce(&mut Decoder) -> DResult<T>) -> DResult<T> {
        let (shared, shared_strs) = (std::mem::take(&mut self.shared), std::mem::take(&mut self.shared_strs));
        let value = read(self);
        (self.shared, self.shared_strs) = (shared, shared_strs);
        value
    }

    /// Whether every byte has been read.
    pub fn at_end(&self) -> bool {
        self.pos == self.data.len()
    }
}

/// A value that can be written.
pub trait Encode {
    fn encode(&self, e: &mut Encoder);
}

/// A value that can be read back.
pub trait Decode: Sized {
    fn decode(d: &mut Decoder) -> DResult<Self>;
}

macro_rules! codec_uint {
    ($($t:ty),*) => {$(
        impl Encode for $t {
            fn encode(&self, e: &mut Encoder) {
                e.uint(*self as u128);
            }
        }
        impl Decode for $t {
            fn decode(d: &mut Decoder) -> DResult<Self> {
                <$t>::try_from(d.u64()?).map_err(|_| Error::Malformed("a number is out of range"))
            }
        }
    )*};
}

codec_uint!(u8, u16, u32, u64, usize);

impl Encode for u128 {
    fn encode(&self, e: &mut Encoder) {
        e.uint(*self);
    }
}

impl Decode for u128 {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        d.uint()
    }
}

impl Encode for i64 {
    fn encode(&self, e: &mut Encoder) {
        // Zigzag, so a small negative number is short too.
        e.uint((((*self) << 1) ^ ((*self) >> 63)) as u64 as u128);
    }
}

impl Decode for i64 {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        let v = d.u64()?;
        Ok(((v >> 1) as i64) ^ -((v & 1) as i64))
    }
}

impl Encode for bool {
    fn encode(&self, e: &mut Encoder) {
        e.buf.push(u8::from(*self));
    }
}

impl Decode for bool {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        match d.uint()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Error::Malformed("a bool is neither 0 nor 1")),
        }
    }
}

impl Encode for char {
    fn encode(&self, e: &mut Encoder) {
        e.uint(u128::from(u32::from(*self)));
    }
}

impl Decode for char {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        let v = u32::decode(d)?;
        char::from_u32(v).ok_or(Error::Malformed("a char is not a Unicode scalar value"))
    }
}

impl Encode for str {
    fn encode(&self, e: &mut Encoder) {
        e.bytes(self.as_bytes());
    }
}

impl Encode for String {
    fn encode(&self, e: &mut Encoder) {
        e.bytes(self.as_bytes());
    }
}

impl Decode for String {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        let bytes = d.bytes()?;
        std::str::from_utf8(bytes).map(str::to_string).map_err(|_| Error::Malformed("a string is not UTF-8"))
    }
}

impl<T: Encode> Encode for Option<T> {
    fn encode(&self, e: &mut Encoder) {
        match self {
            None => e.buf.push(0),
            Some(v) => {
                e.buf.push(1);
                v.encode(e);
            }
        }
    }
}

impl<T: Decode> Decode for Option<T> {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        match d.tag()? {
            0 => Ok(None),
            1 => Ok(Some(T::decode(d)?)),
            _ => Err(Error::Malformed("an option tag is neither 0 nor 1")),
        }
    }
}

impl<T: Encode> Encode for Vec<T> {
    fn encode(&self, e: &mut Encoder) {
        e.uint(self.len() as u128);
        for v in self {
            v.encode(e);
        }
    }
}

impl<T: Decode> Decode for Vec<T> {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        let n = d.count()?;
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            out.push(T::decode(d)?);
        }
        Ok(out)
    }
}

impl<T: Encode> Encode for Box<T> {
    fn encode(&self, e: &mut Encoder) {
        (**self).encode(e);
    }
}

impl<T: Decode> Decode for Box<T> {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        Ok(Box::new(T::decode(d)?))
    }
}

impl<A: Encode, B: Encode> Encode for (A, B) {
    fn encode(&self, e: &mut Encoder) {
        self.0.encode(e);
        self.1.encode(e);
    }
}

impl<A: Decode, B: Decode> Decode for (A, B) {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        let a = A::decode(d)?;
        Ok((a, B::decode(d)?))
    }
}

macro_rules! codec_int {
    ($($t:ty),*) => {$(
        impl Encode for $t {
            fn encode(&self, e: &mut Encoder) {
                (*self as i64).encode(e);
            }
        }
        impl Decode for $t {
            fn decode(d: &mut Decoder) -> DResult<Self> {
                <$t>::try_from(i64::decode(d)?).map_err(|_| Error::Malformed("a number is out of range"))
            }
        }
    )*};
}

codec_int!(i8, i16, i32, isize);

/// A value that stands for a `str` const argument is followed by its text, which the process that reads it may not have
/// seen ([`carrot_tir::str_const`]).
impl Encode for i128 {
    fn encode(&self, e: &mut Encoder) {
        e.uint(((*self << 1) ^ (*self >> 127)) as u128);
        if carrot_tir::is_str_const(*self) {
            carrot_tir::const_str(*self).map(str::to_string).encode(e);
        }
    }
}

impl Decode for i128 {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        let v = d.uint()?;
        let value = ((v >> 1) as i128) ^ -((v & 1) as i128);
        if carrot_tir::is_str_const(value)
            && let Some(text) = Option::<String>::decode(d)?
            && carrot_tir::str_const(&text) != value
        {
            return Err(Error::Malformed("a `str` const argument is not the value of its text"));
        }
        Ok(value)
    }
}

/// A float is its bits, so every value (NaN payloads and signed zeros included) comes back exactly.
impl Encode for f64 {
    fn encode(&self, e: &mut Encoder) {
        e.buf.extend_from_slice(&self.to_bits().to_le_bytes());
    }
}

impl Decode for f64 {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        Ok(f64::from_bits(u64::from_le_bytes(d.fixed::<8>()?)))
    }
}

impl Encode for f32 {
    fn encode(&self, e: &mut Encoder) {
        e.buf.extend_from_slice(&self.to_bits().to_le_bytes());
    }
}

impl Decode for f32 {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        Ok(f32::from_bits(u32::from_le_bytes(d.fixed::<4>()?)))
    }
}

impl Encode for () {
    fn encode(&self, _: &mut Encoder) {}
}

impl Decode for () {
    fn decode(_: &mut Decoder) -> DResult<Self> {
        Ok(())
    }
}

impl<T: Encode + ?Sized> Encode for &T {
    fn encode(&self, e: &mut Encoder) {
        let part = e.apart(|e| (**self).encode(e));
        e.bytes(&part);
    }
}

/// A reference that lives for the whole run is decoded into a value of its own, which is leaked to give it that
/// lifetime ([`Leaked`]).
impl<T: Decode + 'static> Decode for &'static T {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        d.leak(T::decode)
    }
}

/// The entries of a table that is read entry by entry.
impl<T: Encode> Encode for carrot_tir::LazyVec<'_, T> {
    fn encode(&self, e: &mut Encoder) {
        let origin = self.origin().and_then(|origin| origin.downcast_ref::<EncodedParts>());
        let copy = origin.filter(|source| e.can_copy(source.context()));
        e.list(self.len(), |e, i| {
            if !self.is_made(i)
                && let Some(source) = copy
                && let Some(bytes) = source.get(i)
            {
                e.buf.extend_from_slice(bytes);
            } else {
                self[i].encode(e);
            }
        });
    }
}

impl<T: Decode> Decode for carrot_tir::LazyVec<'_, T> {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        if d.lazy.is_none() {
            // The bytes may go away, so every entry is read now.
            let len = d.count()?;
            d.fixed_run(4 * len)?;
            let bytes = d.bytes()?;
            let mut inner = Decoder::new(bytes, d.file);
            inner.base = d.base;
            inner.files = d.files.clone();
            inner.table = d.table.clone();
            return (0..len).map(|_| inner.apart(T::decode)).collect::<DResult<Vec<T>>>().map(Into::into);
        }
        let parts = d.parts()?;
        let context = d.context();
        let origin = std::rc::Rc::new(EncodedParts::new(parts, context.clone()));
        let read = context;
        Ok(carrot_tir::LazyVec::new(parts.len(), std::rc::Rc::new(move |i| read.read(parts.get(i), T::decode)))
            .with_origin(origin))
    }
}

impl<K: Encode + std::hash::Hash + Eq, V: Encode> Encode for carrot_tir::LazyMap<K, V> {
    fn encode(&self, e: &mut Encoder) {
        let (hashes, entries) = self.parts();
        entries.encode(e);
        for hash in hashes {
            e.buf.extend_from_slice(&hash.to_le_bytes());
        }
    }
}

impl<K: Decode + std::hash::Hash + Eq, V: Decode> Decode for carrot_tir::LazyMap<K, V> {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        let entries = carrot_tir::LazyVec::<(K, V)>::decode(d)?;
        let hashes = (0..entries.len()).map(|_| d.fixed().map(u64::from_le_bytes)).collect::<DResult<Vec<u64>>>()?;
        Ok(carrot_tir::LazyMap::new(hashes.into_iter(), entries))
    }
}

impl<T: Encode> Encode for carrot_tir::Lazy<T> {
    fn encode(&self, e: &mut Encoder) {
        if !self.is_made()
            && let Some(source) = self.origin().and_then(|origin| origin.downcast_ref::<EncodedValue>())
            && e.can_copy(source.context())
        {
            e.bytes(source.bytes());
            return;
        }
        let bytes = e.apart(|e| T::encode(self, e));
        e.bytes(&bytes);
    }
}

impl<T: Decode + 'static> Decode for carrot_tir::Lazy<T> {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        if d.lazy.is_none() {
            // The bytes may go away, so the value is read now.
            let len = d.count()?;
            let end = d.pos + len;
            let value = d.apart(T::decode)?;
            return if d.pos == end { Ok(value.into()) } else { Err(Error::Malformed("a part has another length")) };
        }
        let bytes = d.bytes()?;
        let bytes = d.lazy_slice(bytes).ok_or(Error::Malformed("a part needs bytes that stay"))?;
        let context = d.context();
        let origin = std::rc::Rc::new(EncodedValue::new(bytes, context.clone()));
        Ok(carrot_tir::Lazy::new(std::rc::Rc::new(move || context.read(bytes, T::decode))).with_origin(origin))
    }
}

/// An `Rc` is written once and referred to by number after that: tag 0 and the number of a value already written,
/// or tag 1 and the value.
impl<T: Encode + std::any::Any> Encode for std::rc::Rc<T> {
    fn encode(&self, e: &mut Encoder) {
        let address = std::rc::Rc::as_ptr(self) as *const () as usize;
        if let Some(&n) = e.shared.get(&address) {
            e.buf.push(0);
            e.uint(u128::from(n));
            return;
        }
        let n = e.shared.len() as u32;
        e.shared.insert(address, n);
        e.buf.push(1);
        (**self).encode(e);
    }
}

impl<T: Decode + std::any::Any> Decode for std::rc::Rc<T> {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        match d.tag()? {
            0 => {
                let n = usize::decode(d)?;
                let shared =
                    d.shared.get(n).cloned().ok_or(Error::Malformed("a shared value's number is out of range"))?;
                shared.downcast::<T>().map_err(|_| Error::Malformed("a shared value has another type"))
            }
            1 => {
                // The number is taken before the value is read, as the writer took it.
                let n = d.shared.len();
                d.shared.push(std::rc::Rc::new(()));
                let value = std::rc::Rc::new(T::decode(d)?);
                d.shared[n] = value.clone();
                Ok(value)
            }
            _ => Err(Error::Malformed("a shared value's mark is neither 0 nor 1")),
        }
    }
}

impl Encode for std::rc::Rc<str> {
    fn encode(&self, e: &mut Encoder) {
        if let Some(table) = &mut e.table {
            let n = table.number(self);
            e.uint(u128::from(n));
            return;
        }
        let address = std::rc::Rc::as_ptr(self) as *const u8 as usize;
        if let Some(&n) = e.shared_strs.get(&address) {
            e.buf.push(0);
            e.uint(u128::from(n));
            return;
        }
        let n = e.shared_strs.len() as u32;
        e.shared_strs.insert(address, n);
        e.buf.push(1);
        (**self).encode(e);
    }
}

impl Decode for std::rc::Rc<str> {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        if let Some(table) = d.table.clone() {
            let n = usize::decode(d)?;
            let mut made = table.made.borrow_mut();
            let slot = made.get_mut(n).ok_or(Error::Malformed("a string's number is out of range"))?;
            if slot.is_none() {
                let text = std::str::from_utf8(table.strs.get(n));
                *slot = Some(std::rc::Rc::from(text.map_err(|_| Error::Malformed("a string is not UTF-8"))?));
            }
            return Ok(slot.clone().expect("just made"));
        }
        match d.tag()? {
            0 => {
                let n = usize::decode(d)?;
                d.shared_strs.get(n).cloned().ok_or(Error::Malformed("a shared string's number is out of range"))
            }
            1 => {
                let value: std::rc::Rc<str> = std::rc::Rc::from(String::decode(d)?);
                d.shared_strs.push(value.clone());
                Ok(value)
            }
            _ => Err(Error::Malformed("a shared string's mark is neither 0 nor 1")),
        }
    }
}

/// An `Arc` is shared as an `Rc` is: written once, then referred to by its number, in the same numbering.
impl<T: Encode + std::any::Any> Encode for std::sync::Arc<T> {
    fn encode(&self, e: &mut Encoder) {
        e.shared_once(std::sync::Arc::as_ptr(self) as *const () as usize, |e| (**self).encode(e));
    }
}

impl<T: Decode + std::any::Any> Decode for std::sync::Arc<T> {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        d.shared_once(|d| Ok(std::sync::Arc::new(T::decode(d)?)))
    }
}

/// An `Arc<str>` is written as an `Rc<str>` is: by its number in the table when there is one, or else written once and
/// referred to by its number after that.
impl Encode for std::sync::Arc<str> {
    fn encode(&self, e: &mut Encoder) {
        if let Some(table) = &mut e.table {
            let n = table.number(self);
            e.uint(u128::from(n));
            return;
        }
        e.shared_once(std::sync::Arc::as_ptr(self) as *const u8 as usize, |e| (**self).encode(e));
    }
}

impl Decode for std::sync::Arc<str> {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        if let Some(table) = d.table.clone() {
            let n = usize::decode(d)?;
            let mut made = table.made_arc.borrow_mut();
            let slot = made.get_mut(n).ok_or(Error::Malformed("a string's number is out of range"))?;
            if slot.is_none() {
                let text = std::str::from_utf8(table.strs.get(n));
                *slot = Some(std::sync::Arc::from(text.map_err(|_| Error::Malformed("a string is not UTF-8"))?));
            }
            return Ok(slot.clone().expect("just made"));
        }
        d.shared_once(|d| Ok(std::sync::Arc::from(String::decode(d)?)))
    }
}

impl Decode for Box<str> {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        Ok(String::decode(d)?.into_boxed_str())
    }
}

impl<T: Encode> Encode for std::cell::RefCell<T> {
    fn encode(&self, e: &mut Encoder) {
        self.borrow().encode(e);
    }
}

impl<T: Decode> Decode for std::cell::RefCell<T> {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        Ok(std::cell::RefCell::new(T::decode(d)?))
    }
}

impl<T: Encode + Copy> Encode for std::cell::Cell<T> {
    fn encode(&self, e: &mut Encoder) {
        self.get().encode(e);
    }
}

impl<T: Decode> Decode for std::cell::Cell<T> {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        Ok(std::cell::Cell::new(T::decode(d)?))
    }
}

impl<T: Encode> Encode for [T] {
    fn encode(&self, e: &mut Encoder) {
        e.uint(self.len() as u128);
        for v in self {
            v.encode(e);
        }
    }
}

impl<T: Encode, const N: usize> Encode for [T; N] {
    fn encode(&self, e: &mut Encoder) {
        for v in self {
            v.encode(e);
        }
    }
}

impl<T: Decode, const N: usize> Decode for [T; N] {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        let mut items = Vec::with_capacity(N);
        for _ in 0..N {
            items.push(T::decode(d)?);
        }
        items.try_into().map_err(|_| Error::Malformed("an array has the wrong length"))
    }
}

impl<T: Encode> Encode for std::collections::VecDeque<T> {
    fn encode(&self, e: &mut Encoder) {
        e.uint(self.len() as u128);
        for v in self {
            v.encode(e);
        }
    }
}

impl<T: Decode> Decode for std::collections::VecDeque<T> {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        Ok(Vec::<T>::decode(d)?.into())
    }
}

impl<K: Encode, V: Encode, S> Encode for std::collections::HashMap<K, V, S> {
    fn encode(&self, e: &mut Encoder) {
        e.uint(self.len() as u128);
        let mut entries: Vec<(&K, &V)> = self.iter().collect();
        entries.sort_by_cached_key(|(k, _)| e.sort_key(*k));
        for (k, v) in entries {
            k.encode(e);
            v.encode(e);
        }
    }
}

impl<K: Decode + Eq + std::hash::Hash, V: Decode, S: std::hash::BuildHasher + Default> Decode
    for std::collections::HashMap<K, V, S>
{
    fn decode(d: &mut Decoder) -> DResult<Self> {
        let n = d.count()?;
        let mut map = std::collections::HashMap::with_capacity_and_hasher(n, S::default());
        for _ in 0..n {
            let k = K::decode(d)?;
            map.insert(k, V::decode(d)?);
        }
        Ok(map)
    }
}

impl<K: Encode, S> Encode for std::collections::HashSet<K, S> {
    fn encode(&self, e: &mut Encoder) {
        e.uint(self.len() as u128);
        let mut keys: Vec<&K> = self.iter().collect();
        keys.sort_by_cached_key(|k| e.sort_key(*k));
        for k in keys {
            k.encode(e);
        }
    }
}

impl<K: Decode + Eq + std::hash::Hash, S: std::hash::BuildHasher + Default> Decode for std::collections::HashSet<K, S> {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        let n = d.count()?;
        let mut set = std::collections::HashSet::with_capacity_and_hasher(n, S::default());
        for _ in 0..n {
            set.insert(K::decode(d)?);
        }
        Ok(set)
    }
}

impl<K: Encode, V: Encode> Encode for std::collections::BTreeMap<K, V> {
    fn encode(&self, e: &mut Encoder) {
        e.uint(self.len() as u128);
        for (k, v) in self {
            k.encode(e);
            v.encode(e);
        }
    }
}

impl<K: Decode + Ord, V: Decode> Decode for std::collections::BTreeMap<K, V> {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        let n = d.count()?;
        let mut map = std::collections::BTreeMap::new();
        for _ in 0..n {
            let k = K::decode(d)?;
            map.insert(k, V::decode(d)?);
        }
        Ok(map)
    }
}

impl<K: Encode> Encode for std::collections::BTreeSet<K> {
    fn encode(&self, e: &mut Encoder) {
        e.uint(self.len() as u128);
        for k in self {
            k.encode(e);
        }
    }
}

impl<K: Decode + Ord> Decode for std::collections::BTreeSet<K> {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        let n = d.count()?;
        let mut set = std::collections::BTreeSet::new();
        for _ in 0..n {
            set.insert(K::decode(d)?);
        }
        Ok(set)
    }
}

macro_rules! codec_tuple {
    ($($n:ident),*) => {
        impl<$($n: Encode),*> Encode for ($($n,)*) {
            #[allow(non_snake_case)]
            fn encode(&self, e: &mut Encoder) {
                let ($($n,)*) = self;
                $( $n.encode(e); )*
            }
        }
        impl<$($n: Decode),*> Decode for ($($n,)*) {
            fn decode(d: &mut Decoder) -> DResult<Self> {
                Ok(($( $n::decode(d)?, )*))
            }
        }
    };
}

codec_tuple!(A, B, C);
codec_tuple!(A, B, C, D);
codec_tuple!(A, B, C, D, E);
codec_tuple!(A, B, C, D, E, F);

/// A file id is written as it is, unless the encoder maps files ([`Encoder::files`]): then it is the file's index
/// in the encoder's list, which the decoder maps back to the file of the run that loads it.
impl Encode for FileId {
    fn encode(&self, e: &mut Encoder) {
        match e.files.as_ref().and_then(|files| files.get(&self.0)) {
            Some(&index) => {
                e.buf.push(1);
                e.uint(u128::from(index));
            }
            None => {
                e.buf.push(0);
                e.uint(u128::from(self.0));
            }
        }
    }
}

impl Decode for FileId {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        match d.tag()? {
            0 => Ok(FileId(u32::decode(d)?)),
            1 => {
                let index = usize::decode(d)?;
                d.files.get(index).copied().ok_or(Error::Malformed("a file index is out of range"))
            }
            _ => Err(Error::Malformed("a file mark is neither 0 nor 1")),
        }
    }
}

/// A span of the encoder's file is its two offsets; a span of another file (which a parser never makes) also
/// records the file.
impl Encode for Span {
    fn encode(&self, e: &mut Encoder) {
        if let Some(covered) = &mut e.covered {
            // Code the compiler makes has no place, which an empty span at the start of a file says. No edit moves it.
            if (self.lo, self.hi) == (0, 0) {
                e.buf.push(2);
                return self.file.encode(e);
            }
            match covered.iter_mut().find(|c| c.file == self.file) {
                Some(c) => *c = c.to(*self),
                None => covered.push(*self),
            }
        }
        if self.file == e.file {
            e.buf.push(0);
            self.lo.wrapping_sub(e.base).encode(e);
        } else {
            e.buf.push(1);
            self.file.encode(e);
            self.lo.encode(e);
        }
        (self.hi.wrapping_sub(self.lo)).encode(e);
    }
}

impl Decode for Span {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        let (file, base) = match d.tag()? {
            0 => (d.file, d.base),
            1 => (FileId::decode(d)?, 0),
            2 => return Ok(Span::new(FileId::decode(d)?, 0, 0)),
            _ => return Err(Error::Malformed("a span's file mark is not 0, 1, or 2")),
        };
        let lo = u32::decode(d)?.wrapping_add(base);
        let len = u32::decode(d)?;
        Ok(Span { file, lo, hi: lo.wrapping_add(len) })
    }
}

/// Writes [`Encode`] and [`Decode`] for a struct from its fields, in the order they are listed.
#[macro_export]
macro_rules! codec_struct {
    ($t:ident { $($f:ident),* $(,)? }) => {
        impl $crate::codec::Encode for $t {
            fn encode(&self, e: &mut $crate::codec::Encoder) {
                let _ = &e;
                $( $crate::codec::Encode::encode(&self.$f, e); )*
            }
        }
        impl $crate::codec::Decode for $t {
            fn decode(d: &mut $crate::codec::Decoder) -> $crate::codec::DResult<Self> {
                let _ = &d;
                Ok($t { $( $f: $crate::codec::Decode::decode(d)? ),* })
            }
        }
    };
}

/// Writes [`Encode`] and [`Decode`] for a tuple struct from its fields, which are given names for the impls.
#[macro_export]
macro_rules! codec_tuple_struct {
    ($t:ident ( $($f:ident),* $(,)? )) => {
        impl $crate::codec::Encode for $t {
            fn encode(&self, e: &mut $crate::codec::Encoder) {
                let $t($($f),*) = self;
                $( $crate::codec::Encode::encode($f, e); )*
            }
        }
        impl $crate::codec::Decode for $t {
            fn decode(d: &mut $crate::codec::Decoder) -> $crate::codec::DResult<Self> {
                Ok($t($( { let $f = $crate::codec::Decode::decode(d)?; $f } ),*))
            }
        }
    };
}

/// Writes [`Encode`] and [`Decode`] for a struct with no fields.
#[macro_export]
macro_rules! codec_unit_struct {
    ($t:ident) => {
        impl $crate::codec::Encode for $t {
            fn encode(&self, _: &mut $crate::codec::Encoder) {}
        }
        impl $crate::codec::Decode for $t {
            fn decode(_: &mut $crate::codec::Decoder) -> $crate::codec::DResult<Self> {
                Ok($t)
            }
        }
    };
}

/// Writes [`Encode`] and [`Decode`] for an enum: each variant with its tag, and its fields in order. A tuple
/// variant's fields are given names for the impls (`Call(callee, args)`).
#[macro_export]
macro_rules! codec_enum {
    ($t:ident { $( $tag:literal => $v:ident $( ( $($tf:ident),* ) )? $( { $($sf:ident),* } )? ),* $(,)? }) => {
        impl $crate::codec::Encode for $t {
            fn encode(&self, e: &mut $crate::codec::Encoder) {
                match self {
                    $( $t::$v $( ( $($tf),* ) )? $( { $($sf),* } )? => {
                        e.uint($tag);
                        $( $( $crate::codec::Encode::encode($tf, e); )* )?
                        $( $( $crate::codec::Encode::encode($sf, e); )* )?
                    } )*
                }
            }
        }
        impl $crate::codec::Decode for $t {
            fn decode(d: &mut $crate::codec::Decoder) -> $crate::codec::DResult<Self> {
                Ok(match d.tag()? {
                    $( $tag => $t::$v
                        $( ( $( { let $tf = $crate::codec::Decode::decode(d)?; $tf } ),* ) )?
                        $( { $( $sf: $crate::codec::Decode::decode(d)? ),* } )?, )*
                    _ => return Err($crate::format::Error::Malformed(concat!("an unknown variant of ", stringify!($t)))),
                })
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_round_trip_at_their_limits() {
        let mut e = Encoder::new(FileId(0));
        let values: [u128; 6] = [0, 1, 127, 128, u64::MAX as u128, u128::MAX];
        for v in values {
            e.uint(v);
        }
        for v in [0i64, -1, 1, i64::MIN, i64::MAX] {
            v.encode(&mut e);
        }
        let mut d = Decoder::new(&e.buf, FileId(0));
        for v in values {
            assert_eq!(d.uint().unwrap(), v);
        }
        for v in [0i64, -1, 1, i64::MIN, i64::MAX] {
            assert_eq!(i64::decode(&mut d).unwrap(), v);
        }
    }

    #[test]
    fn an_arc_is_written_once_and_read_back_shared() {
        use std::sync::Arc;
        let text: Arc<str> = Arc::from("a name that a library repeats");
        let list: Arc<Vec<u64>> = Arc::new(vec![1, 2, 3, 4, 5, 6, 7, 8]);
        let value = (vec![text.clone(); 50], vec![list.clone(); 50]);
        let bytes = Encoder::encode(FileId(0), &value);
        // Each is written once and referred to by a two-byte number after that, as an `Rc` is.
        assert!(bytes.len() < text.len() + list.len() + 4 * 100, "{} bytes", bytes.len());
        let (texts, lists): (Vec<Arc<str>>, Vec<Arc<Vec<u64>>>) = Decoder::decode(&bytes, FileId(0)).unwrap();
        assert_eq!((&*texts[49], &*lists[49]), (&*text, &*list));
        assert!(Arc::ptr_eq(&texts[0], &texts[49]) && Arc::ptr_eq(&lists[0], &lists[49]));
        // With a table, an `Arc<str>` is its number in the table, as an `Rc<str>` is.
        let mut e = Encoder::with_table(FileId(0));
        vec![text.clone(); 50].encode(&mut e);
        let bytes = e.finish_table();
        assert!(bytes.len() < text.len() + 2 * 50 + 8, "{} bytes", bytes.len());
    }

    #[test]
    fn a_span_takes_the_loading_file() {
        let span = Span { file: FileId(3), lo: 10, hi: 25 };
        let bytes = Encoder::encode(FileId(3), &span);
        assert_eq!(Decoder::decode::<Span>(&bytes, FileId(9)).unwrap(), Span { file: FileId(9), lo: 10, hi: 25 });
        // A span of another file keeps its file.
        let bytes = Encoder::encode(FileId(1), &span);
        assert_eq!(Decoder::decode::<Span>(&bytes, FileId(9)).unwrap(), span);
    }

    #[test]
    fn a_str_const_argument_carries_its_text() {
        let value = carrot_tir::str_const("balance");
        let bytes = Encoder::encode(FileId(0), &value);
        assert!(bytes.windows(7).any(|w| w == b"balance"));
        assert_eq!(Decoder::decode::<i128>(&bytes, FileId(0)).unwrap(), value);
        // An integer in the same range that stands for no text is only a number.
        let number = carrot_tir::STR_CONST + 5;
        let bytes = Encoder::encode(FileId(0), &number);
        assert_eq!(Decoder::decode::<i128>(&bytes, FileId(0)).unwrap(), number);
    }

    #[test]
    fn an_anchored_part_moves_with_its_anchor() {
        let span = |file, lo, hi| Span { file: FileId(file), lo, hi };
        let anchor = span(1, 100, 200);
        // The empty span at the start of a file is no place: it stays, and nothing is covered by it.
        let value = vec![span(1, 120, 130), span(1, 90, 95), span(4, 7, 9), span(4, 20, 21), span(1, 0, 0)];
        let mut e = Encoder::with_table(FileId(0));
        let (bytes, covered) = e.anchored(anchor, |e| value.encode(e));
        assert_eq!(covered, [span(1, 90, 200), span(4, 7, 21)]);
        e.bytes(&bytes);
        let whole: &'static [u8] = e.finish_table().leak();
        let mut d = Decoder::with_table(whole, FileId(0), std::rc::Rc::from([]), Leaked::default()).unwrap();
        let part = d.bytes().unwrap();
        let context = d.context();
        let moved: Vec<Span> = context.anchored(FileId(1), 150).try_read(part, Decode::decode).unwrap();
        assert_eq!(moved, [span(1, 170, 180), span(1, 140, 145), span(4, 7, 9), span(4, 20, 21), span(1, 0, 0)]);
        assert!(context.try_read(&part[..part.len() - 1], Vec::<Span>::decode).is_err());
    }

    #[test]
    fn damaged_input_is_an_error() {
        // A count far beyond the data, an overlong number, and a truncated string.
        assert!(Decoder::decode::<Vec<u8>>(&[0xff, 0xff, 0xff, 0x0f], FileId(0)).is_err());
        assert!(Decoder::decode::<u64>(&[0xff; 20], FileId(0)).is_err());
        assert!(Decoder::decode::<String>(&[5, b'a'], FileId(0)).is_err());
        assert!(Decoder::decode::<String>(&[1, 0xff], FileId(0)).is_err());
        assert!(Decoder::decode::<bool>(&[2], FileId(0)).is_err());
    }
}

//! What is kept on disk for one body (`spec/query.md`, QL13): its bytes, and where the body was when they were made.
//!
//! The offsets in the bytes are relative to the declaration's, so an edit before the declaration leaves them as they
//! are. An edit that touches anything the bytes point at drops the record, and the body is checked again.

use crate::Edit;
use carrot_ctlib::codec::{Context, DResult, Decode, Decoder, Encode, Encoder};
use carrot_diag::{FileId, SourceMap, Span};

/// One value kept for a body.
#[derive(Clone, Debug)]
pub struct Stored {
    /// Where the body's declaration starts now.
    anchor: Span,
    /// What the value's spans cover, one span per file, the anchor's first.
    covered: Vec<Span>,
    /// Whether the value holds a line or a column number.
    located: bool,
    bytes: &'static [u8],
}

impl Stored {
    /// Writes a record of what `write` writes, for the declaration at `anchor`.
    pub fn write(e: &mut Encoder, anchor: Span, located: bool, write: impl FnOnce(&mut Encoder)) {
        let (bytes, covered) = e.anchored(anchor, write);
        put(e, anchor, &covered, located, &bytes);
    }

    /// Writes this record again, into a file whose table continues the one it was read with.
    pub fn rewrite(&self, e: &mut Encoder) {
        put(e, self.anchor, &self.covered, self.located, self.bytes);
    }

    /// Reads a record, leaving its value encoded.
    pub fn read(d: &mut Decoder<'static>) -> DResult<Stored> {
        let file = FileId(u32::decode(d)?);
        let (lo, hi) = Decode::decode(d)?;
        let covered: Vec<(u32, u32, u32)> = Decode::decode(d)?;
        let covered = covered.into_iter().map(|(file, lo, hi)| Span::new(FileId(file), lo, hi)).collect();
        Ok(Stored { anchor: Span::new(file, lo, hi), covered, located: bool::decode(d)?, bytes: d.bytes()? })
    }

    /// Moves the record across `edits`; `false` when one of them touches it. `sources` is the new text.
    pub fn apply_edits(&mut self, edits: &[Edit], sources: &SourceMap) -> bool {
        for edit in edits {
            for span in &mut self.covered {
                if span.file != edit.file || span.hi <= edit.lo {
                    continue;
                }
                // Only the offsets of the anchor's file are relative.
                if span.lo < edit.hi || span.file != self.anchor.file {
                    return false;
                }
                *span = edit.shift(*span);
                if self.located && edit.renumbers(*span, sources) {
                    return false;
                }
            }
            if self.anchor.file == edit.file && self.anchor.lo >= edit.hi {
                self.anchor = edit.shift(self.anchor);
            }
        }
        true
    }

    /// Where the declaration is now.
    pub fn anchor(&self) -> Span {
        self.anchor
    }

    /// The value, with its spans where the declaration is now. `None` if the bytes are not one.
    pub fn value<T>(&self, context: &Context, read: impl FnOnce(&mut Decoder<'static>) -> DResult<T>) -> Option<T> {
        context.anchored(self.anchor.file, self.anchor.lo).try_read(self.bytes, read).ok()
    }
}

fn put(e: &mut Encoder, anchor: Span, covered: &[Span], located: bool, bytes: &[u8]) {
    anchor.file.0.encode(e);
    (anchor.lo, anchor.hi).encode(e);
    covered.iter().map(|s| (s.file.0, s.lo, s.hi)).collect::<Vec<_>>().encode(e);
    located.encode(e);
    e.bytes(bytes);
}

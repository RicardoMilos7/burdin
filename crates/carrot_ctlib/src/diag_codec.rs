//! The codec of diagnostics: what a body reported when it was checked is kept with it on disk (`spec/query.md`, QL13).

use crate::codec::{DResult, Decode, Decoder, Encode, Encoder};
use carrot_diag::{Applicability, Code, Diagnostic, Edit, Label, Note, Severity, Suggestion};
use std::collections::BTreeSet;
use std::sync::Mutex;

/// A code is a constant of the compiler, so one that is read back is kept for the whole run, once.
static CODES: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());

impl Encode for Code {
    fn encode(&self, e: &mut Encoder) {
        self.0.encode(e);
    }
}

impl Decode for Code {
    fn decode(d: &mut Decoder) -> DResult<Self> {
        let text = String::decode(d)?;
        let mut codes = CODES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(&code) = codes.get(text.as_str()) {
            return Ok(Code(code));
        }
        let code: &'static str = text.leak();
        codes.insert(code);
        Ok(Code(code))
    }
}

crate::codec_enum!(Severity {
    0 => Error,
    1 => Warning,
});
crate::codec_enum!(Applicability {
    0 => MachineApplicable,
    1 => MaybeIncorrect,
    2 => HasPlaceholders,
    3 => Unspecified,
});
crate::codec_struct!(Note { span, message });
crate::codec_struct!(Label { span, message });
crate::codec_struct!(Edit { span, replacement });
crate::codec_struct!(Suggestion { message, edits, applicability });
crate::codec_struct!(Diagnostic { code, severity, span, message, notes, suggestions, labels, help, children });

#[cfg(test)]
mod tests {
    use super::*;
    use carrot_diag::{FileId, Span};

    #[test]
    fn a_diagnostic_round_trips() {
        let span = |lo| Span::new(FileId(2), lo, lo + 3);
        let mut d = Diagnostic::new(Code::MOVED, Severity::Error, span(10), "moved");
        d.label(span(1), "here").note(span(4), "there").help("clone it");
        d.suggest_safe(span(10), "clone", "x.clone()");
        d.child(Diagnostic::new(Code::SYNTAX, Severity::Warning, span(7), "child"));
        let bytes = Encoder::encode(FileId(2), &d);
        let read: Diagnostic = Decoder::decode(&bytes, FileId(2)).unwrap();
        assert_eq!(format!("{read:?}"), format!("{d:?}"));
    }
}

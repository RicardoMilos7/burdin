# `charset`

Conversion between UTF-8 and legacy text encodings in pure Burdin, following the WHATWG Encoding Standard (issue #544).

## Features

- **Unicode encodings**: UTF-8, UTF-16LE, UTF-16BE (with BOM sniffing and BOM removal), UTF-32LE, and UTF-32BE.
- **Single-byte code pages**: Latin-1 (strict ISO-8859-1), Windows-1252, and all 27 other WHATWG single-byte code pages (IBM866, ISO-8859-2 through ISO-8859-16, KOI8-R/U, macintosh, windows-874, windows-1250 through windows-1258, x-mac-cyrillic), plus `x-user-defined` and `replacement`.
- **CJK encodings**: Shift_JIS, EUC-JP (including JIS X 0212), GBK, GB18030 (2-byte and 4-byte), Big5 (including HKSCS), and EUC-KR.
- **Streaming decoder (`Decoder`)**: handles multi-byte sequences and UTF-16 surrogate pairs split across arbitrary buffer boundaries.
- **Error modes**: `ErrorMode.Replacement` (U+FFFD / `?`), `ErrorMode.Fatal` (`CharsetError`), and `ErrorMode.Html` (`&#<decimal>;` numeric character references on encode).
- **WHATWG label resolution**: `Encoding.for_label` trims ASCII whitespace, folds ASCII case, and resolves every label in the WHATWG Encoding Standard table.

## Example

```burdin
use charset.{Encoding, decode_with_bom_sniffing}

fn main() {
    let enc = Encoding.for_label("shift_jis").unwrap()
    let (bytes, _) = enc.encode("日本語")
    let (text, had_errors) = enc.decode(bytes.as_slice())
    assert(!had_errors)
    assert_eq(text.as_str(), "日本語")

    let (html, _) = Encoding.Windows1252.encode_html("Hi 😀")
    assert_eq(Encoding.Utf8.decode(html.as_slice()).0.as_str(), "Hi &#128512;")
}
```

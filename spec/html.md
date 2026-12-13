# The `html` package: parsing, queries, escaping, and a sanitizer

This file is the behavior of the `html` official package (issue #1309). It is an ordinary Carrot package in
`packages/html`, reached with `use html` and no manifest entry (`packages.md`, PKG15). It is pure Carrot: no C
library, no unsafe code.

```
fn parse(text: str): Document                     // never fails
fn escape_text(text: str): String                 // & < >
fn escape_attr(text: str): String                 // & < > " '
fn unescape(text: str): String                    // every named and numeric reference
fn entity(name: str): Option<String>              // "copy;" -> "©"
fn sanitize(text: str): String                    // the default allowlist
fn url_scheme(url: str): Option<String>           // the scheme a browser would see

struct Document {
    fn root(&self): usize
    fn kind(&self, id: usize): NodeKind           // Document, Element, Text, Comment, Doctype
    fn name(&self, id: usize): String             // lowercase tag name
    fn text(&self, id: usize): String
    fn parent(&self, id: usize): Option<usize>
    fn children(&self, id: usize): List<usize>
    fn attr(&self, id: usize, name: str): Option<String>
    fn find(&self, tag: str): Option<usize>
    fn find_all(&self, tag: str): List<usize>
    fn by_id(&self, id: str): Option<usize>
    fn by_class(&self, class: str): List<usize>
    fn by_attr(&self, name: str, value: Option<String>): List<usize>
    fn text_content(&self, id: usize): String
    fn to_html(&self): String
    fn dump(&self): String                         // the html5lib tree text
}

struct Sanitizer {
    fn new(): Sanitizer                             // the default allowlist
    fn none(): Sanitizer                            // allows nothing
    fn allow_tag(&mut self, name: str): bool
    fn allow_attr(&mut self, tag: str, attribute: str): bool
    fn allow_scheme(&mut self, scheme: str): bool
    fn clean(&self, text: str): String
}
```

## Decision: a subset of WHATWG parsing

Issue #1309 asked to record whether the parser is a subset or the full WHATWG algorithm. **It is a subset.** The full
algorithm is a 23-insertion-mode state machine plus the adoption agency algorithm and foster parenting; its value is
byte-exact agreement with a browser on invalid markup, which a tool for scraping and sanitizing does not need. The
subset keeps what makes real-world markup parse the way a person expects, and drops what only matters for browser
fidelity. What it does and does not do:

- **HTML1. The tokenizer is WHATWG's** for the cases that matter: tag and attribute names are lowercased, attribute
  values may be double-quoted, single-quoted, or unquoted, the first duplicate attribute wins, `/>` on a non-void
  element is ignored, a `<` that does not start a tag is text, `<!-- -->`, bogus comments (`<?x>`, `</ >`), and the
  doctype are tokens. Input is any text; `parse` never fails and never panics.
- **HTML2. Raw text and RCDATA.** The content of `script` and `style` is raw text and that of `textarea` and `title` is
  RCDATA (references decoded, no tags), each ending at the matching end tag, compared case-insensitively. The content of `plaintext`
  runs to the end of the input. `xmp`, `iframe`, `noembed`, and `noframes` are raw text too.
- **HTML3. Character references** are decoded in text and attribute values with the full named table of the HTML
  Standard (2231 names; a name with no semicolon is accepted for the legacy set, and in an attribute not when
  followed by `=` or an alphanumeric), numeric references in decimal and hexadecimal, the windows-1252 remapping of
  `&#128;`-`&#159;`, and U+FFFD for NUL, surrogates, and values past U+10FFFF.
- **HTML4. Void elements** (`area`, `base`, `basefont`, `bgsound`, `br`, `col`, `embed`, `frame`, `hr`, `img`, `input`,
  `keygen`, `link`, `meta`, `param`, `source`, `track`, `wbr`) have no children and no end tag.
- **HTML5. Implied end tags.** A start tag closes an open element it cannot nest in: `p` by a block element, `li` by
  `li`, `dt`/`dd` by each other, `option`/`optgroup`, `tr`, `td`/`th`, `thead`/`tbody`/`tfoot`. An end tag closes through
  the matching open element when it is in scope (a `table`, `td`, `th`, `caption`, `html`, or `template` stops the
  search for most elements) and is ignored otherwise.
- **HTML6. Not done:** no synthesized `html`, `head`, and `body` elements (the tree holds what the text holds), no
  adoption agency algorithm and no reconstruction of active formatting elements (misnested `<b><i></b></i>` closes
  by the rules of HTML5 above), no foster parenting (content that is not valid in a `table` stays where it is written),
  no SVG or MathML attribute case fixes, and no `template` content fragment. `tests/html/tree` records each case.
- **HTML7. Depth.** Nesting past 512 open elements is flattened: the elements past the limit become siblings of
  the last allowed one, so a recursive reader of the tree, and `to_html`, never go deeper than 512 (HTML bombs of
  `<div>` repeated a million times cost time linear in the input and a bounded stack).
- **HTML8. The serializer** writes attribute values with `escape_attr`, text with `escape_text` (not inside raw text
  elements), void elements without an end tag, and a newline after a start tag of `pre`, `textarea`, or `listing` whose
  text begins with one, so `parse(to_html(parse(x)))` has the tree of `parse(x)` for every `x`.

## Queries

- **HTML9. Queries** return node ids in document order: `find` is the first element with a tag name, `find_all` every
  one, `by_id` the first element whose `id` attribute is the value, `by_class` the elements whose whitespace-separated
  `class` list holds the class, `by_attr(name, value)` the elements with the attribute (and with that value when given).
  Names compare lowercase. `text_content` concatenates the text under a node, and not the text of a `script` or `style`.

## The sanitizer

- **HTML10. Default deny.** `Sanitizer.new()` allows a list of tags, `lang`, `title`, and `dir` on all of them, a short
  list of attributes on a few (`href` on `a`, `src`/`alt`/`width`/`height` on `img`, table spans, `ol start`, ...),
  and the URL schemes `http`, `https`, and `mailto` (and relative URLs). Everything else is removed: a tag that is
  not allowed is dropped and its text kept, except a tag whose content is code or metadata (`script`, `style`,
  `iframe`, `object`, `embed`, `noscript`, `template`, `svg`, `math`, `head`, `title`, ...), which is dropped with its
  content. `allow_tag` refuses (returns `false` for) a tag no allowlist may contain: those above, `base`, `meta`,
  and `link`.
- **HTML11. Attributes and URLs.** Event handler attributes (`on*`), `style`, `srcdoc`, and any attribute with a `:` in
  its name are never kept, whatever the allowlist says. A URL attribute (`href`, `src`, `cite`, `action`, `formaction`,
  `poster`, `background`, `data`, `longdesc`, `usemap`, `ping`) is kept only when its scheme is allowed. The scheme is
  read as a browser reads it: leading and trailing control characters and spaces are stripped and tabs and newlines
  removed inside the URL before the scheme is taken, character references are decoded first, and `javascript`, `data`,
  and `vbscript` are never allowed. A link gets `rel="noopener noreferrer"` (`set_link_rel` changes it).
- **HTML12. The output is a fixed point and well-formed.** `clean` parses its input, rebuilds the tree from the
  allowed parts, and serializes it, so tags are balanced, text and attributes are escaped, and
  `clean(clean(x)) == clean(x)`.

## Tests

| Rule | Tests |
| --- | --- |
| HTML1-HTML8 | `packages/html/src/tests.ct`; the golden trees `tests/html/tree/*.html` with their `.expected` (html5lib-style dumps), run by `carrot_test_driver check_html` |
| HTML9 | `packages/html/src/tests.ct` (queries, ids, classes, attributes) |
| HTML10-HTML12 | `packages/html/src/tests.ct`; `tests/html/sanitize/*.html` with `.expected`: script, inline handlers, `javascript:` and obfuscated URLs, SVG and MathML, comments, broken markup, embeds, and attributes |
| HTML1-HTML12 (robustness) | the `parse` fuzz target in `packages/html/src/tests.ct` with the committed corpus `packages/html/fuzz/corpus/parse` (`carrot fuzz packages/html`, and `carrot test --fuzz-replay`) |

`target/carrot_test_driver check_html` runs them all, with the implicit `use html` load and the `carrot.lock` pin; CI runs it
on Linux, macOS, and Windows.

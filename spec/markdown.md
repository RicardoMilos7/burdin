# The `markdown` package: CommonMark and GFM

This file is the behavior of the `markdown` official package (issue #545): CommonMark 0.31.2 plus the GitHub
Flavored Markdown extensions, a tree with a source span on every node, and a safe HTML renderer. It is an ordinary
Carrot package in `packages/markdown`, reached with `use markdown` and no manifest entry (`packages.md`, PKG15). It
uses the `html` package for named character references, the sanitizer, and URL schemes.

```
fn parse(text: str): Document
fn parse_with(text: str, options: &Options): Document
fn to_html(text: str): String                     // the safe defaults
fn to_html_with(text: str, options: &Options): String
fn render_html(doc: &Document, options: &Options): String

enum RawHtml { Omit, Escape, Sanitize, Allow }
struct Options : Clone {
    tables, task_lists, strikethrough, autolinks, footnotes: bool
    raw_html: RawHtml
    tag_filter: bool
    unsafe_urls: bool
    allowed_schemes: List<String>
    hard_breaks: bool
    fn new(): Options                               // every extension, the safe defaults
    fn commonmark(): Options                        // no extension
    fn trusted(&mut self)                           // raw HTML written, every URL kept
}

struct Document {
    fn root(&self): usize
    fn kind(&self, id: usize): NodeKind
    fn span(&self, id: usize): Span                 // byte offsets, start..end
    fn line_column(&self, offset: usize): (usize, usize)
    fn children(&self, id: usize): List<usize>
    fn parent(&self, id: usize): Option<usize>
    fn events(&self): List<Event>                    // enter and leave, in document order
    fn dump(&self): String                           // the tree with spans
    // and literal, heading_level, info, destination, title, is_ordered, list_start, is_tight, is_checked,
    // alignment, is_header, footnote_number, plain_text, source_text
}
```

## Rules

- **MD1. CommonMark 0.31.2.** With `Options.commonmark()` and `trusted()`, every one of the 652 examples of the
  specification renders to exactly the HTML it gives. The parser is the two-phase algorithm of the specification's
  appendix: a block pass (open containers, then the leaf, with lazy continuation) builds the block structure and keeps
  each paragraph's text, and an inline pass resolves emphasis with the delimiter stack, links and images with the
  bracket stack, and reference definitions collected in the first pass.
- **MD2. Unicode.** Punctuation and whitespace are classed with the Unicode general categories of Unicode 17.0.0 (a table in
  `chars.ct`); case folding of link labels is the specification's (`ß` and `ẞ` fold to `ss`). Entities use the HTML
  Standard's table, through `html.entity`. Line endings `\n`, `\r\n`, and `\r` are all line endings; a NUL becomes U+FFFD.
- **MD3. Block structure** is what the specification says: block quotes, bullet and ordered lists (tight and loose,
  a start number up to nine digits), ATX and setext headings, fenced and indented code, thematic breaks, and HTML blocks
  of the seven kinds.
- **MD4. Inline structure** is what the specification says: backslash escapes, entities, code spans, emphasis and
  strong, links and images (inline, reference, collapsed, and shortcut), autolinks, raw HTML, and hard and soft breaks.
- **MD5. Nesting is bounded.** The block and inline passes use explicit stacks, so a document of 100 000 `>` or `[` or
  `*` characters costs time linear in its size (the delimiter and bracket stacks follow the specification's rules for
  that) and does not overflow the stack.
- **MD6. Reference definitions** are collected in the block pass; a label matches with its case folded and its inner
  whitespace collapsed; the first definition of a label wins.
- **MD7. Source spans.** Every node has a span `start..end` of byte offsets into the source, with `start <= end`, inside
  its parent's span, and on character boundaries. The span of a block is its lines from the first character to the last
  non-newline character of its last line (a container's span covers its children, a fenced code block includes its
  fences); of an inline, the characters that wrote it (`*a*` is 3 bytes for `Emphasis` and 1 for its `Text`). A task
  marker's span is its 3 bytes `[x]`. `line_column(offset)` gives the 1-based line and the 1-based column in
  characters.
- **MD8. Events.** `events()` lists every node twice in document order, once entering and once leaving, so a renderer is a
  loop over the list and a `match` on the node's kind.
- **MD9. The tree text.** `dump()` writes one line per node, indented two spaces per level: the kind, `start..end`, and what
  the node holds (text in quotes, a heading's level, a destination, a task's state, a table alignment). The golden tests
  compare it byte for byte.
- **MD10. GFM tables.** A paragraph whose last line is followed by a delimiter row of the same number of cells becomes
  a table with that line as its header row; cells are split at unescaped `|`; the table ends at a blank line or at a
  line that starts another block; rows are padded or cut to the header's width; alignment comes from the colons of the
  delimiter row and is written as `align="left"`, `"center"`, or `"right"`. A cell holds inlines.
- **MD11. GFM inline extensions.** `~~text~~` and `~text~` (equal runs of one or two tildes) are strikethrough, written
  `<del>`. Extended autolinks turn `www.`, `http://`, `https://`, and `ftp://` addresses, and email addresses, in
  plain text into links, with the trailing-punctuation, unbalanced-`)`, and `&entity;` rules of the GFM specification; a
  `www.` address links to `http://` + the address, and an email to `mailto:`. A list item that starts `[ ]` or `[x]`
  followed by a space is a task: its marker becomes a checkbox (`<input type="checkbox" disabled="" ...>`).
  Footnotes: `[^label]` is a reference and `[^label]: text` (with indented continuation blocks) is the definition;
  footnotes are numbered by first reference and written in a section at the end with a back link per reference.
  Every extension is a field of `Options` and is off in `Options.commonmark()`; with `tag_filter`, the GFM tag filter
  writes `<title>`, `<textarea>`, `<style>`, `<xmp>`, `<iframe>`, `<noembed>`, `<noframes>`, `<script>`, and
  `<plaintext>` as text when raw HTML is allowed. The GFM examples of the extensions all render as the GFM
  specification gives.
- **MD12. Raw HTML is off by default.** `RawHtml.Omit` replaces each raw HTML block or inline with
  `<!-- raw HTML omitted -->`; `Escape` writes it as text; `Sanitize` renders the page with the raw HTML in place and
  passes the result through an `html.Sanitizer` that allows what the renderer itself writes, so raw HTML can be neither
  dangerous nor unbalanced (the output has the sanitizer's HTML5 form); `Allow` writes it unchanged and is for trusted
  input only.
- **MD13. URL filtering.** With `unsafe_urls` false (the default), a link or image whose destination has a scheme that is
  not in `allowed_schemes` (default `http`, `https`, `mailto`, `tel`, `ftp`, `ftps`) is written without its `href` or
  `src` (`<a>text</a>`, `<img src="" alt="...">`). The scheme is read as a browser reads it (`html.url_scheme`): case is
  folded, and control characters, tabs, and newlines are removed before the scheme is taken. A URL with no scheme is
  kept. Destinations are percent-encoded as the specification's reference does.
- **MD14. The XSS corpus.** For every input of `tests/markdown/*/xss.md` in the three safe modes (default, `Escape`,
  `Sanitize`), the output holds no script or other active element, no event handler attribute, and no `javascript:`,
  `vbscript:`, or `data:` URL in a URL attribute.

## Tests

| Rule | Tests |
| --- | --- |
| MD1-MD6 | `tests/markdown/commonmark.json` (the 652 examples of the specification, CC-BY-SA), run by `carrot_test_driver check_markdown`; `packages/markdown/src/tests.ct` |
| MD7-MD9 | `carrot_test_driver check_markdown` (spans of every example inside the source and the parent), the golden trees `tests/markdown/ast/*.md` with `.expected`, `packages/markdown/src/tests.ct` |
| MD10-MD11 | `tests/markdown/gfm.json` (the extension examples of the GFM specification); the golden trees `table`, `tasks`, `footnotes` |
| MD12-MD14 | `tests/markdown/safe`, `escape`, and `sanitize` goldens; the `xss.md` corpus scanned as HTML; `packages/markdown/src/tests.ct` |
| robustness | the `render` fuzz target in `packages/markdown/src/tests.ct`; deeply nested and hostile inputs |

`target/carrot_test_driver check_markdown` runs them all, with the implicit `use markdown` load and the `carrot.lock` pins of
`markdown` and `html`; CI runs it on Linux, macOS, and Windows.

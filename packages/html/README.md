# `html`

A tolerant HTML parser, queries, escaping, and a default-deny sanitizer (issue #1309). It is an official package: use
it with `use html`; no `burdin.toml` entry is needed. The behavior is `spec/html.md`.

## Usage

```burdin
use html

fn main() {
    let doc = html.parse("<ul id=nav><li class=on><a href='/a?x=1&amp;y=2'>A</a><li>B</ul>")

    // Queries by tag, id, class, and attribute.
    for link in doc.find_all("a").iter() {
        println("{doc.attr(link, "href").unwrap()}: {doc.text_content(link)}")
    }
    println("{doc.by_class("on").len()} item is on")

    // Escaping, and a sanitizer that keeps only what it is told to.
    println(html.escape_text("a < b & c"))
    println(html.sanitize("<b onclick=\"x()\">hi</b><script>alert(1)</script>"))
}
```

## Features

- `parse` accepts any text and never fails: unclosed tags, bad nesting, raw text elements, character references, and
  comments follow the WHATWG tokenizer; the tree builder is a documented subset (`spec/html.md`).
- `Document` is an arena tree: `children`, `parent`, `attr`, `find`, `find_all`, `by_id`, `by_class`, `by_attr`,
  `text_content`, `to_html`, and `dump`.
- `escape_text`, `escape_attr`, and `unescape` with every named reference.
- `Sanitizer` allows only the tags, attributes, and URL schemes you list; `sanitize` uses the safe defaults.
- A fuzz target (`burdin fuzz packages/html`) with a committed corpus.

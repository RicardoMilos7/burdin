# `markdown`

CommonMark 0.31.2 and GitHub-flavored Markdown (issue #545). It is an official package: use it with `use markdown`; no
`carrot.toml` entry is needed. The behavior is `spec/markdown.md`.

## Usage

```carrot
use markdown

fn main() {
    // Safe by default: raw HTML is omitted and a `javascript:` URL is dropped.
    print(markdown.to_html("# Hello\n\n*Markdown* with [a link](https://example.com).\n"))

    // The tree, with a byte span on every node.
    let doc = markdown.parse("# Title\n\ntext\n")
    for event in doc.events().iter() {
        if event.entering {
            let span = doc.span(event.node)
            println("{doc.kind(event.node):?} {span.start}..{span.end}")
        }
    }
}
```

## Features

- Every CommonMark 0.31.2 example and the GFM extension examples pass (`carrot_test_driver check_markdown`).
- Tables, task lists, `~~strikethrough~~`, extended autolinks, footnotes, and the tag filter; each can be turned off.
- `parse` builds a `Document`; `events()` walks it, `span`/`line_column` locate every node, `dump()` prints it.
- `to_html` is safe by default: `RawHtml.Omit`, URL schemes filtered. `Escape`, `Sanitize` (through the `html`
  package's sanitizer), and `Allow` are the other choices.

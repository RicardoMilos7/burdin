# `template`

A text and HTML template engine (issue #546). It is an official package: use it with `use template`; no `burdin.toml`
entry is needed. The behavior is `spec/template.md`.

## Usage

Templates are text files. `templates/base.html`:

```html
<title>{% block title %}Site{% endblock %}</title>
{% block body %}{% endblock %}
```

and `templates/posts.html`:

```html
{% extends "base.html" %}
{% block title %}{{ title }}{% endblock %}
{% block body %}
<ul>
{% for p in posts %}  <li><a href="{{ p.url }}">{{ p.name | title }}</a></li>
{% endfor %}</ul>
{% endblock %}
```

The program renders one of them; the output is escaped for where each value lands (the `&` in a URL, a `<` in a name):

```burdin
use template

struct Post: Serialize {
    name: String,
    url: String,
}

struct Page: Serialize {
    title: String,
    posts: List<Post>,
}

fn main() {
    let mut env = template.Environment.html()
    env.set_dir("templates")

    let page = Page {
        title: String.from("Posts"),
        posts: [Post { name: String.from("first post"), url: String.from("/1?a=b&c=d") }].into_iter().collect(),
    }
    match env.render_value("posts.html", &page) {
        Result.Ok(html) => print(html),
        Result.Err(e) => eprintln("{e}"),
    }
}
```

A template compiled into the program is a constant, `const POSTS: str = embed("templates/posts.html")`, added with
`env.add("posts.html", POSTS)`. A template error names the template, the line, and the column.

## Features

- Jinja-like syntax: `{{ expression | filter }}`, `if`/`elif`/`else`, `for` (with `loop`), `set`, `include`, `extends`
  and `block`, `raw`, comments, and whitespace control (`{%-`, `-%}`).
- Contextual auto-escaping in `Environment.html()`: an interpolation is escaped for where it lands in the page (text,
  quoted or unquoted attribute, URL, script, style); a place that cannot take a value is an error.
- Strict by default: an undefined variable is an error with the template name, line, and column.
- Run-time templates (`Environment.add`, or a directory with `set_dir`), compile-time-included sources with `embed`, and
  `Environment.missing` to check a context against a template before rendering.
- Contexts from JSON or from any `Serialize` value.

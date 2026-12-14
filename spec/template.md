# The `template` package: text and HTML templates

This file is the behavior of the `template` official package (issue #546). It is an ordinary Carrot package in
`packages/template`, reached with `use template` and no manifest entry (`packages.md`, PKG15). It uses the `html`
package for escaping and URL schemes and the `json` package to turn any `Serialize` value into a context.

```
fn render(source: str, ctx: &Context): Result<String, TemplateError>        // plain text
fn render_html(source: str, ctx: &Context): Result<String, TemplateError>    // HTML, escaped by context

struct Environment {
    fn html(): Environment                          // escape for the HTML context
    fn text(): Environment                          // escape nothing
    fn set_strict(&mut self, strict: bool)          // an undefined variable is an error (the default)
    fn set_dir(&mut self, dir: str)                 // read templates that are not added from dir/name
    fn add(&mut self, name: str, source: str): Result<(), TemplateError>
    fn render(&mut self, name: str, ctx: &Context): Result<String, TemplateError>
    fn render_value<T: Serialize>(&mut self, name: str, data: &T): Result<String, TemplateError>
    fn render_str(&mut self, source: str, ctx: &Context): Result<String, TemplateError>
    fn missing(&mut self, name: str, ctx: &Context): Result<List<String>, TemplateError>
}

struct Context { fn new(): Context; fn set(&mut self, name: str, v: Value); fn with(self, name: str, v: Value): Context;
                 fn from_json(text: str): Result<Context, TemplateError>;
                 fn from_value<T: Serialize>(data: &T): Result<Context, TemplateError> }

enum Value { None, Bool(bool), Int(i64), Float(f64), Str(String), Safe(String), List(List<Value>),
             Map(List<(String, Value)>), Undefined(String) }

struct TemplateError { name: String, line: usize, column: usize, message: String }   // prints name:line:column: message
```

## Decisions

- **TP1. Syntax: Jinja-like.** Issue #546 asked whether the syntax is Jinja-like or Carrot-specific. It is Jinja-like:
  `{{ expression }}`, `{% statement %}`, `{# comment #}`. The reasons are familiarity (a template writer already
  knows it from Jinja2, Twig, Django, Tera, Nunjucks, and Liquid), and that its delimiters do not clash with HTML, CSS, or
  JavaScript text. The one cost is in Carrot source: `{` in a string literal is interpolation, so a template written
  inside a string writes `{{{{ x }}}}` for `{{ x }}`. Templates are meant to live in files (`set_dir`) or in `embed`
  constants, where the text is written as it is.
- **TP2. Compile-time templates.** The issue asked for templates checked at compile time "where possible", through `embed`
  and whatever #1012 decides. #1012 decided against a macro system (there is no `comptime`; `const` evaluation,
  reflection, and `embed` remain), and `const` evaluation cannot define a type or a function from text, so **a missing
  field is not a compile error**. What the package provides instead, and what is checked in CI:
  - **TP2a.** A template compiled into the program is `const PAGE: str = embed("page.html")` (`const-eval.md`,
    CE12); the file is read at build time, recorded as an input of the build, and part of the binary, with no file to
    ship. `Environment.add("page", PAGE)` parses it when the program starts, and a syntax error is a `TemplateError`
    with the template's name, line, and column there.
  - **TP2b.** `Environment.missing(name, &ctx)` lists the variables the template (and the templates it extends and
    includes) reads that the context does not define, without rendering. A test, or a `build.ct` script, that calls it
    for every template turns a missing field into a failing build, which is as early as a program can check
    without a macro.
  - **TP2c.** In strict mode (the default) an undefined variable, a missing field, or a bad index is an error at
    render time with its place in the template, never an empty string.
- **TP3. Run-time mode.** `set_dir(dir)` reads a template that has not been added from `dir/name`. A name that is
  empty, absolute, has `..`, or has `\` is refused, so a template name taken from a request cannot leave `dir`.
  Included and extended templates are loaded before rendering, so `render` reads a file once per name.

## The language

- **TP4. Text and delimiters.** Everything outside `{{ }}`, `{% %}`, and `{# #}` is copied as it is. `{# ... #}` is a comment
  and may span lines. `{% raw %}...{% endraw %}` copies its content unparsed. A `-` inside a delimiter next to its
  edge (`{%-`, `-%}`, `{{-`, `-}}`) removes the white space on that side of the tag. A tag that is not closed is an error at the
  place it starts.
- **TP5. Statements.**
  - `{% if e %}...{% elif e %}...{% else %}...{% endif %}`;
  - `{% for x in e %}...{% else %}...{% endfor %}` and `{% for k, v in e %}`: a list gives its items (and with two names
    unpacks each item of two), a map its keys (and with two names its keys and values), a string its characters; the
    `else` part runs when there is nothing to loop over; inside, `loop` has `index` (from 1), `index0`, `first`,
    `last`, `length`, and `revindex`;
  - `{% set name = e %}`, which lasts to the end of the enclosing block, loop body, or `if` branch;
  - `{% include "name" %}`, which writes another template with the variables visible at that point;
  - `{% extends "name" %}` and `{% block name %}...{% endblock %}`: the child's blocks replace the parent's of the same
    name through any number of levels, a child's text outside its blocks is ignored, a block is defined once per
    template, and a chain of more than 32 templates, or an include nested more than 32 deep, is an error (a cycle).
  Names in `include` and `extends` are string literals, so every template a template needs is known when it loads.
- **TP6. Expressions.** Literals (`"s"`, `'s'`, integers, floats, `true`, `false`, `none`, and `[a, b]` lists), variables,
  `.field`, `.0`, `[index]` (negative from the end), the operators `or`, `and`, `not`, `==`, `!=`, `<`, `<=`, `>`, `>=`,
  `in`, `not in`, `+`, `-`, `*`, `/` (always a float), `%`, `~` (join as text), unary `-`, parentheses, tests (`x is
  defined`, `undefined`, `none`, `string`, `number`, `list`, `map`, `empty`, `even`, `odd`, `true`, `false`, and `is not`),
  and filters `x | name(args)`, which bind tighter than every operator (`-5|abs` is `-(5|abs)`). `and` and `or` return an
  operand, so `a or "default"` works. Integer arithmetic that overflows, a division by zero, and operands of the wrong
  type are errors. The filters are `upper`, `lower`, `capitalize`, `title`, `trim`, `length`, `default`, `escape` (`e`), `safe`,
  `join`, `first`, `last`, `reverse`, `sort`, `replace`, `truncate`, `urlencode`, `json`, `string`, `keys`, `abs`, `int`,
  `float`, and `round`; an unknown filter and a wrong number of arguments are errors. Only `safe` and `escape` make
  `Safe` text; every other filter gives plain text, which is escaped where it is written.
- **TP7. Undefined.** A name, field, or index that does not exist is `Undefined` (carrying the path that was looked up, as
  `user.address.city`). It is an error to print it, test it, or use it as an operand in strict mode. `is defined`,
  `is undefined`, and `default` accept it, and in lenient mode it is empty and false.

## Escaping

- **TP8. Contextual auto-escaping.** In an `Environment.html()` every `{{ }}` value is escaped for the place in the output
  where it is written. The renderer follows the output it has written (so the state is exact for the text that was
  produced, not for the template) with a state machine over HTML text, tags, attributes, comments, `script`, `style`,
  `textarea`, and `title`. A `Safe` value, made with the `safe` or `escape` filter, is written unchanged in every context.
  - text and `textarea`/`title`: `&`, `<`, `>` are escaped (`html.escape_text`);
  - an attribute value, quoted or not: `&`, `<`, `>`, `"`, `'` are escaped (`html.escape_attr`); an unquoted value also
    escapes space, `=`, and backtick, as numeric references;
  - a URL attribute (`href`, `src`, `action`, `formaction`, `poster`, `cite`, `background`, `data`, `longdesc`, `manifest`,
    `ping`, `xlink:href`): at the start of the value, a URL whose scheme (read as a browser reads it, `html.url_scheme`) is not
    `http`, `https`, `mailto`, `tel`, or `ftp` is replaced by `#ZcarrotZ`, and one with no scheme is kept; after a
    prefix (`/search?q={{ q }}`) the value is percent-encoded except letters, digits, `-`, `.`, `_`, `~`;
  - the `style` attribute and a `<style>` element: a value with anything but letters, digits, space, `#`, `%`, `,`, `-`, `.` is
    replaced by `ZcarrotZ`;
  - a `<script>` element: outside a JavaScript string the value is written as a JSON literal with `<`, `>`, `&`, `` ` ``, and
    U+2028 and U+2029 written as `\u` escapes, so it cannot close the element; inside a string literal (`"..."`,
    `'...'`, or a template literal) it is written as the inside of a string with the same escapes and `\"`, `\'`, `\\`,
    and control characters escaped. JavaScript comments and regular expression literals are not followed;
  - an event handler attribute (`on*`), a tag name, an attribute name, and a comment cannot take a value: writing one
    there is an error at the interpolation. `safe` can be used where the text is trusted.
  In `Environment.text()` nothing is escaped (`escape` still escapes when asked).

## Errors

- **TP9. Every error has a place.** A `TemplateError` carries the name of the template it is in, the 1-based line, the
  1-based column (in characters), and a message. A syntax error is at the offending token; a render error is at the
  expression that failed, in the template that holds it (an error in an included template names that template). It prints
  as `name:line:column: message`.
- **TP10. Nothing panics.** Any template text and any context give a `String` or a `TemplateError`: the height
  of an expression is limited to 1000 nodes and its nesting (parentheses, `not`, filter arguments) to 100 levels, statements
  to 100 levels, and includes and `extends` to 32, and no template text can read past its buffer or loop forever
  (the language has no unbounded loop).

## Contexts

- **TP11. Data.** `Context.set` and `with` take `Value`s; `Context.from_json` reads a JSON object (numbers without a
  fraction or exponent are `Int`, others `Float`); `Context.from_value` and `Environment.render_value` take any `Serialize` value
  (a struct becomes a map of its fields, an enum its JSON form) by way of `json.to_string`.
- **TP12. Truth.** `None`, `false`, `0`, `0.0`, an empty string, an empty list, an empty map, and `Undefined` are false.

## Tests

| Rule | Tests |
| --- | --- |
| TP1-TP3 | `packages/template/src/tests.ct` (`embed`, `missing`, cycles, `render_value`); `tests/template/cases/include`, `inherit`, `err_missing_include`, `err_missing_parent`, `err_name_traversal`, `err_include_cycle` |
| TP4-TP7 | `tests/template/cases`: `text_basic`, `filters`, `conditions`, `loops`, `set_and_scope`, `comments_and_whitespace`, `lenient`, and the `err_syntax_*`, `err_unknown_filter`, `err_filter_arguments`, `err_division_by_zero`, `err_not_iterable`, `err_type_operator` cases |
| TP8 | `tests/template/cases`: `escape_text`, `escape_attributes`, `escape_urls`, `escape_script`, `escape_style`, `escape_safe`, `err_html_*`; the payload corpus `tests/template/cases/xss` (20 payloads written into text, quoted and unquoted attributes, a URL, a script, and a style, scanned as HTML for scripts, handlers, and `javascript:` URLs) |
| TP9-TP10 | the `err_*` cases (name, line, and column in each); `packages/template/src/tests.ct` (hostile input); the `render` fuzz target there |
| TP11-TP12 | `packages/template/src/tests.ct` (JSON contexts, `Serialize` values, values) |

`target/carrot_test_driver check_template` runs them all, with the implicit `use template` load and the `carrot.lock` pins of
`template`, `html`, and `json`; CI runs it on Linux, macOS, and Windows.

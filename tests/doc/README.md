# `carrot doc` fixtures

`carrot_test_driver check_doc` documents these inputs and compares the result with the files under `expect/`.

| Path | What it covers |
| --- | --- |
| `geometry/` | A library package: a root module that re-exports with `use`, shapes with operators, derives, an interface, an error enum, a generic type with instance `impl` blocks, extension methods, private items, and every kind of intra-doc link. Its site, its JSON, and its coverage report are the goldens in `expect/`. |
| `links/broken.ct` | Intra-doc links: every form that resolves, and the ones that do not (`//~ D0001`). |
| `links/private.ct` | A link to a `priv` item (`//~ D0002`), which `--private` makes work. |
| `safety/escape.ct` | Markup and `javascript:` addresses in a doc comment stay text. |
| `errors/type_error.ct` | A package that does not compile is not documented. |

After a deliberate change to the output, run `target/carrot_test_driver check_doc --update` and review the diff of `expect/`.

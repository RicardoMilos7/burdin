# The Carrot website

The documentation, guides, and examples for Carrot, built with [Astro](https://astro.build).
The site is a separate Bun project in this folder; the compiler is in the
Rust workspace at the repository root and is not touched by it.

## Running it

The site uses [Bun](https://bun.sh) as its package manager and script runner. Install Bun, then:

```console
$ cd website
$ bun install
$ bun run dev        # the site at http://localhost:4321 with live reload
$ bun run build      # the static site in dist/
$ bun run preview    # serve dist/ to look at the production build
```

`bun.lock` pins every dependency. Use `bun install --frozen-lockfile` to install exactly what it records.

## Writing news

News posts are Markdown files in `src/content/news/`. Each one has a title, description, date (and optional author) in
its frontmatter:

```md
---
title: A short headline
description: One sentence shown in the list and on the home page.
date: 2026-12-17
author: The Carrot team
version: 0.11.0
---

Write the update here using Markdown.
```

Posts appear at `/news/`, each gets its own page, and the three newest are shown in a compact strip on the landing
page. Posts are ordered by date, newest first. Set `version` on a release announcement (or name the file after the
version, such as `0.11.0.md`, or include the version in the title) and the landing page's "Latest release" line links
to it.

The landing page's "Latest release" line reads the latest published GitHub release when the site builds (falling back
to `Cargo.toml` when offline or rate-limited), so a release appears automatically: the release workflow dispatches a
website rebuild after publishing a stable release, and the build links the matching news post when one exists.

## Checking the examples

Every example and every Carrot code block in the docs is compiled with the `carrot` compiler when the site is checked:

```console
$ bun run check:examples
```

The checker uses `carrot` from the `PATH`, or the binary named by the `CARROT` environment variable:

```console
$ CARROT=/path/to/carrot bun run check:examples
```

The checker is plain Node-compatible JavaScript that uses only built-in modules, so it runs under Bun as above.

It runs five kinds of check:

1. **Examples** in `examples/`. Each `name.ct` is run, and its standard output is compared with `name.out`. If the file
   `name.status` exists, the exit status must match it, and if `name.in` exists, it is the standard input.
2. **Snippets** in `snippets/`. Each `.ct` file must compile and run.
3. **Native examples** in `native-examples/` and `packages/radish/examples/` are compiled without
   opening a window; package examples are checked as one unit.
4. **Doc blocks.** Each ` ```carrot ` block in `src/content/docs` is compiled. A block with `test` items is run with
   `carrot test`. Radish guide blocks run with `carrot run` so their assertions execute; a desktop
   main that opens a native window uses `carrot no-run` and is compiled only (SDL and a desktop
   are intentionally unavailable in this offline check). Other guides remain type-checked with
   `carrot check`, because their examples may start servers or access remote services. A block whose info string is
   ` ```carrot fragment ` is not checked. Use that for an illustration that depends on other files or that fails on
   purpose; show the compiler's real output in a ` ```text ` block next to it.
5. **Embedded Radish sources.** Every source string in `src/components/radish/examples.ts` is
   compiled without launching a native window. Architecture imports its source from
   `src/components/radish/architecture-example.ts`; that shared headless program is executed.
   The checker imports those same strings rather than maintaining a second copy or parsing templates with a regex.

To check one source quickly, pass a substring of its label, for example:

```console
$ bun run check:examples --filter radish/docs/testing.md
$ bun run check:examples --filter examples.ts#counter
```

The checker runs every check, prints each failing block with the compiler's messages, and exits with a non-zero status
if any check failed.

## Publishing

CI publishes the site to GitHub Pages (`.github/workflows/website.yml`): a push to `main` builds the compiler, generates
the API reference with it, checks every example in the docs, builds the site, checks its links, and deploys. A pull
request that touches the site runs the same build and checks without deploying.

GitHub Pages serves a project site from `/<repo>/`, so the workflow sets `CARROT_SITE_BASE=/carrot/` and the last build
step (`bun run build:pages`, which runs `scripts/apply-base.mjs`) adds that prefix to any absolute link the Markdown
processor left alone. A local build keeps the root:

```console
$ bun run build              # served from /
$ CARROT_SITE_BASE=/carrot/ bun run build:pages   # the shape Pages publishes
$ bun run check:links        # every internal link leads to a file or an id
```

`CARROT_SITE_URL` (default `https://ricardomilos7.github.io`) sets the site address; with a custom domain, set it and
build without a base.

## Social previews

Every Radish route shares its page title and description through Open Graph and
Twitter metadata, with an absolute canonical URL and the shared Carrot `social.png`
card. The URLs honor `CARROT_SITE_URL` and `CARROT_SITE_BASE`, including nightly
docs deployments. `check:links` checks the metadata on every built Radish route
and verifies that the preview image exists in the same static build.

## The API reference

The API pages are not written by hand: `carrot doc` generates one site per official package in `../packages/`, and
the site's `/api/` page lists them. Generate them before a build:

```console
$ bun run api-docs
$ bun run build
```

The script uses the same `carrot` as the checker (`PATH` or `CARROT`), writes to `public/api/` (ignored by git, and
replaced on every run), and exits with a non-zero status if a package could not be documented. Use a compiler built
from this repository: an older one may not read the packages' manifests. A package without generated pages is still
listed on `/api/`, marked as missing.

The standard library is built into the compiler, so it is documented with `carrot doc --std` rather than as a package.
A compiler without that option is skipped with a note, and `/api/` links the standard library to the guide's map page
(`src/content/docs/reference/standard-library.md`) instead.

## Layout

```
astro.config.mjs        Astro, MDX and the Carrot syntax grammar
src/content/docs/       the pages: getting-started, guide, coming-from, examples, reference
src/pages/index.astro   the landing page
src/pages/api/          the API reference index (the generated sites are in public/api/)
src/components/Layout.astro  navigation, search and document layout
src/pages/tui.astro     the terminal interface guide hub
src/data/order.ts       reading order and TUI groups
src/styles/theme.css    the theme (colour tokens for light and dark, headings, links, sidebar, asides)
src/styles/code-themes.mjs  the two syntax-highlighting themes, matched to the palette
examples/               complete programs, with expected output
snippets/               standalone compiler-checked snippets
scripts/check-examples.mjs  the checker described above
scripts/build-api-docs.mjs  the API reference generator described above
public/                 social preview and generated API manuals
```

The production builds index documentation with Pagefind. Use `bun run build` and `bun run preview` to test full-text search locally.

The Carrot syntax highlighting reuses the TextMate grammar in `editors/vscode/syntaxes/`, so the site and the editor
extension always agree.

## The logo

The header and `src/pages/logo.svg.ts` share `../assets/logo.svg`. The hero and favicon use that route.
When changing the mascot, update its rendering in the 1200 × 630 social preview at `public/social.png`.

## Colours and type

Peach surfaces and plum text switch to dark plum and apricot in dark mode. See `src/styles/theme.css`
for both palettes and `src/styles/code-themes.mjs` for syntax highlighting. Schibsted Grotesk sets the
headings and body text. Code uses Fragment Mono.

After changing the code themes, delete `.astro/` and `node_modules/.astro/` before building: Astro caches rendered
Markdown, and a stale cache keeps the old colours on the docs pages.

## Error and lint pages

`scripts/build-reference-pages.mjs` splits `docs/error-codes.md` and `docs/lints.md` into one page per code at
`/errors/<code>` and `/lints/<code>`, the addresses every diagnostic links to (`URL_BASE` in
`crates/carrot_diag/src/lib.rs`). `dev`, `build`, and `build:pages` run it first; the generated pages in
`src/content/docs/errors/` and `src/content/docs/lints/` are not committed. Edit the `docs/` files, never the pages.

### Radish example card sources

The example card manifest links directly to the maintained `.ct` programs; it
contains no copied code strings. Keep the program path and capture generator
path explicit. If they differ, the card labels the runnable file as companion
code and links to the screenshot generator. `bun run check:examples` compiles
the card programs without opening native windows. The Radish website check
compares the rendered, highlighted code against the repository file and checks
the capture image and provenance labels.

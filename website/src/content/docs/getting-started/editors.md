---
title: Editor support
description: Set up VS Code, Zed, Neovim, or Helix with the Carrot language server.
---

Keep using your favorite editor. The setups below all use the same language server, `carrot lsp`. It reports errors as you type, shows the type of a
`let` without an annotation, finds definitions and references, formats code, and runs tests from a code lens. Any editor
with a Language Server Protocol client can use it. Completion after a type's name (`Cli.`) offers its variants and
associated functions, including those it gets from its interfaces, such as `Cli.parse_env` from `Args`. Make sure `carrot` is on your `PATH`, or point the editor at the
binary by its full path.

## Visual Studio Code

The repository has a VS Code extension in `editors/vscode`. It adds the Carrot language for `.ct` files, syntax
colors, the `Carrot: Run` and `Carrot: Debug` commands, and the test lenses. You install it from a checkout of the
repository:

```console
$ cd editors/vscode
$ bun install
$ bunx @vscode/vsce package
$ code --install-extension carrot-0.1.0.vsix
```

Open a folder that contains a `carrot.toml`. If `carrot` is not on your `PATH`, set `carrot.path` in the settings to its
location.

The extension's settings include `carrot.inlayHints.types` and `carrot.inlayHints.parameterNames`, which turn on the
inferred types after `let` names and the parameter names before positional arguments, as well as `carrot.features`,
`carrot.noDefaultFeatures`, and `carrot.allFeatures` to control which package features and optional dependencies the
language server activates.

## Zed

The repository also has a Zed extension in `editors/zed`. Install it with **zed: install dev extension** from the command
palette and select that folder. Zed builds the extension to WebAssembly, so Rust must be installed through rustup. The
extension highlights code with a tree-sitter grammar and starts `carrot lsp` when you open a `.ct` file.

The Zed grammar is fetched from a pinned Git revision. The pin must be updated after the renamed grammar is published; until then, highlighting may not load. The included carrot outline is available for an icon theme.

To use a particular `carrot` binary, set it in Zed's `settings.json`:

```json
{
  "lsp": {
    "carrot": {
      "binary": { "path": "/path/to/carrot" }
    }
  }
}
```

## Neovim

Neovim 0.11 and later can start the server with its built-in client:

```lua
vim.filetype.add({ extension = { bd = "carrot" } })

vim.lsp.config("carrot", {
  cmd = { "carrot", "lsp" },
  filetypes = { "carrot" },
  root_markers = { "carrot.toml", ".git" },
  settings = { carrot = { inlayHints = { types = true, parameterNames = true } } },
})
vim.lsp.enable("carrot")
```

Inlay hints are off by default in Neovim; `vim.lsp.inlay_hint.enable(true)` turns them on.

## Helix

Add this to `languages.toml` (Helix 24.03 and later):

```toml
[language-server.carrot]
command = "carrot"
args = ["lsp"]

[language-server.carrot.config.carrot]
inlayHints = { types = true, parameterNames = true }

[[language]]
name = "carrot"
scope = "source.carrot"
file-types = ["ct"]
roots = ["carrot.toml"]
comment-token = "//"
block-comment-tokens = { start = "/*", end = "*/" }
indent = { tab-width = 4, unit = "    " }
language-servers = ["carrot"]
```

Helix does not highlight Carrot code yet, but errors, completion, and navigation work.

## Formatting on save

The server formats code with the same rules as `carrot fmt`. Ask your editor to format on save, or run `carrot fmt .` before
you commit. Either way the result is the same, because there is only one style.

An annotation shares its field's or variant's line when both fit (`#[Skip] cache: i64`). Otherwise it goes on a line
of its own above it, and a long one breaks only its arguments, between `#[Name(` and `)]`.

## AI agent skill

The repository includes an official [Agent Skills](https://agentskills.io) package in `skills/carrot/` (`SKILL.md` and `references/`) covering Carrot's syntax, ownership and borrowing rules, strings, collections and iteration, command-line programs, testing with fixtures, the CLI workflow, the standard library, official packages, and C FFI. It points agents at the [standard library API](/api/) and these docs before they guess a signature.

Install it with:

```console
$ npx skills add RicardoMilos7/burdin
```

Or copy or symlink `skills/carrot` into `~/.agents/skills/carrot` (or `.agents/skills/carrot` inside a project).

## If something does not work

- **No errors appear.** Check that `carrot lsp` starts from a terminal and that the folder has a `carrot.toml`, or is inside a
  Git repository.
- **The editor cannot find `carrot`.** Use the full path to the binary in the editor's settings.
- **Errors are out of date.** Save the file. The server checks a package a short time after each edit.

# Glob patterns and configurable directory walking

**GL1. Patterns.** `std.glob.Glob.new(pattern, case = GlobCase.Platform)` compiles a whole-path
pattern. `*` and `?` match zero or more and one Unicode scalar respectively within a component.
A whole-component `**` crosses directory boundaries. `**/` also matches zero directory components.
Brackets support lists, ranges, named ASCII classes such as [[:digit:]], and negation with ! or ^.
A class never matches a separator.
Braces choose between comma-separated alternatives, which can be nested. Backslash quotes the
next character, and patterns use `/` as their separator. Unclosed classes or alternatives,
reversed ranges, and dangling escapes report a `GlobError` with a zero-based character offset.
Matching uses scratch space proportional to the pattern size. Each character in the candidate
takes at most one pass over the compiled pattern.

**GL2. Paths and case.** `Glob.matches` accepts native paths and slash-separated paths.
On Windows it treats backslash in a candidate path as a separator. Platform case is insensitive
on Windows and sensitive on Linux and macOS. Select `GlobCase.Sensitive` or
`GlobCase.Insensitive` to override the default. Insensitive matching uses simple character
case mappings and does not normalize Unicode.

**GL3. Walking.** `std.fs.walk_entries(root, options)` returns a list of relative paths with
either entry information or an error. Paths use forward slashes on every host. Direct children
are depth 1. The root is omitted except to report errors, which use the empty path. A failure to
visit one entry or read a directory leaves other entries available. `max_depth = 0` yields no
children. The default order is a stable lexical sort by relative path. Set `sorted = false` for
breadth-first discovery order with siblings in filesystem order. An optional compiled pattern
filters successful entries while still allowing traversal through directories that fail the filter.

**GL4. Links.** By default, links are listed with their own kind and not followed.
`LinkPolicy.Skip` omits them. `LinkPolicy.Follow` descends into directory links and reports a
cycle at the path of a link that leads back to an ancestor. Links to the same directory through
different branches can both be visited. Following can visit directories outside the root.
A link specified as the root is only opened in follow mode.

**GL5. Ignore files.** Set `gitignore = true` to read a regular `.gitignore` in each visited
directory. A rule containing a slash (other than a final directory marker) is relative to that
file's directory. Other rules apply to names at any depth below it. A leading slash anchors a
rule, a trailing slash restricts it to directories, and a leading `!` includes a match again.
Empty lines and lines beginning with `#` are skipped. Backslash escapes and unescaped trailing
spaces are handled as in Git. Braces are literal in ignore files. The last matching line wins,
and the nearest applicable file takes precedence. An excluded directory is pruned, so a rule
for a descendant cannot re-include it by itself. Ignore file errors carry a relative path, and
malformed rules also carry the line number. Rules from outside the root and Git's index are not read.

**GL6. Overrides and tasks.** `WalkOverride.Include` and `WalkOverride.Exclude` take a compiled glob
against the entire root-relative path. The last matching override takes precedence over ignore
files. Include each excluded ancestor to reach an entry below it. `jobs` defaults to 1.
Values above 1 run directory reads on up to that many concurrent tasks and preserve the
result order for the same filesystem enumeration. A single directory is read by one task.

Tests: `tests/s3_glob/patterns.ct`, `tests/s3_glob/walk.ct`, and `tests/s3_glob/links.ct`.

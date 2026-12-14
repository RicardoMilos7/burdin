# `url`

A WHATWG URL parser and serializer: the full URL Standard state machine (scheme, authority, host, port,
path, query, fragment), IDNA/punycode hosts, IPv4 and IPv6 hosts, relative resolution against a base,
and the `application/x-www-form-urlencoded` format with a `URLSearchParams`-style pair list (issue #547;
`spec/url.md`).

Use it with `use url` — no `[dependencies]` entry needed. It is pure Carrot and needs nothing beyond the
compiler and `std` (percent-encoding and Unicode helpers).

## Quick start

```carrot
use url.{Url}

fn main() {
    // Parsing canonicalizes: scheme and host fold case, the default port drops, dot segments resolve,
    // and non-ASCII bytes percent-encode.
    let u = Url.parse("HTTPS://User:Pw@Example.COM:443/a/../b?x=1#frag").unwrap()
    println("href:     {}", u.href())
    println("host:     {} (port {})", u.host(), u.port_text())
    println("pathname: {}", u.pathname())
    println("query x:  {}", u.get_query("x").unwrap())

    // Resolution against a base, as a browser resolves a link or a Location header.
    let base = Url.parse("http://example.com/docs/guide/page").unwrap()
    println("join:     {}", base.join("../index").unwrap().href())

    // Setters percent-encode and refuse what the Standard refuses.
    let mut v = Url.parse("http://example.com/search").unwrap()
    v.set_query("q", "carrot lang")
    v.append_query("page", "2")
    v.set_hash("results")
    println("built:    {}", v.href())
}
```

Save it as `main.ct` and run it with `carrot run main.ct`.

## What is in the package

- **Parsing** (`Url.parse`, `Url.parse_with_base`, `Url.can_parse`, `Url.join`): the basic URL parser.
  Leading/trailing C0 controls and spaces are trimmed, tab/newline characters are removed, and the state
  machine runs to a URL record or a `UrlError`. Special schemes (`ftp`, `file`, `http`, `https`, `ws`,
  `wss`) parse a host; others take an opaque host or an opaque path (`mailto:a@example.com`).
- **Accessors:** `scheme`, `protocol`, `username`, `password`, `includes_credentials`, `hostname`, `host`,
  `port`, `port_text`, `effective_port`, `default_port`, `is_special`, `pathname`, `path_segments`
  (`None` for an opaque path), `is_opaque_path`, `query`, `search`, `fragment`, `hash`, `href`,
  `href_without_fragment`, `origin`, and `same_origin`, mirroring the browser attributes.
- **Setters:** `set_scheme`, `set_username`, `set_password`, `set_host`, `set_hostname`, `set_port`,
  `set_pathname`, `set_path_segments`, `set_search`, `set_hash` — each runs the parser with the matching
  state override on a copy and returns whether the value was applied. `set_href` replaces the URL and
  returns the parse result.
- **Hosts:** domains through IDNA (UTS #46: mapping table, NFC normalization, punycode labels — see
  `spec/url.md` URL8 for the profile and its stated approximations), IPv4 in all its one-to-four-part
  octal/hex forms, IPv6 with `::` compression, and opaque hosts for non-special schemes.
- **Forms:** `parse_form` / `serialize_form` for `application/x-www-form-urlencoded`, and `SearchParams`,
  the ordered pair list. On a `Url`, `query_pairs`, `get_query`, `get_all_query`, `has_query`, `set_query`,
  `append_query`, `delete_query`, `delete_query_value`, and `sort_query` read and rewrite the query;
  `search_params` snapshots it and `set_search_params` writes it back.
- **Domains and punycode:** `domain_to_ascii`, `domain_to_unicode`, `punycode_encode`, `punycode_decode`
  (RFC 3492).

## Serialization

`Url` serializes as its `href` text and deserializes by parsing it, through the `std.serialize` framework:

```carrot
use json
use url.Url

struct Link: Serialize, Deserialize {
    target: Url,
}

fn main() {
    let link = Link { target: Url.parse("https://example.com/?a=1").unwrap() }
    let text = json.to_string(&link).unwrap()
    println("{}", text)
    let back = json.from_str<Link>(text.as_str()).unwrap()
    println("{}", back.target.hostname())
}
```

## Notes

- The parser never fails twice: the first `UrlError` is the answer, and its variant (`InvalidUrl`,
  `InvalidHost`, `InvalidPort`, `RelativeWithoutBase`) says which component refused the input.
- Validation errors are not failures (URL1): `http://example.com/a b` parses to `/a%20b`. Inputs that
  could confuse a human about the host (controls in a domain, a missing host for `http`) do fail.
- The `http` package keeps its own `http.Url` for request lines; this package is the general parser the
  Standard defines, for programs that need components, setters, or non-HTTP schemes.

## Verification

`carrot_test_driver check_url` runs the package's unit and doc tests in debug and release, builds a
program with `use url`, and runs it over the Web Platform Tests cases in `tests/url/urltestdata.json`
(987 cases: href and every component field, plus every expected failure). Run it with
`target/carrot_test_driver check_url`.

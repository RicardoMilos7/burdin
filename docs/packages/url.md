# url

WHATWG URLs: the parser, serializer, and components of the URL Standard, with IDNA/punycode hosts, IPv4 and IPv6 hosts, relative resolution, and the `application/x-www-form-urlencoded` format, in pure Carrot (issue #547).

Version `0.1.0`. Use it with `use url`; it is an official package, so `carrot.toml` needs no entry for it. The package's own guide is [`packages/url/README.md`](../../packages/url/README.md), and its decisions are in [`spec/url.md`](../../spec/url.md).

## Requirements

Nothing beyond the compiler and `std` (percent-encoding and the Unicode helpers).

## Worked example

Parses a URL, resolves a reference against it, and builds a query with the pair accessors.

```carrot
use url.{Url}

fn main() {
    let u = Url.parse("HTTPS://User:Pw@Example.COM:443/a/../b?x=1#frag").unwrap()
    println("href:     {}", u.href())
    println("hostname: {}", u.hostname())

    let base = Url.parse("http://example.com/docs/guide/page").unwrap()
    println("join:     {}", base.join("../index").unwrap().href())

    let mut v = Url.parse("http://example.com/search").unwrap()
    v.set_query("q", "carrot lang")
    v.append_query("page", "2")
    println("built:    {}", v.href())
}
```

Save it as `main.ct` and run it with `carrot run main.ct`, or copy the body into a package that declares `use url`. Every public item's doc comment is a runnable example, checked by `carrot test --doc`.

## Surface

Every public item and public method, in source order. Names are shown as `carrot doc` shows them: an item is `module.Name`, and the package root re-exports the main ones (`use url.{Url, SearchParams, UrlError}`), so they are also reached from the root. Each row's summary is the first sentence of the item's doc comment; the full text and the examples are on the generated site.

| Item | Signature | Summary |
| --- | --- | --- |
| `errors.UrlError` | `error enum UrlError : Clone, Eq, Debug` | An error from parsing a URL, a host, or a port. |
| `form.parse_form` | `fn parse_form(text: str): List<(String, String)>` | Parses an `application/x-www-form-urlencoded` string into name-value pairs, in order: fields split on `&`, each field splits on its first `=`, a missing `=` means an empty value, and empty fields (from a leading, trailing, or doubled `&`) are skipped. |
| `form.serialize_form` | `fn serialize_form(pairs: &List<(String, String)>): String` | Serializes name-value pairs as `application/x-www-form-urlencoded`: each name and value is percent-encoded with the form set (space as `+`), joined as `name=value` with `&`. |
| `form.SearchParams` | `struct SearchParams : Clone, Eq, Debug` | An ordered list of query name-value pairs, as `URLSearchParams` holds them. |
| `form.SearchParams.new` | `fn new(): SearchParams` | An empty parameter list. |
| `form.SearchParams.parse` | `fn parse(text: str): SearchParams` | Parses a form string (a leading `?` is removed first, as the `URLSearchParams` constructor does). |
| `form.SearchParams.from_pairs` | `fn from_pairs(pairs: List<(String, String)>): SearchParams` | A parameter list from pairs, in order. |
| `form.SearchParams.pairs` | `fn pairs(&self): List<(String, String)>` | The pairs, in order. |
| `form.SearchParams.size` | `fn size(&self): usize` | How many pairs there are. |
| `form.SearchParams.is_empty` | `fn is_empty(&self): bool` | Whether there are no pairs. |
| `form.SearchParams.get` | `fn get(&self, name: str): Option<String>` | The value of the first pair named `name`, or `None`. |
| `form.SearchParams.get_all` | `fn get_all(&self, name: str): List<String>` | The values of every pair named `name`, in order. |
| `form.SearchParams.has` | `fn has(&self, name: str): bool` | Whether a pair named `name` is present. |
| `form.SearchParams.has_value` | `fn has_value(&self, name: str, value: str): bool` | Whether a pair (`name`, `value`) is present. |
| `form.SearchParams.append` | `fn append(&mut self, name: str, value: str)` | Appends (`name`, `value`) at the end. |
| `form.SearchParams.set` | `fn set(&mut self, name: str, value: str)` | Sets the first pair named `name` to `value` and removes the others; appends when there is none. |
| `form.SearchParams.delete` | `fn delete(&mut self, name: str): bool` | Removes every pair named `name`. |
| `form.SearchParams.delete_value` | `fn delete_value(&mut self, name: str, value: str): bool` | Removes every pair (`name`, `value`). |
| `form.SearchParams.sort` | `fn sort(&mut self)` | Sorts the pairs by name, keeping the order of pairs with the same name (a stable sort). |
| `form.SearchParams.to_string` | `fn to_string(&self): String` | The pairs serialized as `application/x-www-form-urlencoded`. |
| `host.Host` | `enum Host : Clone, Eq, Debug` | A URL host: a domain, an IPv4 or IPv6 address, an opaque host, or the empty host. |
| `host.punycode_encode` | `fn punycode_encode(text: str): Result<String, UrlError>` | Encodes `text` as punycode (RFC 3492, without any `xn--` prefix). |
| `host.punycode_decode` | `fn punycode_decode(text: str): Result<String, UrlError>` | Decodes punycode `text` (RFC 3492, without any `xn--` prefix) back to text. |
| `host.domain_to_ascii` | `fn domain_to_ascii(domain: str): Result<String, UrlError>` | The domain-to-ASCII algorithm (spec/url.md, URL8): IDNA processing with CheckHyphens off, CheckBidi and CheckJoiners on, STD3 rules off, non-transitional processing, and no DNS-length verification. |
| `host.domain_to_unicode` | `fn domain_to_unicode(domain: str): String` | The domain-to-Unicode algorithm: `xn--` labels are decoded, and a domain whose labels do not round-trip is returned as it is. |
| `idnatable.IdnaMapped` | `enum IdnaMapped : Clone, Debug` | How the IDNA mapping table treats one code point. |
| `url.Url` | `struct Url : Clone, Eq, Debug` | A parsed URL, as the URL Standard's URL record: sure, piece by piece (`spec/url.md`). |
| `url.Url.parse` | `fn parse(text: str): Result<Url, UrlError>` | Parses `text` as an absolute URL (the URL Standard's basic parser with no base: scheme-relative and relative references fail). |
| `url.Url.parse_with_base` | `fn parse_with_base(text: str, base: &Url): Result<Url, UrlError>` | Parses `text` as a URL reference resolved against `base` (relative references, `//host`, `?query`, `#fragment`, and absolute URLs all follow the Standard). |
| `url.Url.can_parse` | `fn can_parse(text: str): bool` | Whether `text` parses as an absolute URL. |
| `url.Url.join` | `fn join(&self, reference: str): Result<Url, UrlError>` | Resolves the reference `reference` against this URL. |
| `url.Url.set_href` | `fn set_href(&mut self, text: str): Result<(), UrlError>` | Replaces this URL with the parse of `text` (which must be absolute). |
| `url.Url.scheme` | `fn scheme(&self): str` | The scheme, lowercased, without the colon: `https`. |
| `url.Url.protocol` | `fn protocol(&self): String` | The scheme with its colon, as the `protocol` attribute gives it: `https:`. |
| `url.Url.set_scheme` | `fn set_scheme(&mut self, value: str): bool` | Sets the scheme (the value is read with a trailing colon, as the `protocol` setter reads it). |
| `url.Url.username` | `fn username(&self): str` | The username, percent-encoded as in the serialization (empty when there is none). |
| `url.Url.password` | `fn password(&self): str` | The password, percent-encoded as in the serialization (empty when there is none). |
| `url.Url.includes_credentials` | `fn includes_credentials(&self): bool` | Whether the URL has a username or a password. |
| `url.Url.set_username` | `fn set_username(&mut self, value: str): bool` | Sets the username, percent-encoding it with the userinfo set. |
| `url.Url.set_password` | `fn set_password(&mut self, value: str): bool` | Sets the password, percent-encoding it with the userinfo set. |
| `url.Url.hostname` | `fn hostname(&self): String` | The host, serialized (an IPv6 host keeps its brackets), or empty for a null or empty host. |
| `url.Url.host` | `fn host(&self): String` | The host with its port when the port is set: `example.com:8443` (the `host` attribute). |
| `url.Url.set_host` | `fn set_host(&mut self, value: str): bool` | Sets the host and port from a host string (`name`, `name:port`, or `[v6]:port`), as the `host` setter reads it. |
| `url.Url.set_hostname` | `fn set_hostname(&mut self, value: str): bool` | Sets only the host (a port in the value is rejected), as the `hostname` setter reads it. |
| `url.Url.port` | `fn port(&self): Option<u16>` | The port, or `None` when the URL names none or names its scheme's default port. |
| `url.Url.port_text` | `fn port_text(&self): String` | The port as text: `8080`, or empty when there is none (the `port` attribute). |
| `url.Url.set_port` | `fn set_port(&mut self, value: str): bool` | Sets the port from its text form. |
| `url.Url.effective_port` | `fn effective_port(&self): Option<u16>` | The port a connection uses: the explicit port, or the scheme's default (`80` for `http`). |
| `url.Url.is_special` | `fn is_special(&self): bool` | Whether the scheme is a special scheme (`ftp`, `file`, `http`, `https`, `ws`, `wss`). |
| `url.Url.default_port` | `fn default_port(&self): Option<u16>` | The scheme's default port, if it has one. |
| `url.Url.is_opaque_path` | `fn is_opaque_path(&self): bool` | Whether the path is opaque (a single path string, as in `mailto:a@example.com`). |
| `url.Url.pathname` | `fn pathname(&self): String` | The path as it serializes: `/a/b` for a segmented path; the opaque string itself when opaque. |
| `url.Url.path_segments` | `fn path_segments(&self): Option<List<String>>` | The path segments (already percent-encoded), or `None` for an opaque path. |
| `url.Url.set_path_segments` | `fn set_path_segments(&mut self, segments: List<String>): bool` | Replaces the path segments. |
| `url.Url.set_pathname` | `fn set_pathname(&mut self, value: str): bool` | Sets the path from a pathname string, as the `pathname` setter reads it (dot segments resolve, a leading `/` is honored). |
| `url.Url.query` | `fn query(&self): Option<String>` | The query string without its `?`, or `None` when the URL has none. |
| `url.Url.search` | `fn search(&self): String` | The query with its `?`, or empty when the query is null or empty (the `search` attribute). |
| `url.Url.set_search` | `fn set_search(&mut self, value: str): bool` | Sets the query from a search string (one leading `?` is removed). |
| `url.Url.fragment` | `fn fragment(&self): Option<String>` | The fragment without its `#`, or `None` when the URL has none. |
| `url.Url.hash` | `fn hash(&self): String` | The fragment with its `#`, or empty when the fragment is null or empty (the `hash` attribute). |
| `url.Url.set_hash` | `fn set_hash(&mut self, value: str): bool` | Sets the fragment from a hash string (one leading `#` is removed). |
| `url.Url.href` | `fn href(&self): String` | The URL serialized: scheme, authority, path, query, and fragment. |
| `url.Url.href_without_fragment` | `fn href_without_fragment(&self): String` | The serialization without its fragment. |
| `url.Url.origin` | `fn origin(&self): String` | The origin, serialized: `scheme://host[:port]` for the tuple-origin schemes, delegating for `blob:`, and `null` (an opaque origin) for everything else, including `file:`. |
| `url.Url.same_origin` | `fn same_origin(&self, other: &Url): bool` | Whether the two URLs have the same origin. |
| `url.Url.query_pairs` | `fn query_pairs(&self): List<(String, String)>` | The query pairs, form-parsed from the query string, in order (empty when there is no query). |
| `url.Url.get_query` | `fn get_query(&self, name: str): Option<String>` | The value of the first query pair named `name` (form-decoded), or `None`. |
| `url.Url.get_all_query` | `fn get_all_query(&self, name: str): List<String>` | The values of every query pair named `name`, in order. |
| `url.Url.has_query` | `fn has_query(&self, name: str): bool` | Whether a query pair named `name` is present. |
| `url.Url.search_params` | `fn search_params(&self): SearchParams` | The query as a `SearchParams` snapshot. |
| `url.Url.set_search_params` | `fn set_search_params(&mut self, params: &SearchParams)` | Replaces the query with `params`, serialized as a form string (an empty list clears the query). |
| `url.Url.set_query` | `fn set_query(&mut self, name: str, value: str)` | Sets the first pair named `name` to `value` and removes the others (form-encoded on write-back). |
| `url.Url.append_query` | `fn append_query(&mut self, name: str, value: str)` | Appends a (`name`, `value`) pair to the query. |
| `url.Url.delete_query` | `fn delete_query(&mut self, name: str): bool` | Removes every query pair named `name`. |
| `url.Url.delete_query_value` | `fn delete_query_value(&mut self, name: str, value: str): bool` | Removes every query pair (`name`, `value`). |
| `url.Url.sort_query` | `fn sort_query(&mut self)` | Sorts the query pairs by name (stable), rewriting the query as a form string. |

## Verification

`carrot_test_driver check_url` runs the package's unit and doc tests in debug and release, builds a program with `use url`, and runs it over every case in `tests/url/urltestdata.json` (the Web Platform Tests urltestdata cases: 987 at the time of writing), checking the href and every component field each case gives, and that every failure case fails. Run it with `target/carrot_test_driver check_url`.

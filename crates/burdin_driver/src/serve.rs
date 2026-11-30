//! `burdin doc --serve` and `burdin std`: a small static file server for a documentation site (`spec/doc.md`, DC26).
//!
//! It listens on `127.0.0.1` only, answers `GET` and `HEAD` with the files under one directory, and never leaves that
//! directory. Each connection gets its own thread and one request; the server runs until the process is stopped.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

/// The longest request head the server reads; a longer one is refused.
const MAX_HEAD: usize = 16 * 1024;

/// Serves `root` on `127.0.0.1:port` (`0`: a free port the system picks) until the process is stopped. With `open`,
/// the address is opened in the default browser. Returns only when the server cannot start (exit status 1).
pub(crate) fn serve(root: &Path, port: u16, open: bool) -> ExitCode {
    let root = match root.canonicalize() {
        Ok(root) => root,
        Err(e) => {
            eprintln!("error: cannot serve {}: {e}", root.display());
            return ExitCode::from(1);
        }
    };
    let listener = match TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port))) {
        Ok(listener) => listener,
        Err(e) => {
            eprintln!("error: cannot listen on 127.0.0.1:{port}: {e}");
            return ExitCode::from(1);
        }
    };
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(port);
    let url = format!("http://127.0.0.1:{port}/");
    eprintln!("doc: serving {} at {url}", crate::source_path_text(&root));
    eprintln!("doc: press Ctrl-C to stop");
    let _ = std::io::stderr().flush();
    if open {
        open_browser(&url);
    }
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let root = root.clone();
        std::thread::spawn(move || {
            let _ = handle(stream, &root);
        });
    }
    ExitCode::SUCCESS
}

/// Opens `url` in the default browser; a failure is a warning, the server goes on.
fn open_browser(url: &str) {
    let mut command = if cfg!(windows) {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", ""]);
        c
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else {
        std::process::Command::new("xdg-open")
    };
    command.arg(url).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null());
    command.stderr(std::process::Stdio::null());
    if let Err(e) = command.spawn() {
        eprintln!("warning: cannot open a browser ({e}); open {url} yourself");
    }
}

/// Answers one request on `stream`.
fn handle(stream: TcpStream, root: &Path) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(30)))?;
    let mut reader = BufReader::new(stream.try_clone()?).take(MAX_HEAD as u64);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    // The rest of the head is read and ignored: the server needs only the method and the path.
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" || line == "\n" {
            break;
        }
    }
    let response = respond(&request_line, root);
    write_response(stream, response)
}

/// What the server sends back for one request.
#[derive(Debug, PartialEq, Eq)]
struct Response {
    status: u16,
    reason: &'static str,
    content_type: &'static str,
    /// An extra header line, such as `Location` for a redirect.
    header: Option<String>,
    body: Vec<u8>,
    /// `HEAD`: the headers describe the body, but it is not sent.
    head_only: bool,
}

fn error(status: u16, reason: &'static str) -> Response {
    Response {
        status,
        reason,
        content_type: "text/plain; charset=utf-8",
        header: None,
        body: format!("{status} {reason}\n").into_bytes(),
        head_only: false,
    }
}

/// The response to `request_line` (`GET /path HTTP/1.1`), from the files under `root` (canonical).
fn respond(request_line: &str, root: &Path) -> Response {
    let mut words = request_line.split_whitespace();
    let (Some(method), Some(target)) = (words.next(), words.next()) else {
        return error(400, "Bad Request");
    };
    let head_only = match method {
        "GET" => false,
        "HEAD" => true,
        _ => {
            let mut response = error(405, "Method Not Allowed");
            response.header = Some("Allow: GET, HEAD".to_string());
            return response;
        }
    };
    let mut response = match resolve(root, target) {
        Resolved::File(path) => match std::fs::read(&path) {
            Ok(body) => Response {
                status: 200,
                reason: "OK",
                content_type: content_type(&path),
                header: None,
                body,
                head_only: false,
            },
            Err(_) => error(404, "Not Found"),
        },
        Resolved::Redirect(location) => {
            let mut response = error(301, "Moved Permanently");
            response.header = Some(format!("Location: {location}"));
            response
        }
        Resolved::NotFound => error(404, "Not Found"),
        Resolved::Bad => error(400, "Bad Request"),
    };
    response.head_only = head_only;
    response
}

#[derive(Debug, PartialEq, Eq)]
enum Resolved {
    File(PathBuf),
    /// A directory named without its trailing `/`: the browser is sent to the name with it, so the relative links of
    /// its `index.html` resolve against the directory.
    Redirect(String),
    NotFound,
    Bad,
}

/// The file `target` (a request path, percent-encoded, with an optional query) names under `root`. A path that
/// climbs out of the root, names a hidden file, or does not decode is never served.
fn resolve(root: &Path, target: &str) -> Resolved {
    let path = target.split(['?', '#']).next().unwrap_or("");
    if !path.starts_with('/') {
        return Resolved::Bad;
    }
    let Some(decoded) = percent_decode(path) else { return Resolved::Bad };
    if decoded.contains('\0') || decoded.contains('\\') {
        return Resolved::Bad;
    }
    let mut file = root.to_path_buf();
    for segment in decoded.split('/').filter(|s| !s.is_empty()) {
        // `.burdin-doc` and any other dot file are not part of the site; `.` and `..` never climb.
        if segment.starts_with('.') {
            return Resolved::NotFound;
        }
        let mut components = Path::new(segment).components();
        match (components.next(), components.next()) {
            (Some(Component::Normal(_)), None) => file.push(segment),
            _ => return Resolved::Bad,
        }
    }
    if file.is_dir() {
        if !decoded.ends_with('/') {
            return Resolved::Redirect(format!("{path}/"));
        }
        file.push("index.html");
    }
    // A link inside the site could point anywhere; only what is really under the root is served.
    match file.canonicalize() {
        Ok(real) if real.starts_with(root) && real.is_file() => Resolved::File(real),
        _ => Resolved::NotFound,
    }
}

/// Decodes `%XX` escapes; `None` when an escape is malformed or the result is not UTF-8.
fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The `Content-Type` of a file, from its extension.
fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "txt" | "md" | "bd" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn write_response(mut stream: TcpStream, response: Response) -> std::io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n",
        response.status,
        response.reason,
        response.content_type,
        response.body.len()
    );
    if let Some(header) = &response.header {
        head.push_str(header);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    if !response.head_only {
        stream.write_all(&response.body)?;
    }
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site() -> crate::TempDir {
        let dir = crate::TempDir::new().unwrap();
        std::fs::create_dir(dir.path.join("iter")).unwrap();
        std::fs::write(dir.path.join("index.html"), "<h1>root</h1>").unwrap();
        std::fs::write(dir.path.join("iter").join("index.html"), "<h1>iter</h1>").unwrap();
        std::fs::write(dir.path.join("search-index.js"), "var x;").unwrap();
        std::fs::write(dir.path.join(".burdin-doc"), "index.html\n").unwrap();
        dir
    }

    #[test]
    fn resolves_files_and_directories() {
        let dir = site();
        let root = dir.path.canonicalize().unwrap();
        assert_eq!(resolve(&root, "/"), Resolved::File(root.join("index.html")));
        assert_eq!(resolve(&root, "/index.html?q=1"), Resolved::File(root.join("index.html")));
        assert_eq!(resolve(&root, "/iter/"), Resolved::File(root.join("iter").join("index.html")));
        assert_eq!(resolve(&root, "/iter"), Resolved::Redirect("/iter/".to_string()));
        assert_eq!(resolve(&root, "/search%2Dindex.js"), Resolved::File(root.join("search-index.js")));
        assert_eq!(resolve(&root, "/missing.html"), Resolved::NotFound);
    }

    #[test]
    fn never_leaves_the_root() {
        let dir = site();
        let root = dir.path.canonicalize().unwrap();
        assert_eq!(resolve(&root, "/../etc/passwd"), Resolved::NotFound);
        assert_eq!(resolve(&root, "/%2e%2e/etc/passwd"), Resolved::NotFound);
        assert_eq!(resolve(&root, "/iter/..%2f..%2fx"), Resolved::NotFound);
        assert_eq!(resolve(&root, "/.burdin-doc"), Resolved::NotFound);
        assert_eq!(resolve(&root, "/a%5c..%5cb"), Resolved::Bad);
        assert_eq!(resolve(&root, "/%zz"), Resolved::Bad);
        assert_eq!(resolve(&root, "relative"), Resolved::Bad);
    }

    #[test]
    fn answers_get_and_head_only() {
        let dir = site();
        let root = dir.path.canonicalize().unwrap();
        let get = respond("GET / HTTP/1.1\r\n", &root);
        assert_eq!(
            (get.status, get.content_type, get.body.as_slice()),
            (200, "text/html; charset=utf-8", &b"<h1>root</h1>"[..])
        );
        let head = respond("HEAD /search-index.js HTTP/1.1\r\n", &root);
        assert!(head.head_only && head.status == 200 && head.content_type.starts_with("text/javascript"));
        assert_eq!(respond("POST / HTTP/1.1\r\n", &root).status, 405);
        assert_eq!(respond("\r\n", &root).status, 400);
        assert_eq!(respond("GET /nope HTTP/1.1\r\n", &root).status, 404);
    }
}

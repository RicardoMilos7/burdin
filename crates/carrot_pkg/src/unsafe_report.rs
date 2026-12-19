//! Per-dependency unsafe and foreign-code report (`carrot audit --unsafe`, issue #637).

use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

use carrot_diag::{Diagnostics, FileId};
use carrot_syntax::{lexer, token::TokenKind};

use carrot_query::lockfile::{self, Lockfile};

/// Unsafe & foreign-code counts for one package.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackageUnsafeStats {
    pub package: String,
    pub version: Option<String>,
    pub reachable: bool,
    pub unsafe_blocks: usize,
    pub raw_pointer_ops: usize,
    pub extern_c_decls: usize,
    pub native_libs: Vec<String>,
    pub has_build_script: bool,
    pub build_grants: Vec<String>,
}

/// Full `--unsafe` report across the dependency graph.
#[derive(Clone, Debug, Default)]
pub struct UnsafeReport {
    pub packages: Vec<PackageUnsafeStats>,
}

impl UnsafeReport {
    pub fn format_human(&self) -> String {
        let mut out = String::new();
        out.push_str("package              version    reach  unsafe  raw-ptr  extern-C  native-libs  build.ct\n");
        out.push_str("-----------------------------------------------------------------------------------------\n");
        let mut tot_unsafe = 0usize;
        let mut tot_raw = 0usize;
        let mut tot_extern = 0usize;
        for p in &self.packages {
            tot_unsafe += p.unsafe_blocks;
            tot_raw += p.raw_pointer_ops;
            tot_extern += p.extern_c_decls;
            let ver = p.version.as_deref().unwrap_or("-");
            let reach = if p.reachable { "yes" } else { "no" };
            let libs = if p.native_libs.is_empty() { "-".to_string() } else { p.native_libs.join(",") };
            let build = if p.has_build_script {
                if p.build_grants.is_empty() {
                    "yes".to_string()
                } else {
                    format!("yes ({})", p.build_grants.join(","))
                }
            } else {
                "no".to_string()
            };
            out.push_str(&format!(
                "{:<20} {:<10} {:<6} {:<7} {:<8} {:<9} {:<12} {}\n",
                p.package, ver, reach, p.unsafe_blocks, p.raw_pointer_ops, p.extern_c_decls, libs, build
            ));
        }
        out.push_str("-----------------------------------------------------------------------------------------\n");
        out.push_str(&format!(
            "total ({} packages): unsafe={}, raw-ptr={}, extern-C={}\n",
            self.packages.len(),
            tot_unsafe,
            tot_raw,
            tot_extern
        ));
        out
    }

    pub fn format_json(&self) -> String {
        let items: Vec<String> = self
            .packages
            .iter()
            .map(|p| {
                let libs: Vec<String> = p.native_libs.iter().map(|s| json_str(s)).collect();
                let grants: Vec<String> = p.build_grants.iter().map(|s| json_str(s)).collect();
                format!(
                    "{{\"package\":{},\"version\":{},\"reachable\":{},\"unsafe_blocks\":{},\"raw_pointer_ops\":{},\"extern_c_decls\":{},\"native_libs\":[{}],\"has_build_script\":{},\"build_grants\":[{}]}}",
                    json_str(&p.package),
                    p.version.as_deref().map(json_str).unwrap_or_else(|| "null".to_string()),
                    p.reachable,
                    p.unsafe_blocks,
                    p.raw_pointer_ops,
                    p.extern_c_decls,
                    libs.join(","),
                    p.has_build_script,
                    grants.join(","),
                )
            })
            .collect();
        format!("{{\"packages\":[{}]}}", items.join(","))
    }
}

fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Scan a Carrot source file for `unsafe`, raw-pointer operations, and C ABI groups/signatures.
/// The `extern_c_decls` report field retains its JSON name, but scans the current `c` spelling.
/// Foreign syntax is token-scanned so comments, strings, and ordinary identifiers named `c` do not count.
pub fn scan_carrot_source(src: &str) -> (usize, usize, usize) {
    let mut unsafe_blocks = 0usize;
    let mut raw_ptrs = 0usize;
    let mut diags = Diagnostics::default();
    let lexed = lexer::lex(FileId(0), src, &mut diags);
    let tokens = &lexed.tokens;
    let extern_c = tokens
        .iter()
        .enumerate()
        .filter(|(i, token)| {
            if !matches!(&token.kind, TokenKind::Ident(name) if name == "c")
                || (*i > 0 && tokens[*i - 1].kind == TokenKind::Dot)
            {
                return false;
            }
            let mut j = *i + 1;
            while let Some(token) = tokens.get(j) {
                match &token.kind {
                    TokenKind::Priv | TokenKind::Unsafe => j += 1,
                    TokenKind::Ident(name) if name == "blocking" => j += 1,
                    _ => break,
                }
            }
            tokens.get(j).is_some_and(|t| matches!(t.kind, TokenKind::LBrace | TokenKind::Fn))
        })
        .count();

    for raw_line in src.lines() {
        let line = raw_line.split("//").next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.contains("unsafe ") || line.contains("unsafe{") {
            unsafe_blocks += 1;
        }
        if line.contains("*const")
            || line.contains("*mut")
            || line.contains(".as_ptr(")
            || line.contains(".as_mut_ptr(")
        {
            raw_ptrs += 1;
        }
    }
    (unsafe_blocks, raw_ptrs, extern_c)
}

/// Scan a package directory for unsafe/foreign-code metrics.
pub fn scan_package_dir(pkg_dir: &Path, stats: &mut PackageUnsafeStats) {
    if pkg_dir.join("build.ct").exists() {
        stats.has_build_script = true;
    }
    if let Ok(manifest) = fs::read_to_string(pkg_dir.join("carrot.toml")) {
        let mut section = String::new();
        for raw_line in manifest.lines() {
            let line = raw_line.trim();
            if line.starts_with('[') && line.ends_with(']') {
                section = line[1..line.len() - 1].trim().to_string();
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                let k = k.trim();
                let v = v.trim().trim_matches('"');
                if section == "link" && k == "libs" {
                    for lib in v.trim_matches(&['[', ']'][..]).split(',') {
                        let lib = lib.trim().trim_matches('"');
                        if !lib.is_empty() {
                            stats.native_libs.push(lib.to_string());
                        }
                    }
                } else if section == "build-dependencies" && !k.is_empty() {
                    stats.build_grants.push(k.to_string());
                }
            }
        }
    }

    let src_dir = pkg_dir.join("src");
    if src_dir.is_dir() {
        let mut files = Vec::new();
        collect_ct_files(&src_dir, &mut files);
        for file in files {
            if let Ok(text) = fs::read_to_string(&file) {
                let (u, r, e) = scan_carrot_source(&text);
                stats.unsafe_blocks += u;
                stats.raw_pointer_ops += r;
                stats.extern_c_decls += e;
            }
        }
    }
}

fn collect_ct_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_ct_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "ct") {
            out.push(path);
        }
    }
}

/// Compute reachable packages from the root package in `dir` and scan all locked packages.
pub fn audit_unsafe(dir: &Path) -> Result<UnsafeReport, String> {
    let lock = lockfile::read(dir)?.ok_or_else(|| format!("no carrot.lock found in {}", dir.display()))?;
    let root_name = read_package_name(dir);
    let reachable = compute_reachable(&lock, root_name.as_deref());

    let mut packages = Vec::new();
    for pkg in &lock.packages {
        let mut stats = PackageUnsafeStats {
            package: pkg.name.clone(),
            version: pkg.version.clone(),
            reachable: reachable.contains(&pkg.name),
            ..Default::default()
        };
        if Some(pkg.name.as_str()) == root_name.as_deref() {
            scan_package_dir(dir, &mut stats);
        } else if let Some(git) = &pkg.git
            && let Ok(checkout) = lockfile::git_checkout_dir(&git.url, &git.commit)
            && let Ok(pkg_dir) = lockfile::git_package_dir(&checkout, git.subdir.as_deref())
        {
            scan_package_dir(&pkg_dir, &mut stats);
        }
        packages.push(stats);
    }

    Ok(UnsafeReport { packages })
}

fn read_package_name(dir: &Path) -> Option<String> {
    let text = fs::read_to_string(dir.join("carrot.toml")).ok()?;
    let mut in_pkg = false;
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_pkg = line == "[package]";
            continue;
        }
        if in_pkg
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == "name"
        {
            return Some(v.trim().trim_matches('"').to_string());
        }
    }
    None
}

fn compute_reachable(lock: &Lockfile, root_name: Option<&str>) -> HashSet<String> {
    let mut reachable = HashSet::new();
    let Some(root) = root_name else {
        return reachable;
    };
    let mut queue = VecDeque::new();
    queue.push_back(root.to_string());
    reachable.insert(root.to_string());
    while let Some(cur) = queue.pop_front() {
        if let Some(pkg) = lock.package(&cur) {
            for dep in &pkg.dependencies {
                if reachable.insert(dep.clone()) {
                    queue.push_back(dep.clone());
                }
            }
        }
    }
    reachable
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_unsafe_raw_ptr_and_extern_c() {
        let src = r#"
c {
    fn puts(s: *const u8): i32
}
fn demo() {
    let p = buf.as_ptr()
    unsafe {
        puts(p)
    }
}
"#;
        let (u, r, e) = scan_carrot_source(src);
        assert_eq!(u, 1);
        assert_eq!(r, 2);
        assert_eq!(e, 1);
    }
    #[test]
    fn scans_c_groups_and_signatures_without_counting_ordinary_c_names_or_text() {
        let source = r#"
// c { fn ignored() }
/* c fn ignored_too() */
let c = 1
let abc = c + 1
let description = "c fn example()"
fn ordinary(c: i32) { c.to_string() }
c /* comment before the declaration */ {
    fn from_c()
}
priv c blocking fn read(): i32
c fn exported(): i32 { 42 }
type Callback = c fn(i32): i32
"#;
        let (_, _, count) = scan_carrot_source(source);
        assert_eq!(count, 4);
        assert_eq!(scan_carrot_source("let c = value\nlet s = c\"literal\"\n").2, 0);
    }
}

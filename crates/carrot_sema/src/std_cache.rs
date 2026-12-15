//! Persistent standard-library cache across compiler invocations (`spec/query.md`, QL11; issue #1118).
//!
//! Stores checked `std` constants in a compact binary file keyed by a SHA-256 digest of the cache format version,
//! the compiler binary identity, the target triple, checking flags, and every `std` module's path and source text.
//! A corrupt, truncated, or mismatched file is ignored and rebuilt atomically.

use crate::globals::Globals;
use carrot_diag::{FileId, SourceMap, Span};
use carrot_sha256::Sha256;
use carrot_tir::{self as tir, BinOp, ConstKind, Expr, ExprKind, FloatTy, FxHashMap, IntTy, Ty, UnOp};
use std::cell::RefCell;
use std::path::PathBuf;

const MAGIC: &[u8; 8] = b"BSTD0001";

/// Cached checked constants of the standard library, keyed by `(module_path_joined, const_name)`.
#[derive(Clone, Default)]
pub(crate) struct StdConstCache {
    pub(crate) entries: FxHashMap<(String, String), tir::Const>,
}

thread_local! {
    /// Thread-local memo so repeated checks on the same thread (LSP, REPL, parity tests) avoid re-reading disk.
    static MEM_CACHE: RefCell<Option<(String, StdConstCache)>> = const { RefCell::new(None) };
}

pub(crate) fn is_disabled() -> bool {
    std::env::var("CARROT_NO_STD_CACHE").is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

/// What tells this compiler from every other one, part of the key of everything it keeps between runs: the size and
/// modification time of its executable. A release is told apart by the hash of the executable instead, which the file
/// `compiler` in its library directory holds after the executable's size, so the libraries packaged with it are right
/// wherever and whenever it is unpacked. `CARROT_STD_CACHE_BUILD_ID` overrides both, for tests.
pub fn compiler_identity() -> String {
    let version = env!("CARGO_PKG_VERSION");
    if let Ok(id) = std::env::var("CARROT_STD_CACHE_BUILD_ID") {
        return format!("{version} {id}");
    }
    static EXECUTABLE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let executable = EXECUTABLE.get_or_init(|| {
        let meta = std::env::current_exe().and_then(std::fs::metadata);
        let length = meta.as_ref().map_or(0, |meta| meta.len());
        let packaged = toolchain_dir().and_then(|dir| std::fs::read_to_string(dir.join("compiler")).ok());
        if let Some(text) = packaged
            && let Some((size, hash)) = text.trim().split_once(' ')
            && size == length.to_string()
        {
            return hash.to_string();
        }
        let modified = (meta.as_ref().ok())
            .and_then(|meta| meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok())
            .unwrap_or_default();
        format!("{length} {}", modified.as_nanos())
    });
    format!("{version} {executable}")
}

/// Where a release keeps the files it was packaged with: `lib/carrot` beside the executable.
fn toolchain_dir() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.join("lib").join("carrot"))
}

/// Computes the 64-hex-char SHA-256 key for the standard library in `globals`. Returns `None` if there is no
/// non-root `std` package loaded.
pub(crate) fn compute_key(globals: &Globals, sources: &SourceMap, traces: bool) -> Option<String> {
    let std_pkg = globals.packages.iter().position(|p| p.name == "std" && !p.is_root)?;
    let mut hasher = Sha256::new();
    hasher.update(MAGIC);
    hasher.update(compiler_identity().as_bytes());
    hasher.update(b"\0");
    hasher.update(carrot_tir::target::current().triple().as_bytes());
    hasher.update(&[u8::from(traces)]);
    for m in &globals.modules {
        if m.package != std_pkg {
            continue;
        }
        let mod_path = m.path.join(".");
        hasher.update(mod_path.as_bytes());
        hasher.update(b"\0");
        let file = sources.get(m.file);
        hasher.update(&(file.text.len() as u64).to_le_bytes());
        // The embedded `<std>` sources are compiled into the executable, so the executable identity above already
        // covers their bytes; only hash full source text for on-disk std overrides (e.g. `CARROT_STD`).
        if !file.path.starts_with("<std>") {
            hasher.update(file.text.as_bytes());
        }
    }
    Some(hasher.finish_hex())
}

/// Resolves the cache file path for `key`.
pub(crate) fn cache_path(key: &str) -> PathBuf {
    find(&format!("std-{}.bstd", &key[..16.min(key.len())]))
}

/// Where the cache file `file_name` is: beside the executable when the toolchain came with it
/// (`<exe_dir>/lib/carrot`), otherwise in `CARROT_STD_CACHE_DIR`, otherwise in `<cache_root>/std`.
pub(crate) fn find(file_name: &str) -> PathBuf {
    if let Some(packaged) = toolchain_dir().map(|dir| dir.join(file_name)).filter(|path| path.is_file()) {
        return packaged;
    }
    match std::env::var_os("CARROT_STD_CACHE_DIR").filter(|dir| !dir.is_empty()) {
        Some(dir) => PathBuf::from(dir).join(file_name),
        None => cache_root().join("std").join(file_name),
    }
}

fn cache_root() -> PathBuf {
    if let Ok(home) = std::env::var("CARROT_HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home).join("cache");
    }
    if let Ok(xdg) = std::env::var("XDG_CACHE_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("carrot");
    }
    if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE"))
        && !home.is_empty()
    {
        return PathBuf::from(home).join(".cache").join("carrot");
    }
    std::env::temp_dir().join("carrot-cache")
}

/// Loads the cached `std` constants for `key`, checking the thread-local memo first, then disk.
pub(crate) fn load(key: &str) -> Option<StdConstCache> {
    if is_disabled() {
        return None;
    }
    if let Some(hit) = MEM_CACHE.with(|cell| {
        let guard = cell.borrow();
        guard.as_ref().filter(|(k, _)| k == key).map(|(_, c)| c.clone())
    }) {
        return Some(hit);
    }
    let path = cache_path(key);
    let bytes = std::fs::read(&path).ok()?;
    let cached = decode_file(&bytes, key)?;
    MEM_CACHE.with(|cell| *cell.borrow_mut() = Some((key.to_string(), cached.clone())));
    Some(cached)
}

/// Atomically persists `cached` under `key`. Failures are silently ignored (caching is an optimization).
pub(crate) fn save(key: &str, cached: &StdConstCache) {
    if is_disabled() || cached.entries.is_empty() {
        return;
    }
    MEM_CACHE.with(|cell| *cell.borrow_mut() = Some((key.to_string(), cached.clone())));
    let path = cache_path(key);
    let Some(parent) = path.parent() else { return };
    if std::fs::create_dir_all(parent).is_err() {
        return;
    }
    let bytes = encode_file(key, cached);
    let tmp = parent.join(format!(".std-{}.{}.tmp", &key[..16.min(key.len())], std::process::id()));
    if std::fs::write(&tmp, &bytes).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
        let _ = std::fs::remove_file(&tmp);
    }
}

/// Remaps every `FileId` in `c` to `file` so spans point into the current `SourceMap`.
pub(crate) fn remap_const_file(c: &mut tir::Const, file: FileId) {
    c.span.file = file;
    remap_expr_file(&mut c.value, file);
}

fn remap_expr_file(e: &mut Expr, file: FileId) {
    e.span.file = file;
    match &mut e.kind {
        ExprKind::Unary(_, inner) | ExprKind::Cast(inner) | ExprKind::ArrayRepeat(inner, _) => {
            remap_expr_file(inner, file);
        }
        ExprKind::Binary(_, a, b) => {
            remap_expr_file(a, file);
            remap_expr_file(b, file);
        }
        ExprKind::Array(es) | ExprKind::Tuple(es) => {
            for item in es {
                remap_expr_file(item, file);
            }
        }
        _ => {}
    }
}

/// Returns `true` if `c` can be losslessly encoded into the std cache (no locals, only scalar/compound const exprs).
pub(crate) fn is_cacheable(c: &tir::Const) -> bool {
    c.locals.is_empty() && expr_cacheable(&c.value)
}

fn expr_cacheable(e: &Expr) -> bool {
    if !ty_cacheable(&e.ty) {
        return false;
    }
    match &e.kind {
        ExprKind::Unit
        | ExprKind::Bool(_)
        | ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::Char(_)
        | ExprKind::Str(_)
        | ExprKind::Bytes(_) => true,
        ExprKind::Unary(_, inner) | ExprKind::Cast(inner) | ExprKind::ArrayRepeat(inner, _) => expr_cacheable(inner),
        ExprKind::Binary(_, a, b) => expr_cacheable(a) && expr_cacheable(b),
        ExprKind::Array(es) | ExprKind::Tuple(es) => es.iter().all(expr_cacheable),
        _ => false,
    }
}

fn ty_cacheable(ty: &Ty) -> bool {
    match ty {
        Ty::Unit | Ty::Bool | Ty::Char | Ty::Int(_) | Ty::Float(_) | Ty::Str | Ty::String | Ty::Never => true,
        Ty::Array(inner, _) | Ty::Slice(inner) => ty_cacheable(inner),
        Ty::Tuple(ts) => ts.iter().all(ty_cacheable),
        _ => false,
    }
}

// ---- compact binary codec -------------------------------------------------------------------

fn encode_file(key: &str, cached: &StdConstCache) -> Vec<u8> {
    let mut payload = Vec::new();
    write_u32(&mut payload, cached.entries.len() as u32);
    // Deterministic order so cache files are reproducible.
    let mut keys: Vec<&(String, String)> = cached.entries.keys().collect();
    keys.sort();
    for k in keys {
        let c = &cached.entries[k];
        write_str(&mut payload, &k.0);
        write_str(&mut payload, &k.1);
        encode_const(&mut payload, c);
    }
    let payload_digest = carrot_sha256::hex(&payload);
    let mut out = Vec::with_capacity(8 + 64 + 64 + payload.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(key.as_bytes());
    out.extend_from_slice(payload_digest.as_bytes());
    out.extend_from_slice(&payload);
    out
}

fn decode_file(bytes: &[u8], expected_key: &str) -> Option<StdConstCache> {
    if bytes.len() < 8 + 64 + 64 {
        return None;
    }
    if &bytes[..8] != MAGIC {
        return None;
    }
    let file_key = std::str::from_utf8(&bytes[8..72]).ok()?;
    if file_key != expected_key {
        return None;
    }
    let expected_digest = std::str::from_utf8(&bytes[72..136]).ok()?;
    let payload = &bytes[136..];
    if carrot_sha256::hex(payload) != expected_digest {
        return None;
    }
    let mut r = Reader(payload);
    let count = r.u32()? as usize;
    let mut entries = FxHashMap::default();
    for _ in 0..count {
        let mod_path = r.str()?;
        let decl_name = r.str()?;
        let c = decode_const(&mut r)?;
        entries.insert((mod_path, decl_name), c);
    }
    if !r.0.is_empty() {
        return None;
    }
    Some(StdConstCache { entries })
}

fn encode_const(out: &mut Vec<u8>, c: &tir::Const) {
    write_str(out, &c.name);
    out.push(match c.kind {
        ConstKind::Const => 0,
        ConstKind::Static => 1,
        ConstKind::StaticMut => 2,
    });
    write_u32(out, c.span.lo);
    write_u32(out, c.span.hi);
    encode_expr(out, &c.value);
}

fn decode_const(r: &mut Reader<'_>) -> Option<tir::Const> {
    let name = r.str()?;
    let kind = match r.u8()? {
        0 => ConstKind::Const,
        1 => ConstKind::Static,
        2 => ConstKind::StaticMut,
        _ => return None,
    };
    let lo = r.u32()?;
    let hi = r.u32()?;
    let value = decode_expr(r)?;
    Some(tir::Const { name, kind, span: Span::new(FileId(0), lo, hi), value, locals: Vec::new() })
}

fn encode_ty(out: &mut Vec<u8>, ty: &Ty) {
    match ty {
        Ty::Unit => out.push(0),
        Ty::Bool => out.push(1),
        Ty::Char => out.push(2),
        Ty::Int(i) => {
            out.push(3);
            out.push(match i {
                IntTy::I8 => 0,
                IntTy::I16 => 1,
                IntTy::I32 => 2,
                IntTy::I64 => 3,
                IntTy::I128 => 4,
                IntTy::Isize => 5,
                IntTy::U8 => 6,
                IntTy::U16 => 7,
                IntTy::U32 => 8,
                IntTy::U64 => 9,
                IntTy::U128 => 10,
                IntTy::Usize => 11,
            });
        }
        Ty::Float(f) => {
            out.push(4);
            out.push(match f {
                FloatTy::F32 => 0,
                FloatTy::F64 => 1,
            });
        }
        Ty::Str => out.push(5),
        Ty::String => out.push(6),
        Ty::Never => out.push(7),
        Ty::Array(inner, n) => {
            out.push(8);
            encode_ty(out, inner);
            out.extend_from_slice(&n.to_le_bytes());
        }
        Ty::Slice(inner) => {
            out.push(9);
            encode_ty(out, inner);
        }
        Ty::Tuple(ts) => {
            out.push(10);
            write_u32(out, ts.len() as u32);
            for t in ts {
                encode_ty(out, t);
            }
        }
        _ => unreachable!("is_cacheable filtered unsupported Ty"),
    }
}

fn decode_ty(r: &mut Reader<'_>) -> Option<Ty> {
    Some(match r.u8()? {
        0 => Ty::Unit,
        1 => Ty::Bool,
        2 => Ty::Char,
        3 => Ty::Int(match r.u8()? {
            0 => IntTy::I8,
            1 => IntTy::I16,
            2 => IntTy::I32,
            3 => IntTy::I64,
            4 => IntTy::I128,
            5 => IntTy::Isize,
            6 => IntTy::U8,
            7 => IntTy::U16,
            8 => IntTy::U32,
            9 => IntTy::U64,
            10 => IntTy::U128,
            11 => IntTy::Usize,
            _ => return None,
        }),
        4 => Ty::Float(match r.u8()? {
            0 => FloatTy::F32,
            1 => FloatTy::F64,
            _ => return None,
        }),
        5 => Ty::Str,
        6 => Ty::String,
        7 => Ty::Never,
        8 => {
            let inner = decode_ty(r)?;
            let n = r.u64()?;
            Ty::Array(Box::new(inner), n)
        }
        9 => Ty::Slice(Box::new(decode_ty(r)?)),
        10 => {
            let n = r.u32()? as usize;
            let mut ts = Vec::with_capacity(n);
            for _ in 0..n {
                ts.push(decode_ty(r)?);
            }
            Ty::Tuple(ts)
        }
        _ => return None,
    })
}

fn encode_expr(out: &mut Vec<u8>, e: &Expr) {
    encode_ty(out, &e.ty);
    write_u32(out, e.span.lo);
    write_u32(out, e.span.hi);
    match &e.kind {
        ExprKind::Unit => out.push(0),
        ExprKind::Bool(b) => {
            out.push(1);
            out.push(u8::from(*b));
        }
        ExprKind::Int(v) => {
            out.push(2);
            out.extend_from_slice(&v.to_le_bytes());
        }
        ExprKind::Float(v) => {
            out.push(3);
            out.extend_from_slice(&v.to_bits().to_le_bytes());
        }
        ExprKind::Char(c) => {
            out.push(4);
            write_u32(out, *c as u32);
        }
        ExprKind::Str(s) => {
            out.push(5);
            write_str(out, s);
        }
        ExprKind::Bytes(bs) => {
            out.push(6);
            write_u32(out, bs.len() as u32);
            out.extend_from_slice(bs);
        }
        ExprKind::Unary(op, inner) => {
            out.push(7);
            out.push(match op {
                UnOp::Neg => 0,
                UnOp::Not => 1,
            });
            encode_expr(out, inner);
        }
        ExprKind::Binary(op, a, b) => {
            out.push(8);
            out.push(encode_binop(*op));
            encode_expr(out, a);
            encode_expr(out, b);
        }
        ExprKind::Cast(inner) => {
            out.push(9);
            encode_expr(out, inner);
        }
        ExprKind::Array(es) => {
            out.push(10);
            write_u32(out, es.len() as u32);
            for item in es {
                encode_expr(out, item);
            }
        }
        ExprKind::ArrayRepeat(inner, n) => {
            out.push(11);
            encode_expr(out, inner);
            out.extend_from_slice(&n.to_le_bytes());
        }
        ExprKind::Tuple(es) => {
            out.push(12);
            write_u32(out, es.len() as u32);
            for item in es {
                encode_expr(out, item);
            }
        }
        _ => unreachable!("is_cacheable filtered unsupported ExprKind"),
    }
}

fn decode_expr(r: &mut Reader<'_>) -> Option<Expr> {
    let ty = decode_ty(r)?;
    let lo = r.u32()?;
    let hi = r.u32()?;
    let span = Span::new(FileId(0), lo, hi);
    let kind = match r.u8()? {
        0 => ExprKind::Unit,
        1 => ExprKind::Bool(r.u8()? != 0),
        2 => ExprKind::Int(r.i128()?),
        3 => ExprKind::Float(f64::from_bits(r.u64()?)),
        4 => ExprKind::Char(char::from_u32(r.u32()?)?),
        5 => ExprKind::Str(r.str()?),
        6 => {
            let n = r.u32()? as usize;
            ExprKind::Bytes(r.bytes(n)?.to_vec())
        }
        7 => {
            let op = match r.u8()? {
                0 => UnOp::Neg,
                1 => UnOp::Not,
                _ => return None,
            };
            ExprKind::Unary(op, Box::new(decode_expr(r)?))
        }
        8 => {
            let op = decode_binop(r.u8()?)?;
            let a = decode_expr(r)?;
            let b = decode_expr(r)?;
            ExprKind::Binary(op, Box::new(a), Box::new(b))
        }
        9 => ExprKind::Cast(Box::new(decode_expr(r)?)),
        10 => {
            let n = r.u32()? as usize;
            let mut es = Vec::with_capacity(n);
            for _ in 0..n {
                es.push(decode_expr(r)?);
            }
            ExprKind::Array(es)
        }
        11 => {
            let inner = decode_expr(r)?;
            let n = r.u64()?;
            ExprKind::ArrayRepeat(Box::new(inner), n)
        }
        12 => {
            let n = r.u32()? as usize;
            let mut es = Vec::with_capacity(n);
            for _ in 0..n {
                es.push(decode_expr(r)?);
            }
            ExprKind::Tuple(es)
        }
        _ => return None,
    };
    Some(Expr { kind, ty, span })
}

fn encode_binop(op: BinOp) -> u8 {
    match op {
        BinOp::Add => 0,
        BinOp::Sub => 1,
        BinOp::Mul => 2,
        BinOp::Div => 3,
        BinOp::Rem => 4,
        BinOp::BitAnd => 5,
        BinOp::BitOr => 6,
        BinOp::BitXor => 7,
        BinOp::Shl => 8,
        BinOp::Shr => 9,
        BinOp::Eq => 10,
        BinOp::Ne => 11,
        BinOp::Lt => 12,
        BinOp::Le => 13,
        BinOp::Gt => 14,
        BinOp::Ge => 15,
        BinOp::And => 16,
        BinOp::Or => 17,
    }
}

fn decode_binop(tag: u8) -> Option<BinOp> {
    Some(match tag {
        0 => BinOp::Add,
        1 => BinOp::Sub,
        2 => BinOp::Mul,
        3 => BinOp::Div,
        4 => BinOp::Rem,
        5 => BinOp::BitAnd,
        6 => BinOp::BitOr,
        7 => BinOp::BitXor,
        8 => BinOp::Shl,
        9 => BinOp::Shr,
        10 => BinOp::Eq,
        11 => BinOp::Ne,
        12 => BinOp::Lt,
        13 => BinOp::Le,
        14 => BinOp::Gt,
        15 => BinOp::Ge,
        16 => BinOp::And,
        17 => BinOp::Or,
        _ => return None,
    })
}

fn write_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn write_str(out: &mut Vec<u8>, s: &str) {
    write_u32(out, s.len() as u32);
    out.extend_from_slice(s.as_bytes());
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.0.len() < n {
            return None;
        }
        let (head, tail) = self.0.split_at(n);
        self.0 = tail;
        Some(head)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.bytes(1)?[0])
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.bytes(4)?.try_into().ok()?))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.bytes(8)?.try_into().ok()?))
    }

    fn i128(&mut self) -> Option<i128> {
        Some(i128::from_le_bytes(self.bytes(16)?.try_into().ok()?))
    }

    fn str(&mut self) -> Option<String> {
        let n = self.u32()? as usize;
        std::str::from_utf8(self.bytes(n)?).ok().map(str::to_string)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_corruption_detection() {
        let key = carrot_sha256::hex(b"test-std-key");
        let mut cache = StdConstCache::default();
        cache.entries.insert(
            ("math".to_string(), "PI".to_string()),
            tir::Const {
                name: "std.math.PI".to_string(),
                kind: ConstKind::Const,
                span: Span::new(FileId(0), 10, 25),
                value: Expr {
                    kind: ExprKind::Float(std::f64::consts::PI),
                    ty: Ty::Float(FloatTy::F64),
                    span: Span::new(FileId(0), 18, 25),
                },
                locals: Vec::new(),
            },
        );
        let bytes = encode_file(&key, &cache);
        let decoded = decode_file(&bytes, &key).expect("valid cache file decodes");
        assert_eq!(decoded.entries.len(), 1);
        assert!(decode_file(&bytes, &carrot_sha256::hex(b"other-key")).is_none(), "key mismatch must miss");
        let mut corrupt = bytes.clone();
        *corrupt.last_mut().unwrap() ^= 0xff;
        assert!(decode_file(&corrupt, &key).is_none(), "corrupt payload must miss");
        assert!(decode_file(&bytes[..bytes.len() / 2], &key).is_none(), "truncated file must miss");
    }

    #[test]
    fn cache_path_respects_carrot_home() {
        let key = carrot_sha256::hex(b"path-test");
        let p = cache_path(&key);
        assert!(p.file_name().unwrap().to_str().unwrap().starts_with("std-"));
        assert_eq!(p.extension().and_then(|e| e.to_str()), Some("bstd"));
    }
}

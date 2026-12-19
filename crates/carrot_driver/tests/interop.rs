use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "carrot-annotated-interop-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(fs::canonicalize(path).unwrap())
    }

    fn carrot(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_carrot"))
            .args(args)
            .current_dir(&self.0)
            .env("CARROT_HOME", self.0.join("home"))
            .output()
            .unwrap()
    }
    fn generate(&self, lang: &str, module: &str, out: &str) -> Output {
        self.carrot(&["interop", "--lang", lang, "--module", module, "--source", "src/api.ct", "--out", out])
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn passes(output: Output) {
    assert!(
        output.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

const API: &str = r#"
annotation python on fn
annotation kotlin on fn
annotation javascript on fn
annotation swift on fn
annotation csharp on fn

struct ScoreReport: Serialize, Deserialize {
    total: i64,
    labels: List<String>,
    approved: bool,
}

#[python]
#[kotlin]
#[swift]
#[csharp]
fn score(total: i64, labels: List<String>, approved: bool): ScoreReport {
    ScoreReport { total, labels, approved }
}

#[javascript]
#[python]
fn scale(base: f64, factor: i32): Result<f64, String> {
    if factor < 0 {
        Result.Err("negative scale".to_string())
    } else {
        Result.Ok(base * (factor as f64))
    }
}

#[python]
fn ping() {
}

fn hidden_from_export(): bool { false }
"#;

fn fixture() -> Temp {
    let dir = Temp::new();
    fs::create_dir(dir.0.join("src")).unwrap();
    fs::write(dir.0.join("src/api.ct"), API).unwrap();
    dir
}

#[test]
fn annotation_schema_is_deterministic_scoped_and_safe() {
    let dir = fixture();
    for lang in ["python", "kotlin", "javascript", "swift", "csharp"] {
        passes(dir.generate(lang, "api", lang));
        let schema = fs::read_to_string(dir.0.join(lang).join("bindings.json")).unwrap();
        assert!(schema.contains(&format!("\"language\":\"{lang}\"")));
        assert!(schema.contains("\"version\":1"));
        assert!(!schema.contains("hidden_from_export"));
        assert_eq!(schema.contains("\"name\":\"score\""), lang != "javascript");
        assert_eq!(schema.contains("\"type\":\"i64\""), lang != "javascript");
        assert_eq!(schema.contains("\"fallible\":true"), matches!(lang, "python" | "javascript"));
        assert_eq!(schema.contains("\"name\":\"ScoreReport\",\"fields\""), lang != "javascript");
        assert!(!dir.generate(lang, "api", lang).status.success());
        assert_eq!(fs::read_to_string(dir.0.join(lang).join("bindings.json")).unwrap(), schema);
    }
    assert_eq!(fs::read_to_string(dir.0.join("src/api.ct")).unwrap(), API);
    let invalid = dir.generate("python", "api\nuse injected", "unexpected");
    assert!(!invalid.status.success());
    assert!(!dir.0.join("unexpected").exists());
    passes(dir.generate("python", "api", "repeat"));
    assert_eq!(fs::read(dir.0.join("repeat/main.ct")).unwrap(), fs::read(dir.0.join("python/main.ct")).unwrap());
}

#[test]
fn annotation_rejects_unsupported_shapes_at_source_location() {
    let dir = fixture();
    for (source, error) in [
        ("annotation python on fn\n#[python]\npriv fn f() {}", "public"),
        ("annotation python on fn\n#[python]\nfn f(p: &String) {}", "unsupported"),
        ("annotation python on fn\n#[python]\nfn f<T>(p: T) {}", "concrete"),
        ("annotation python on fn\n#[python]\nfn f(p: String = \"x\".to_string()) {}", "default"),
        ("#[python]\nfn f() {}", "declare"),
    ] {
        fs::write(dir.0.join("src/api.ct"), source).unwrap();
        let generated = dir.generate("python", "api", "unpublished");
        assert!(!generated.status.success());
        let message = String::from_utf8_lossy(&generated.stderr);
        assert!(message.contains("src/api.ct:") && message.contains(error), "{message}");
        assert!(!dir.0.join("unpublished").exists());
    }
    fs::write(dir.0.join("src/api.ct"), "annotation javascript on fn\n#[javascript]\nfn f(n: i64): i64 { n }").unwrap();
    let rejected = dir.generate("javascript", "api", "unpublished");
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("exactly"));
}

#[test]
fn annotation_compiles_and_runs_against_unmodified_carrot_functions() {
    let dir = fixture();
    let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/json");
    let package = package.canonicalize().unwrap().to_string_lossy().replace('\\', "/");
    fs::write(dir.0.join("carrot.toml"), format!(
        "[package]\nname = \"interop_fixture\"\nversion = \"0.1.0\"\nedition = \"2027\"\n[dependencies]\njson = {{ path = {package:?} }}\n[[bin]]\nname = \"interop-fixture\"\npath = \"src/interop_python/main.ct\"\n"
    )).unwrap();
    passes(dir.generate("python", "api", "src/interop_python"));
    let exe = dir.0.join(format!("runner{}", std::env::consts::EXE_SUFFIX));
    passes(dir.carrot(&["build", ".", "--bin", "interop-fixture", "--offline", "-o", exe.to_str().unwrap()]));
    let request = dir.0.join("request.json");
    let response = dir.0.join("response.json");
    let run = |operation, json: &str| {
        fs::write(&request, json).unwrap();
        Command::new(&exe).arg(operation).arg(&request).arg(&response).output().unwrap()
    };
    passes(run("score", r#"{"total":9007199254740993,"labels":["é","🌱"],"approved":true}"#));
    assert_eq!(
        fs::read_to_string(&response).unwrap(),
        r#"{"total":9007199254740993,"labels":["é","🌱"],"approved":true}"#
    );
    assert!(!run("scale", r#"{"base":1.5,"factor":2}"#).status.success());
    assert!(fs::read_to_string(&response).unwrap().contains("9007199254740993"));
    fs::remove_file(&response).unwrap();
    passes(run("scale", r#"{"base":1.5,"factor":2}"#));
    assert_eq!(fs::read_to_string(&response).unwrap().parse::<f64>().unwrap(), 3.0);
    fs::remove_file(&response).unwrap();
    passes(run("ping", "{}"));
    assert_eq!(fs::read_to_string(&response).unwrap(), "null");
    fs::remove_file(&response).unwrap();
    for (operation, json) in [
        ("no-op", "{}"),
        ("score", r#"{"total":9007199254740993e0,"labels":[],"approved":true}"#),
        ("scale", r#"{"base":1.5,"factor":2.0}"#),
        ("scale", r#"{"base":1.5,"factor":"hi"}"#),
        ("scale", r#"{"base":1.5,"factor":2,"typo":1}"#),
        ("scale", r#"{"base":1.5}"#),
        ("scale", r#"{"base":1.5,"base":2,"factor":1}"#),
        ("ping", "[]"),
        ("ping", &" ".repeat(1_048_577)),
    ] {
        assert_eq!(run(operation, json).status.code(), Some(2), "{operation}");
        assert!(!response.exists());
    }
    assert_eq!(run("scale", r#"{"base":1.5,"factor":-1}"#).status.code(), Some(3));
    assert!(!response.exists());
}

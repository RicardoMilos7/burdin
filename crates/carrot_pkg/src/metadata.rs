//! `carrot metadata`: machine-readable JSON metadata for editors and tooling (`spec/packages.md`, PKG46).

use carrot_json::json::Json;
use carrot_query::lockfile;
use carrot_query::package::{self, DepSource, Manifest, source_path_text};
use carrot_query::workspace;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Options for [`collect_metadata`].
#[derive(Clone, Debug)]
pub struct MetadataOptions {
    pub format_version: u32,
    pub no_deps: bool,
}

impl Default for MetadataOptions {
    fn default() -> Self {
        Self { format_version: 1, no_deps: false }
    }
}

/// Emits JSON metadata for the package or workspace at `dir`.
pub fn collect_metadata(dir: &Path, options: &MetadataOptions) -> Result<String, String> {
    if options.format_version != 1 {
        return Err(format!("unsupported --format-version {}; only 1 is supported", options.format_version));
    }
    let dir = dir.canonicalize().map_err(|e| format!("cannot open {}: {e}", dir.display()))?;
    let lock_dir = workspace::lock_dir(&dir)?;
    let lock = lockfile::read(&lock_dir)?;

    let (workspace_root, member_dirs): (PathBuf, Vec<PathBuf>) = match workspace::layout_of(&dir)? {
        Some(layout) => (layout.root, layout.members.into_iter().map(|m| m.dir).collect()),
        None => (dir.clone(), vec![dir.clone()]),
    };

    let mut packages: BTreeMap<String, Json> = BTreeMap::new();
    let mut resolve_nodes: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut workspace_members: Vec<Json> = Vec::new();
    let mut root_name: Option<String> = None;

    for member_dir in &member_dirs {
        let name =
            visit_package(member_dir, None, lock.as_ref(), options.no_deps, true, &mut packages, &mut resolve_nodes)?;
        if member_dir == &dir {
            root_name = Some(name.clone());
        }
        workspace_members.push(Json::Str(name));
    }

    let mut root_obj = Json::obj()
        .with("version", 1i64)
        .with("workspace_root", source_path_text(&workspace_root))
        .with("target_directory", source_path_text(&workspace_root.join("target")))
        .with("workspace_members", Json::Arr(workspace_members))
        .with("packages", Json::Arr(packages.into_values().collect()));

    if options.no_deps {
        root_obj.set("resolve", Json::Null);
    } else {
        let mut nodes_arr = Vec::new();
        for (id, deps) in resolve_nodes {
            nodes_arr.push(
                Json::obj().with("id", id).with("dependencies", Json::Arr(deps.into_iter().map(Json::Str).collect())),
            );
        }
        let resolve_obj = Json::obj()
            .with("root", root_name.map(Json::Str).unwrap_or(Json::Null))
            .with("nodes", Json::Arr(nodes_arr));
        root_obj.set("resolve", resolve_obj);
    }

    Ok(root_obj.to_text())
}

fn visit_package(
    dir: &Path,
    source: Option<String>,
    lock: Option<&lockfile::Lockfile>,
    no_deps: bool,
    is_root: bool,
    packages: &mut BTreeMap<String, Json>,
    resolve_nodes: &mut BTreeMap<String, Vec<String>>,
) -> Result<String, String> {
    let manifest_path = dir.join("carrot.toml");
    let manifest: Manifest = package::parse_manifest(&manifest_path)?;
    let name = manifest.name.clone();
    if packages.contains_key(&name) {
        return Ok(name);
    }

    let targets = discover_targets(dir, &manifest);
    let mut features_map = Json::obj();
    for feat in &manifest.features {
        features_map.set(&feat.name, Json::Arr(feat.items.iter().map(|s| Json::Str(s.clone())).collect()));
    }

    let mut deps_json = Vec::new();
    let mut dep_ids = Vec::new();

    for dep in &manifest.deps {
        deps_json.push(dep_to_json(dep, "normal"));
    }
    if is_root {
        for dep in &manifest.dev_deps {
            deps_json.push(dep_to_json(dep, "dev"));
        }
    }

    let pkg_obj = Json::obj()
        .with("name", name.clone())
        .with("version", manifest.version.clone().map(Json::Str).unwrap_or(Json::Null))
        .with("source", source.map(Json::Str).unwrap_or(Json::Null))
        .with("manifest_path", source_path_text(&manifest_path))
        .with("targets", Json::Arr(targets))
        .with("features", features_map)
        .with("dependencies", Json::Arr(deps_json));
    packages.insert(name.clone(), pkg_obj);

    if !no_deps {
        let mut all_deps = manifest.deps.clone();
        if is_root {
            all_deps.extend(manifest.dev_deps.iter().cloned());
        }
        for off in package::implicit_official_deps(dir, &manifest) {
            all_deps.push(package::Dependency {
                name: off,
                source: DepSource::Official,
                version: None,
                optional: false,
                default_features: true,
                features: Vec::new(),
                target: None,
            });
        }
        for dep in &all_deps {
            match &dep.source {
                DepSource::Path(rel) => {
                    let dep_dir = dir
                        .join(rel)
                        .canonicalize()
                        .map_err(|e| format!("`{}`: dependency `{}`: {e}", manifest_path.display(), dep.name))?;
                    let child = visit_package(&dep_dir, None, lock, false, false, packages, resolve_nodes)?;
                    dep_ids.push(child);
                }
                DepSource::Git { url, reference, subdir } => {
                    let pinned = lock.and_then(|l| l.git_package(url, reference, subdir.as_deref()));
                    if let Some(pkg) = pinned
                        && let Some(ref g) = pkg.git
                        && let Ok(checkout) = lockfile::git_checkout_dir(url, &g.commit)
                        && let Ok(pkg_dir) = lockfile::git_package_dir(&checkout, subdir.as_deref())
                    {
                        let src = match subdir {
                            Some(sub) => format!("git+{url}#{}?subdir={sub}", g.commit),
                            None => format!("git+{url}#{}", g.commit),
                        };
                        let child = visit_package(&pkg_dir, Some(src), lock, false, false, packages, resolve_nodes)?;
                        dep_ids.push(child);
                    }
                }
                DepSource::Official => {
                    if let Ok(off_dir) = package::official_dir(&dep.name)
                        && let Ok(canon) = off_dir.canonicalize()
                    {
                        let child = visit_package(
                            &canon,
                            Some("official".to_string()),
                            lock,
                            false,
                            false,
                            packages,
                            resolve_nodes,
                        )?;
                        dep_ids.push(child);
                    }
                }
            }
        }
        dep_ids.sort();
        dep_ids.dedup();
        resolve_nodes.insert(name.clone(), dep_ids);
    }

    Ok(name)
}

fn dep_to_json(dep: &package::Dependency, kind: &str) -> Json {
    let src = match &dep.source {
        DepSource::Path(p) => format!("path:{p}"),
        DepSource::Git { url, subdir, .. } => match subdir {
            Some(sub) => format!("git+{url}?subdir={sub}"),
            None => format!("git+{url}"),
        },
        DepSource::Official => "official".to_string(),
    };
    Json::obj()
        .with("name", dep.name.clone())
        .with("source", src)
        .with("req", dep.version.as_ref().map(|r| Json::Str(r.to_string())).unwrap_or(Json::Null))
        .with("kind", kind)
        .with("optional", dep.optional)
}

fn discover_targets(dir: &Path, manifest: &Manifest) -> Vec<Json> {
    let mut targets = Vec::new();
    let main_bd = dir.join("src").join("main.ct");
    if main_bd.is_file() {
        targets.push(target_json(&manifest.name, "bin", &main_bd));
    }
    let lib_bd = dir.join("src").join("lib.ct");
    if lib_bd.is_file() {
        targets.push(target_json(&manifest.name, "lib", &lib_bd));
    }
    for bin in &manifest.bins {
        let path = bin
            .path
            .as_ref()
            .map(|p| dir.join(p))
            .unwrap_or_else(|| dir.join("src").join("bin").join(format!("{}.ct", bin.name)));
        targets.push(target_json(&bin.name, "bin", &path));
    }
    targets
}

fn target_json(name: &str, kind: &str, src_path: &Path) -> Json {
    Json::obj()
        .with("name", name)
        .with("kind", Json::Arr(vec![Json::Str(kind.to_string())]))
        .with("src_path", source_path_text(src_path))
}

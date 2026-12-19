//! `carrot tree`: print the dependency tree (`spec/packages.md`, PKG45).

use carrot_query::lockfile;
use carrot_query::package::{self, DepSource, Manifest, source_path_text};
use carrot_query::workspace;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Which dependency edges to display.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EdgeKind {
    #[default]
    Normal,
    Dev,
    All,
}

/// Options for [`render_tree`].
#[derive(Clone, Debug, Default)]
pub struct TreeOptions {
    pub depth: Option<usize>,
    pub duplicates: bool,
    pub invert: Option<String>,
    pub edges: EdgeKind,
}

#[derive(Clone, Debug)]
struct Node {
    name: String,
    version: Option<String>,
    source: String,
    deps: Vec<String>,
}

/// Renders the dependency tree of the package in `dir`.
pub fn render_tree(dir: &Path, options: &TreeOptions) -> Result<String, String> {
    let dir = dir.canonicalize().map_err(|e| format!("cannot open {}: {e}", dir.display()))?;
    let lock_dir = workspace::lock_dir(&dir)?;
    let lock = lockfile::read(&lock_dir)?;
    let mut nodes: BTreeMap<String, Node> = BTreeMap::new();
    let mut visiting = Vec::new();
    let root_name = collect_graph(&dir, lock.as_ref(), options.edges, true, &mut nodes, &mut visiting)?;

    if options.duplicates {
        return Ok(render_duplicates(&root_name, &nodes));
    }

    if let Some(ref target) = options.invert {
        if !nodes.contains_key(target) {
            return Err(format!("package `{target}` is not in the dependency graph"));
        }
        let mut rev: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (parent, node) in &nodes {
            for dep in &node.deps {
                rev.entry(dep.clone()).or_default().push(parent.clone());
            }
        }
        for parents in rev.values_mut() {
            parents.sort();
            parents.dedup();
        }
        let mut out = String::new();
        let mut expanded = BTreeSet::new();
        format_node(target, &nodes, &rev, "", true, true, 0, options.depth, &mut expanded, &mut out);
        return Ok(out);
    }

    let fwd: BTreeMap<String, Vec<String>> = nodes.iter().map(|(k, v)| (k.clone(), v.deps.clone())).collect();
    let mut out = String::new();
    let mut expanded = BTreeSet::new();
    format_node(&root_name, &nodes, &fwd, "", true, true, 0, options.depth, &mut expanded, &mut out);
    Ok(out)
}

fn collect_graph(
    dir: &Path,
    lock: Option<&lockfile::Lockfile>,
    edges: EdgeKind,
    is_root: bool,
    nodes: &mut BTreeMap<String, Node>,
    visiting: &mut Vec<PathBuf>,
) -> Result<String, String> {
    let manifest_path = dir.join("carrot.toml");
    let manifest: Manifest = package::parse_manifest(&manifest_path)?;
    let name = manifest.name.clone();
    if nodes.contains_key(&name) {
        return Ok(name);
    }
    if visiting.iter().any(|p| p == dir) {
        return Ok(name);
    }
    visiting.push(dir.to_path_buf());

    let mut raw_deps = Vec::new();
    if edges == EdgeKind::Normal || edges == EdgeKind::All {
        raw_deps.extend(manifest.deps.iter().cloned());
    }
    if is_root && (edges == EdgeKind::Dev || edges == EdgeKind::All) {
        raw_deps.extend(manifest.dev_deps.iter().cloned());
    }
    if edges == EdgeKind::Normal || edges == EdgeKind::All {
        for off in package::implicit_official_deps(dir, &manifest) {
            raw_deps.push(package::Dependency {
                name: off,
                source: DepSource::Official,
                version: None,
                optional: false,
                default_features: true,
                features: Vec::new(),
                target: None,
            });
        }
    }

    let mut dep_names = Vec::new();
    for dep in &raw_deps {
        match &dep.source {
            DepSource::Path(rel) => {
                let dep_dir = dir
                    .join(rel)
                    .canonicalize()
                    .map_err(|e| format!("`{}`: dependency `{}`: {e}", manifest_path.display(), dep.name))?;
                let child = collect_graph(&dep_dir, lock, edges, false, nodes, visiting)?;
                dep_names.push(child);
            }
            DepSource::Git { url, reference, subdir } => {
                let pinned = lock.and_then(|l| l.git_package(url, reference, subdir.as_deref()));
                if let Some(pkg) = pinned
                    && let Some(ref g) = pkg.git
                    && let Ok(checkout) = lockfile::git_checkout_dir(url, &g.commit)
                    && let Ok(pkg_dir) = lockfile::git_package_dir(&checkout, subdir.as_deref())
                {
                    let child = collect_graph(&pkg_dir, lock, edges, false, nodes, visiting)?;
                    if let Some(node) = nodes.get_mut(&child) {
                        let short = &g.commit[..g.commit.len().min(12)];
                        node.source = match subdir {
                            Some(sub) => format!("git {url}#{short} (subdir {sub})"),
                            None => format!("git {url}#{short}"),
                        };
                    }
                    dep_names.push(child);
                } else {
                    let child_name = pinned.map(|p| p.name.clone()).unwrap_or_else(|| dep.name.clone());
                    let source = match subdir {
                        Some(sub) => format!("git {url} (subdir {sub})"),
                        None => format!("git {url}"),
                    };
                    nodes.entry(child_name.clone()).or_insert_with(|| Node {
                        name: child_name.clone(),
                        version: pinned.and_then(|p| p.version.clone()),
                        source,
                        deps: Vec::new(),
                    });
                    dep_names.push(child_name);
                }
            }
            DepSource::Official => {
                if let Ok(off_dir) = package::official_dir(&dep.name)
                    && let Ok(canon) = off_dir.canonicalize()
                {
                    let child = collect_graph(&canon, lock, edges, false, nodes, visiting)?;
                    if let Some(node) = nodes.get_mut(&child) {
                        node.source = "official".to_string();
                    }
                    dep_names.push(child);
                } else {
                    nodes.entry(dep.name.clone()).or_insert_with(|| Node {
                        name: dep.name.clone(),
                        version: None,
                        source: "official".to_string(),
                        deps: Vec::new(),
                    });
                    dep_names.push(dep.name.clone());
                }
            }
        }
    }
    visiting.pop();
    dep_names.sort();
    dep_names.dedup();
    nodes.insert(
        name.clone(),
        Node {
            name: name.clone(),
            version: manifest.version,
            source: format!("path {}", source_path_text(dir)),
            deps: dep_names,
        },
    );
    Ok(name)
}

#[allow(clippy::too_many_arguments)]
fn format_node(
    name: &str,
    nodes: &BTreeMap<String, Node>,
    adj: &BTreeMap<String, Vec<String>>,
    prefix: &str,
    is_last: bool,
    is_root: bool,
    depth: usize,
    max_depth: Option<usize>,
    expanded: &mut BTreeSet<String>,
    out: &mut String,
) {
    let branch = if is_root {
        ""
    } else if is_last {
        "└── "
    } else {
        "├── "
    };
    let label = match nodes.get(name) {
        Some(node) => {
            let ver = node.version.as_ref().map(|v| format!(" v{v}")).unwrap_or_default();
            if is_root { format!("{}{ver} ({})", node.name, node.source) } else { format!("{}{ver}", node.name) }
        }
        None => name.to_string(),
    };
    let children = adj.get(name).map(|v| v.as_slice()).unwrap_or(&[]);
    let already = !children.is_empty() && !expanded.insert(name.to_string());
    let suffix = if already { " (*)" } else { "" };
    out.push_str(&format!("{prefix}{branch}{label}{suffix}\n"));

    if already {
        return;
    }
    if let Some(limit) = max_depth
        && depth >= limit
    {
        return;
    }
    let child_prefix = if is_root {
        String::new()
    } else if is_last {
        format!("{prefix}    ")
    } else {
        format!("{prefix}│   ")
    };
    for (i, child) in children.iter().enumerate() {
        let last = i + 1 == children.len();
        format_node(child, nodes, adj, &child_prefix, last, false, depth + 1, max_depth, expanded, out);
    }
}

fn render_duplicates(root: &str, nodes: &BTreeMap<String, Node>) -> String {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    fn count_refs(name: &str, nodes: &BTreeMap<String, Node>, counts: &mut BTreeMap<String, usize>) {
        *counts.entry(name.to_string()).or_insert(0) += 1;
        if let Some(node) = nodes.get(name) {
            for dep in &node.deps {
                count_refs(dep, nodes, counts);
            }
        }
    }
    count_refs(root, nodes, &mut counts);
    let dups: Vec<_> = counts.into_iter().filter(|(k, c)| k != root && *c > 1).collect();
    if dups.is_empty() {
        return "No duplicate dependencies\n".to_string();
    }
    let mut out = String::new();
    for (name, count) in dups {
        let ver = nodes.get(&name).and_then(|n| n.version.as_ref()).map(|v| format!(" v{v}")).unwrap_or_default();
        out.push_str(&format!("{name}{ver} (referenced {count} times)\n"));
    }
    out
}

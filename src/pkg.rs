#![allow(dead_code)]
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Semver {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Option<String>,
    pub build: Option<String>,
}

impl Semver {
    pub fn cmp_precedence(&self, other: &Self) -> std::cmp::Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (&self.pre, &other.pre) {
                (None, None) => std::cmp::Ordering::Equal,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (Some(_), None) => std::cmp::Ordering::Less,
                (Some(a), Some(b)) => a.cmp(b),
            })
    }
}

impl std::fmt::Display for Semver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if let Some(ref p) = self.pre {
            write!(f, "-{p}")?;
        }
        if let Some(ref b) = self.build {
            write!(f, "+{b}")?;
        }
        Ok(())
    }
}

pub fn parse_semver(pkg: &str, raw: &str) -> Result<Semver, String> {
    let s = raw.trim().trim_start_matches('v');
    if s.is_empty() {
        return Err(format!("package '{pkg}' invalid version '{raw}': empty version"));
    }
    let (without_build, build) = match s.split_once('+') {
        Some((a, b)) if !b.is_empty() => (a, Some(b.to_string())),
        Some(_) => return Err(format!("package '{pkg}' invalid version '{raw}': empty build metadata")),
        None => (s, None),
    };
    let (core, pre) = match without_build.split_once('-') {
        Some((a, b)) if !b.is_empty() => (a, Some(b.to_string())),
        Some(_) => return Err(format!("package '{pkg}' invalid version '{raw}': empty prerelease")),
        None => (without_build, None),
    };
    let parts: Vec<&str> = core.split('.').collect();
    if parts.len() != 3 {
        return Err(format!("package '{pkg}' invalid version '{raw}': expected major.minor.patch"));
    }
    let parse_num = |p: &str, label: &str| {
        p.parse::<u64>()
            .map_err(|_| format!("package '{pkg}' invalid version '{raw}': bad {label} '{p}'"))
    };
    Ok(Semver {
        major: parse_num(parts[0], "major")?,
        minor: parse_num(parts[1], "minor")?,
        patch: parse_num(parts[2], "patch")?,
        pre,
        build,
    })
}

fn match_single_clause(pkg: &str, range_raw: &str, ver: &Semver, clause: &str) -> Result<bool, String> {
    let c = clause.trim();
    if c.is_empty() {
        return Err(format!("package '{pkg}' invalid range '{range_raw}': empty clause"));
    }
    if c == "*" {
        return Ok(true);
    }
    if let Some(rest) = c.strip_prefix('^') {
        let base = parse_semver(pkg, rest).map_err(|e| format!("range '{range_raw}': {e}"))?;
        let upper = if base.major > 0 {
            Semver { major: base.major + 1, minor: 0, patch: 0, pre: None, build: None }
        } else if base.minor > 0 {
            Semver { major: 0, minor: base.minor + 1, patch: 0, pre: None, build: None }
        } else {
            Semver { major: 0, minor: 0, patch: base.patch + 1, pre: None, build: None }
        };
        return Ok(ver.cmp_precedence(&base) != std::cmp::Ordering::Less
            && ver.cmp_precedence(&upper) == std::cmp::Ordering::Less);
    }
    if let Some(rest) = c.strip_prefix('~') {
        let base = parse_semver(pkg, rest).map_err(|e| format!("range '{range_raw}': {e}"))?;
        let upper = Semver { major: base.major, minor: base.minor + 1, patch: 0, pre: None, build: None };
        return Ok(ver.cmp_precedence(&base) != std::cmp::Ordering::Less
            && ver.cmp_precedence(&upper) == std::cmp::Ordering::Less);
    }
    for (op, fn_ok) in [
        (">=", (|o| o != std::cmp::Ordering::Less) as fn(std::cmp::Ordering) -> bool),
        ("<=", |o| o != std::cmp::Ordering::Greater),
        (">", |o| o == std::cmp::Ordering::Greater),
        ("<", |o| o == std::cmp::Ordering::Less),
        ("=", |o| o == std::cmp::Ordering::Equal),
    ] {
        if let Some(rest) = c.strip_prefix(op) {
            let base = parse_semver(pkg, rest).map_err(|e| format!("range '{range_raw}': {e}"))?;
            return Ok(fn_ok(ver.cmp_precedence(&base)));
        }
    }
    let exact = parse_semver(pkg, c).map_err(|e| format!("range '{range_raw}': {e}"))?;
    Ok(ver.cmp_precedence(&exact) == std::cmp::Ordering::Equal)
}

pub fn semver_matches(pkg: &str, range: &str, ver: &Semver) -> Result<bool, String> {
    if range.trim().is_empty() {
        return Err(format!("package '{pkg}' invalid range '{range}': empty range"));
    }
    for branch in range.split("||") {
        let b = branch.trim();
        if b.is_empty() {
            return Err(format!("package '{pkg}' invalid range '{range}': empty '||' branch"));
        }
        let mut all_ok = true;
        for clause in b.split_whitespace() {
            if !match_single_clause(pkg, range, ver, clause)? {
                all_ok = false;
                break;
            }
        }
        if all_ok {
            return Ok(true);
        }
    }
    Ok(false)
}

#[derive(Debug, Clone)]
pub struct PkgManifest {
    pub name: String,
    pub version: String,
    pub deps: BTreeMap<String, String>,
}

/// 3-state DFS cycle detection + deterministic Kahn topological order + diamond conflict check.
pub fn resolve_graph(manifests: &[PkgManifest]) -> Result<Vec<String>, String> {
    let by_name: BTreeMap<String, &PkgManifest> = manifests.iter().map(|m| (m.name.clone(), m)).collect();
    let mut state: HashMap<String, u8> = HashMap::new(); // 0=Unvisited, 1=Visiting, 2=Visited
    let mut stack: Vec<String> = Vec::new();

    fn dfs(
        node: &str,
        by_name: &BTreeMap<String, &PkgManifest>,
        state: &mut HashMap<String, u8>,
        stack: &mut Vec<String>,
    ) -> Result<(), String> {
        state.insert(node.to_string(), 1);
        stack.push(node.to_string());
        if let Some(m) = by_name.get(node) {
            for dep in m.deps.keys() {
                match state.get(dep).copied().unwrap_or(0) {
                    1 => {
                        let start = stack.iter().position(|x| x == dep).unwrap_or(0);
                        let mut chain = stack[start..].to_vec();
                        chain.push(dep.clone());
                        return Err(format!("Cyclic package dependency: {}", chain.join(" -> ")));
                    }
                    0 if by_name.contains_key(dep) => dfs(dep, by_name, state, stack)?,
                    _ => {}
                }
            }
        }
        stack.pop();
        state.insert(node.to_string(), 2);
        Ok(())
    }

    for name in by_name.keys() {
        if state.get(name).copied().unwrap_or(0) == 0 {
            dfs(name, &by_name, &mut state, &mut stack)?;
        }
    }

    // Diamond conflict checks: every requested range for a known package must match its version
    for m in manifests {
        for (dep, req) in &m.deps {
            if let Some(target) = by_name.get(dep) {
                let ver = parse_semver(dep, &target.version)?;
                if !semver_matches(dep, req, &ver)? {
                    return Err(format!(
                        "Version conflict for '{dep}': '{}' requires '{req}', resolved version is '{}'",
                        m.name, target.version
                    ));
                }
            }
        }
    }

    // Deterministic Kahn topological order (dependencies first, lexicographic tie-break)
    let mut in_deg: BTreeMap<String, usize> = by_name.keys().map(|k| (k.clone(), 0)).collect();
    let mut rev_edges: BTreeMap<String, Vec<String>> = by_name.keys().map(|k| (k.clone(), vec![])).collect();
    for (name, m) in &by_name {
        for dep in m.deps.keys() {
            if by_name.contains_key(dep) {
                *in_deg.entry(name.clone()).or_insert(0) += 1;
                rev_edges.entry(dep.clone()).or_default().push(name.clone());
            }
        }
    }
    let mut ready: BTreeSet<String> = in_deg.iter().filter(|(_, &d)| d == 0).map(|(k, _)| k.clone()).collect();
    let mut order = Vec::new();
    while let Some(n) = ready.pop_first() {
        order.push(n.clone());
        if let Some(dependents) = rev_edges.get(&n) {
            for dep in dependents {
                if let Some(d) = in_deg.get_mut(dep) {
                    *d -= 1;
                    if *d == 0 {
                        ready.insert(dep.clone());
                    }
                }
            }
        }
    }
    Ok(order)
}

fn collect_files_sorted(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("read_dir {}: {}", dir.display(), e))?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let p = entry.path();
        if p.is_dir() {
            collect_files_sorted(root, &p, out)?;
        } else {
            let rel = p
                .strip_prefix(root)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, p));
        }
    }
    Ok(())
}

/// Canonical lowercase hex SHA-256 over a single file or sorted directory tree.
pub fn hash_path_sha256(path: &Path) -> Result<String, String> {
    let mut hasher = Sha256::new();
    if path.is_file() {
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let bytes = fs::read(path).map_err(|e| format!("read {}: {}", path.display(), e))?;
        hasher.update(name.as_bytes());
        hasher.update([0u8]);
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    } else if path.is_dir() {
        let mut files = Vec::new();
        collect_files_sorted(path, path, &mut files)?;
        files.sort_by(|a, b| a.0.cmp(&b.0));
        for (rel, abs) in files {
            let bytes = fs::read(&abs).map_err(|e| format!("read {}: {}", abs.display(), e))?;
            hasher.update(rel.as_bytes());
            hasher.update([0u8]);
            hasher.update((bytes.len() as u64).to_le_bytes());
            hasher.update(&bytes);
        }
    } else {
        return Err(format!("path not found for hashing: {}", path.display()));
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(hex, "{b:02x}");
    }
    Ok(hex)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LockEntry {
    pub pkg: String,
    pub version: String,
    pub sha256: String,
    pub source: String,
    pub dependencies: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct LockFile {
    pub version: u32,
    pub entries: Vec<LockEntry>,
}

pub fn lock_write(path: &Path, entries: &[LockEntry]) -> Result<(), String> {
    let mut sorted = entries.to_vec();
    sorted.sort_by(|a, b| a.pkg.cmp(&b.pkg));
    for e in &mut sorted {
        e.dependencies.sort();
    }
    let lf = LockFile { version: 1, entries: sorted };
    let json = serde_json::to_string_pretty(&lf).map_err(|e| e.to_string())?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent);
        }
    }
    fs::write(path, json).map_err(|e| format!("write lockfile {}: {}", path.display(), e))
}

pub fn lock_read(path: &Path) -> Result<LockFile, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("read lockfile {}: {}", path.display(), e))?;
    serde_json::from_str(&raw).map_err(|e| format!("invalid lockfile {}: {}", path.display(), e))
}

pub fn lock_verify(lock: &LockFile, manifest_deps: &BTreeMap<String, String>, cache_root: &Path) -> Result<(), String> {
    let by_pkg: BTreeMap<&str, &LockEntry> = lock.entries.iter().map(|e| (e.pkg.as_str(), e)).collect();
    for (dep, req) in manifest_deps {
        let Some(entry) = by_pkg.get(dep.as_str()) else {
            return Err(format!("lockfile missing entry for dependency '{dep}'"));
        };
        let ver = parse_semver(dep, &entry.version)?;
        if !semver_matches(dep, req, &ver)? {
            return Err(format!(
                "lockfile drift for '{dep}': manifest requires '{req}', lockfile has '{}'",
                entry.version
            ));
        }
        let pkg_path = cache_root.join(dep);
        let actual = hash_path_sha256(&pkg_path)?;
        if actual != entry.sha256 {
            return Err(format!(
                "integrity mismatch for '{dep}': expected sha256 {}, got {actual}",
                entry.sha256
            ));
        }
    }
    Ok(())
}

/// Shared canonical module resolver used by eval.rs, vm.rs, and cache.rs.
pub fn resolve_module(path: &[String]) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    let joined = path.join("/");
    let pkg = &path[0];
    let mut candidates = vec![
        format!("{}.slp", joined),
        format!(".shilp_deps/{}.slp", joined),
        format!(".shilp_deps/{}/main.slp", joined),
        format!(".shilp_deps/{}/lib.slp", joined),
        format!(".shilp_deps/{}/src/lib.slp", joined),
    ];
    if path.len() > 1 {
        let rest = path[1..].join("/");
        candidates.push(format!(".shilp_deps/{}/{}.slp", pkg, rest));
    } else {
        candidates.push(format!(".shilp_deps/{}/main.slp", pkg));
        candidates.push(format!(".shilp_deps/{}/lib.slp", pkg));
        candidates.push(format!(".shilp_deps/{}/src/lib.slp", pkg));
    }
    candidates.into_iter().find(|p| Path::new(p).exists())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("mkdir {}: {}", dst.display(), e))?;
    for entry in fs::read_dir(src).map_err(|e| format!("read_dir {}: {}", src.display(), e))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let ty = entry.file_type().map_err(|e| e.to_string())?;
        let target = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)
                .map_err(|e| format!("copy {} -> {}: {}", entry.path().display(), target.display(), e))?;
        }
    }
    Ok(())
}

pub fn add_package(spec: &str) -> Result<(), String> {
    let (name, source) = if let Some((n, p)) = spec.split_once('=') {
        (n.trim().to_string(), p.trim().to_string())
    } else {
        let path = Path::new(spec);
        let derived = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(spec)
            .to_string();
        (derived, spec.to_string())
    };

    if name.is_empty() {
        return Err("Invalid package specification".into());
    }

    let deps_dir = PathBuf::from(".shilp_deps").join(&name);
    let src_path = Path::new(&source);
    let resolved_rev: String;

    if src_path.exists() {
        if deps_dir.exists() {
            let _ = fs::remove_dir_all(&deps_dir);
        }
        if src_path.is_dir() {
            copy_dir_recursive(src_path, &deps_dir)?;
        } else {
            fs::create_dir_all(&deps_dir).map_err(|e| e.to_string())?;
            let fname = src_path.file_name().unwrap_or_default();
            fs::copy(src_path, deps_dir.join(fname)).map_err(|e| e.to_string())?;
            fs::copy(src_path, deps_dir.join("lib.slp")).map_err(|e| e.to_string())?;
        }
        resolved_rev = "local".into();
    } else if source.starts_with("https://") || source.starts_with("http://") || source.ends_with(".git") {
        fs::create_dir_all(".shilp_deps").map_err(|e| e.to_string())?;
        if deps_dir.exists() {
            let _ = fs::remove_dir_all(&deps_dir);
        }
        let status = std::process::Command::new("git")
            .args(["clone", "--depth", "1", &source, &deps_dir.to_string_lossy()])
            .status()
            .map_err(|e| format!("Failed to invoke git: {}", e))?;
        if !status.success() {
            return Err(format!("git clone failed for '{}'", source));
        }
        let rev_out = std::process::Command::new("git")
            .args(["-C", &deps_dir.to_string_lossy(), "rev-parse", "--short", "HEAD"])
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .unwrap_or_else(|| "head".into());
        resolved_rev = rev_out.trim().to_string();
    } else {
        return Err(format!("Package source '{}' not found locally and is not a git URL", source));
    }

    // Update shilp.toml
    let toml_path = Path::new("shilp.toml");
    let mut toml = if toml_path.exists() {
        fs::read_to_string(toml_path).unwrap_or_default()
    } else {
        "[package]\nname = \"project\"\nversion = \"0.1.0\"\n\n[dependencies]\n".into()
    };
    if !toml.contains("[dependencies]") {
        toml.push_str("\n[dependencies]\n");
    }
    let entry_line = format!("{} = \"{}\"\n", name, source.replace('\\', "/"));
    if !toml.lines().any(|l| l.trim_start().starts_with(&format!("{} =", name))) {
        toml.push_str(&entry_line);
        fs::write(toml_path, toml).map_err(|e| e.to_string())?;
    }

    // Update shilp.lock
    let lock_path = Path::new("shilp.lock");
    let mut lock = if lock_path.exists() {
        fs::read_to_string(lock_path).unwrap_or_default()
    } else {
        "# Shilp lockfile\n".into()
    };
    let lock_entry = format!("{}@{} ({})\n", name, resolved_rev, source.replace('\\', "/"));
    if !lock.lines().any(|l| l.starts_with(&format!("{}@", name))) {
        lock.push_str(&lock_entry);
        fs::write(lock_path, lock).map_err(|e| e.to_string())?;
    }

    println!("Added package '{}' -> {} (rev: {})", name, deps_dir.display(), resolved_rev);
    Ok(())
}

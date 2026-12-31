use std::fs;
use std::path::{Path, PathBuf};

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

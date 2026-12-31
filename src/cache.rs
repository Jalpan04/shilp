use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

fn hash_file_recursive(path: &Path, hasher: &mut Sha256, visited: &mut HashSet<String>) {
    let key = path.to_string_lossy().to_string();
    if !visited.insert(key) {
        return;
    }
    let Ok(src) = fs::read_to_string(path) else {
        return;
    };
    hasher.update(path.to_string_lossy().as_bytes());
    hasher.update(b"\0");
    hasher.update(src.as_bytes());
    hasher.update(b"\0");
    for line in src.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("use ") {
            let parts: Vec<String> = rest
                .split("//")
                .next()
                .unwrap_or("")
                .trim()
                .trim_matches('"')
                .split(|c| c == '.' || c == '/')
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .collect();
            if let Some(resolved) = crate::pkg::resolve_module(&parts) {
                hash_file_recursive(Path::new(&resolved), hasher, visited);
            }
        }
    }
}

pub fn content_hash(file: &str) -> String {
    let mut hasher = Sha256::new();
    let mut visited = HashSet::new();
    hash_file_recursive(Path::new(file), &mut hasher, &mut visited);
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(hex, "{:02x}", b);
    }
    hex
}

pub fn is_cached_ok(kind: &str, file: &str) -> Option<String> {
    let hash = content_hash(file);
    let cache_path = format!(".shilp_cache/{}_{}.ok", kind, &hash[..16]);
    if Path::new(&cache_path).exists() {
        return Some(hash);
    }
    None
}

pub fn mark_cached_ok(kind: &str, hash: &str) {
    let _ = fs::create_dir_all(".shilp_cache");
    let cache_path = format!(".shilp_cache/{}_{}.ok", kind, &hash[..16]);
    let _ = fs::write(cache_path, "ok");
}

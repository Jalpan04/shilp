use shilp::pkg::{
    hash_path_sha256, lock_read, lock_verify, lock_write, parse_semver, resolve_graph, semver_matches,
    LockEntry, PkgManifest,
};
use std::collections::BTreeMap;
use std::fs;

#[test]
fn semver_ranges_and_invalid_errors() {
    let v = parse_semver("core", "1.4.2").unwrap();
    assert!(semver_matches("core", "1.4.2", &v).unwrap());
    assert!(semver_matches("core", "^1.2.0", &v).unwrap());
    assert!(!semver_matches("core", "^2.0.0", &v).unwrap());
    assert!(semver_matches("core", "~1.4.0", &v).unwrap());
    assert!(!semver_matches("core", "~1.5.0", &v).unwrap());
    assert!(semver_matches("core", ">=1.0.0 <2.0.0 || ^3.0.0", &v).unwrap());

    let v0 = parse_semver("tiny", "0.2.5").unwrap();
    assert!(semver_matches("tiny", "^0.2.3", &v0).unwrap());
    assert!(!semver_matches("tiny", "^0.3.0", &v0).unwrap());
    let v00 = parse_semver("micro", "0.0.3").unwrap();
    assert!(semver_matches("micro", "^0.0.3", &v00).unwrap());
    assert!(!semver_matches("micro", "^0.0.4", &v00).unwrap());

    let err = parse_semver("badpkg", "1.x.3").unwrap_err();
    assert!(err.contains("badpkg") && err.contains("1.x.3"), "got: {err}");
}

#[test]
fn graph_cycle_chain_diamond_conflict_and_topo_order() {
    let cycle = vec![
        PkgManifest { name: "a".into(), version: "1.0.0".into(), deps: [("b".into(), "^1.0.0".into())].into() },
        PkgManifest { name: "b".into(), version: "1.0.0".into(), deps: [("a".into(), "^1.0.0".into())].into() },
    ];
    let cerr = resolve_graph(&cycle).unwrap_err();
    assert!(cerr.contains("a -> b -> a"), "got: {cerr}");

    let conflict = vec![
        PkgManifest { name: "app".into(), version: "1.0.0".into(), deps: [("lib".into(), "^2.0.0".into())].into() },
        PkgManifest { name: "lib".into(), version: "1.2.0".into(), deps: BTreeMap::new() },
    ];
    let ferr = resolve_graph(&conflict).unwrap_err();
    assert!(ferr.contains("Version conflict"), "got: {ferr}");

    let ok = vec![
        PkgManifest { name: "app".into(), version: "1.0.0".into(), deps: [("z".into(), "^1.0.0".into()), ("a".into(), "^1.0.0".into())].into() },
        PkgManifest { name: "z".into(), version: "1.1.0".into(), deps: BTreeMap::new() },
        PkgManifest { name: "a".into(), version: "1.2.0".into(), deps: BTreeMap::new() },
    ];
    assert_eq!(resolve_graph(&ok).unwrap(), vec!["a", "z", "app"]);
}

#[test]
fn sha256_lockfile_roundtrip_and_tamper_detection() {
    let tmp = std::path::PathBuf::from("out/_pkg_test");
    let _ = fs::remove_dir_all(&tmp);
    let pkg_dir = tmp.join("cache/math");
    fs::create_dir_all(&pkg_dir).unwrap();
    fs::write(pkg_dir.join("lib.slp"), "fn add(a, b): return a + b\n").unwrap();
    let digest = hash_path_sha256(&pkg_dir).unwrap();
    assert_eq!(digest.len(), 64);

    let lock_path = tmp.join("shilp.lock");
    lock_write(
        &lock_path,
        &[LockEntry {
            pkg: "math".into(),
            version: "1.2.0".into(),
            sha256: digest.clone(),
            source: "local".into(),
            dependencies: vec![],
        }],
    )
    .unwrap();
    let lf = lock_read(&lock_path).unwrap();
    let deps: BTreeMap<String, String> = [("math".into(), "^1.0.0".into())].into();
    lock_verify(&lf, &deps, &tmp.join("cache")).unwrap();

    // Tamper file -> mismatch error
    fs::write(pkg_dir.join("lib.slp"), "fn add(a, b): return a - b\n").unwrap();
    let herr = lock_verify(&lf, &deps, &tmp.join("cache")).unwrap_err();
    assert!(herr.contains("integrity mismatch"), "got: {herr}");

    // Manifest drift -> drift error
    let bad_deps: BTreeMap<String, String> = [("math".into(), "^2.0.0".into())].into();
    let derr = lock_verify(&lf, &bad_deps, &tmp.join("cache")).unwrap_err();
    assert!(derr.contains("lockfile drift"), "got: {derr}");

    let _ = fs::remove_dir_all(&tmp);
}

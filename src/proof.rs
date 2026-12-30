use crate::ast::Building;
use crate::cache::content_hash;
use crate::vm_ast::VmStmt;
use serde_json::{json, Value};

pub fn arch_proof_json(file: &str, building: &Building, rules_ok: bool) -> String {
    let hash = content_hash(file);
    let rules: Vec<Value> = building
        .rules
        .iter()
        .map(|r| {
            json!({
                "name": r.name,
                "target": r.target,
                "clause": r.clause,
                "field": r.field,
                "op": r.op,
                "severity": if r.is_warn { "warning" } else { "error" },
            })
        })
        .collect();
    let waivers: Vec<Value> = building
        .waivers
        .iter()
        .map(|w| {
            json!({
                "rule": w.rule_name,
                "target": w.target_name,
                "reason": w.reason,
            })
        })
        .collect();
    let cert = json!({
        "file": file,
        "kind": "architecture",
        "sha256": hash,
        "building": building.name,
        "levels": building.levels.len(),
        "rules_ok": rules_ok,
        "rules": rules,
        "waivers": waivers,
    });
    serde_json::to_string_pretty(&cert).unwrap_or_default()
}

pub fn script_proof_json(file: &str, stmts: &[VmStmt], ok: bool, error: Option<&str>) -> String {
    let hash = content_hash(file);
    let mut contracts = Vec::new();
    for s in stmts {
        if let VmStmt::FnDef(name, params, ret_ty, meta, _, _) = s {
            contracts.push(json!({
                "fn": name,
                "params": params.iter().map(|(p, t)| json!({ "name": p, "type": t })).collect::<Vec<_>>(),
                "returns": ret_ty,
                "needs": meta.needs,
                "fails": meta.fails,
                "requires_count": meta.requires.len(),
                "ensures_count": meta.ensures.len(),
            }));
        }
    }
    let cert = json!({
        "file": file,
        "kind": "script",
        "sha256": hash,
        "ok": ok,
        "error": error,
        "functions": contracts,
    });
    serde_json::to_string_pretty(&cert).unwrap_or_default()
}

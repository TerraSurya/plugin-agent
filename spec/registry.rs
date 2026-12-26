//! Shared Cargo build input for pa-core identities and pa-adapters layouts.

use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

pub const ROOT: &str = "../../spec/platforms";

pub fn profiles() -> Vec<Value> {
    println!("cargo:rerun-if-changed={ROOT}");
    let mut profiles = Vec::new();
    let mut package_orders = BTreeSet::new();
    let mut target_orders = BTreeSet::new();
    let mut native_names = BTreeSet::new();
    let mut identities = BTreeSet::new();
    for entry in fs::read_dir(ROOT).expect("platform registry") {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "json") || path.ends_with("schema.json") {
            continue;
        }
        let data = fs::read_to_string(&path).unwrap();
        let profile: Value =
            serde_json::from_str(&data).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
        let id = profile["id"].as_str().expect("platform id");
        assert_eq!(
            Some(id),
            path.file_stem().unwrap().to_str(),
            "{}",
            path.display()
        );
        assert!(identities.insert(id.to_owned()), "duplicate platform {id}");
        let order = profile["package"]["order"].as_u64().expect("package order");
        assert!(
            package_orders.insert(order),
            "duplicate package order for {id}"
        );
        let target = &profile["target"];
        if !target.is_null() {
            let order = target["order"].as_u64().expect("target order");
            assert!(
                target_orders.insert(order),
                "duplicate target order for {id}"
            );
            let alias = target["id"].as_str().expect("target id");
            assert!(
                alias == id || identities.insert(alias.to_owned()),
                "duplicate target {alias}"
            );
            // This is the only identifier interpolated into generated Rust.
            let variant = target["variant"].as_str().expect("target variant");
            assert!(
                variant.starts_with(|c: char| c.is_ascii_uppercase())
                    && variant.bytes().all(|b| b.is_ascii_alphanumeric()),
                "invalid variant for {id}"
            );
        }
        if let Some(plugins) = profile["native_plugins"].as_object() {
            for name in plugins.keys() {
                assert!(
                    native_names.insert(name.clone()),
                    "duplicate native plugin {name}"
                );
            }
        }
        profiles.push(profile);
    }
    profiles.sort_by_key(|p| p["target"]["order"].as_u64().unwrap_or(u64::MAX));
    assert!(!profiles.is_empty(), "empty platform registry");
    profiles
}

pub fn emit(file: &str, source: String) {
    let out = std::env::var_os("OUT_DIR").unwrap();
    fs::write(Path::new(&out).join(file), source).unwrap();
}

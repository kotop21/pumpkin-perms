use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=Cargo.lock");

    let manifest_dir = env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".to_string());
    let cargo_toml =
        fs::read_to_string(Path::new(&manifest_dir).join("Cargo.toml")).unwrap_or_default();
    let cargo_lock =
        fs::read_to_string(Path::new(&manifest_dir).join("Cargo.lock")).unwrap_or_default();

    let api_full = extract_lock_package_version(&cargo_lock, "pumpkin-plugin-api")
        .or_else(|| extract_toml_dep_version(&cargo_toml, "pumpkin-plugin-api"))
        .unwrap_or_else(|| "unknown".to_string());
    let api_short = api_full
        .split('+')
        .next()
        .unwrap_or(api_full.as_str())
        .to_string();

    println!("cargo:rustc-env=PUMPKIN_API_VERSION={api_short}");
    println!("cargo:rustc-env=PUMPKIN_API_FULL_VERSION={api_full}");
}

fn extract_toml_dep_version(toml: &str, dep_name: &str) -> Option<String> {
    for line in toml.lines() {
        let clean = line.split('#').next().unwrap_or("").trim();
        if let Some((k, v)) = clean.split_once('=')
            && k.trim() == dep_name
        {
            let trimmed = v.trim();
            if trimmed.starts_with('"') || trimmed.starts_with('\'') {
                return Some(trimmed.trim_matches('"').trim_matches('\'').to_string());
            }
        }
    }
    None
}

fn extract_lock_package_version(lock: &str, pkg_name: &str) -> Option<String> {
    let mut in_pkg = false;
    let mut matched = false;
    for line in lock.lines() {
        let clean = line.trim();
        if clean == "[[package]]" {
            in_pkg = true;
            matched = false;
            continue;
        }
        if !in_pkg {
            continue;
        }
        if let Some((k, v)) = clean.split_once('=') {
            let key = k.trim();
            let val = v.trim().trim_matches('"');
            if key == "name" {
                matched = val == pkg_name;
            } else if matched && key == "version" {
                return Some(val.to_string());
            }
        }
    }
    None
}

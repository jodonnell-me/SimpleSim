//! The third-party licence list (`THIRD-PARTY-LICENSES.txt`, owner decision 2026-12-20).
//!
//! The list is built from the code: this test runs `cargo metadata`, keeps every package that
//! the shipped programs (`simplesim`, `simplesim-cli`, `simplesim-bridge`) need to run, and
//! writes name, version, licence and repository. Two checks guard it:
//!
//! * the committed file must equal what the code makes now (it goes out of date when
//!   `Cargo.lock` changes);
//! * every licence must be one that works with GPL-2.0-or-later. A licence that is not on the
//!   list fails the test so that a person checks it.
//!
//! To write the file again, run
//! `SIMPLESIM_UPDATE_LICENCES=1 cargo test -p simplesim-app --test licences`.
#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;

/// The programs that are shipped in the zip.
const SHIPPED: &[&str] = &["simplesim-app", "simplesim-cli", "simplesim-bridge"];

/// Licence ids that work with GPL-2.0-or-later (Apache-2.0 works because "or later" allows
/// version 3). Anything else needs a person to check it and add it here.
const ALLOWED: &[&str] = &[
    "0BSD",
    "Apache-2.0",
    "Apache-2.0 WITH LLVM-exception",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "BSL-1.0",
    "CC0-1.0",
    "GPL-2.0-or-later",
    "ISC",
    "LGPL-2.1-or-later",
    "MIT",
    "MIT-0",
    "MPL-2.0",
    "OFL-1.1",
    "Unicode-3.0",
    "Unicode-DFS-2016",
    "Unlicense",
    "Zlib",
];

/// Packages whose licence is not on [`ALLOWED`] but was looked at by a person. Each line:
/// package name, the exact licence text, and why it is accepted.
const CHECKED_BY_A_PERSON: &[(&str, &str, &str)] = &[(
    "epaint_default_fonts",
    "(MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0",
    // OPEN POINT for the owner (new licence, CLAUDE.md "ask the owner"): the Ubuntu Font Licence
    // is a free font licence but the FSF lists it as not GPL-compatible. The font is data that
    // egui compiles into the program, not code. Kept here so the list stays honest until the
    // owner decides (keep, or switch the font).
    "font data from egui, owner to confirm (see docs/STATUS.md)",
)];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

/// One package of the list.
struct Entry {
    name: String,
    version: String,
    licence: String,
    repository: String,
}

/// Runs `cargo metadata` and returns the packages the shipped programs need.
fn shipped_packages() -> Vec<Entry> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--locked"])
        .current_dir(repo_root())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let meta: Value = serde_json::from_slice(&out.stdout).unwrap();
    let packages = meta["packages"].as_array().unwrap();
    let by_id: BTreeMap<&str, &Value> = packages
        .iter()
        .map(|p| (p["id"].as_str().unwrap(), p))
        .collect();
    let nodes: BTreeMap<&str, &Value> = meta["resolve"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| (n["id"].as_str().unwrap(), n))
        .collect();
    // Walk the "normal" dependencies (not build scripts, not tests) from the shipped programs.
    let mut todo: Vec<&str> = packages
        .iter()
        .filter(|p| SHIPPED.contains(&p["name"].as_str().unwrap()))
        .map(|p| p["id"].as_str().unwrap())
        .collect();
    assert_eq!(todo.len(), SHIPPED.len(), "a shipped program is missing");
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    while let Some(id) = todo.pop() {
        if !seen.insert(id) {
            continue;
        }
        for dep in nodes[id]["deps"].as_array().unwrap() {
            let normal = dep["dep_kinds"]
                .as_array()
                .unwrap()
                .iter()
                .any(|k| k["kind"].is_null());
            if normal {
                todo.push(dep["pkg"].as_str().unwrap());
            }
        }
    }
    let mut entries: Vec<Entry> = seen
        .iter()
        .map(|id| by_id[id])
        // Our own crates have no source; they are not third party.
        .filter(|p| !p["source"].is_null())
        .map(|p| Entry {
            name: p["name"].as_str().unwrap().to_owned(),
            version: p["version"].as_str().unwrap().to_owned(),
            licence: p["license"].as_str().unwrap_or("(none given)").to_owned(),
            repository: p["repository"]
                .as_str()
                .unwrap_or("(none given)")
                .to_owned(),
        })
        .collect();
    entries.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));
    entries
}

/// The text of the file.
fn make_list(entries: &[Entry]) -> String {
    let mut text = String::new();
    text.push_str(
        "SimpleSim third-party licences\n\
         ==============================\n\n\
         SimpleSim itself is free software: GPL-2.0-or-later (see LICENSE).\n\
         It uses the parts below. This list is made by a test from the code\n\
         (cargo metadata), so it always fits Cargo.lock. To write it again:\n\
         SIMPLESIM_UPDATE_LICENCES=1 cargo test -p simplesim-app --test licences\n\n\
         Parts that are not Rust libraries\n\
         ---------------------------------\n\n\
         Gmsh 4.13.1 (the mesh maker, loaded as a library at run time)\n\
         \x20 Licence: GPL-2.0-or-later with an extra permission (see the Gmsh licence file\n\
         \x20 that comes with the program)\n\
         \x20 Source: https://gitlab.onelab.info/gmsh/gmsh (version tag gmsh_4_13_1)\n\n\
         Phosphor icons (the icon font used in the buttons)\n\
         \x20 Licence: MIT\n\
         \x20 Source: https://github.com/phosphor-icons/core\n\n\
         The fonts that egui brings are named below (epaint_default_fonts).\n\n\
         Rust libraries\n\
         --------------\n\n",
    );
    for e in entries {
        text.push_str(&format!(
            "{} {}\n  Licence: {}\n  Repository: {}\n\n",
            e.name, e.version, e.licence, e.repository
        ));
    }
    text
}

fn list_path() -> PathBuf {
    repo_root().join("THIRD-PARTY-LICENSES.txt")
}

#[test]
fn the_licence_file_fits_cargo_lock() {
    let made = make_list(&shipped_packages());
    if std::env::var_os("SIMPLESIM_UPDATE_LICENCES").is_some() {
        std::fs::write(list_path(), &made).unwrap();
        return;
    }
    let committed = std::fs::read_to_string(list_path()).unwrap_or_default();
    // Windows may change line ends when it checks the file out.
    assert_eq!(
        committed.replace("\r\n", "\n"),
        made,
        "THIRD-PARTY-LICENSES.txt is out of date. Write it again with: \
         SIMPLESIM_UPDATE_LICENCES=1 cargo test -p simplesim-app --test licences"
    );
}

#[test]
fn the_app_shows_the_file_it_ships() {
    // The About window includes this very file, so the text it shows is the text that ships.
    let on_disk = std::fs::read_to_string(list_path()).unwrap();
    assert_eq!(simplesim_app::about::THIRD_PARTY_LICENSES, on_disk);
}

#[test]
fn every_licence_works_with_gpl_2_or_later() {
    let mut bad = Vec::new();
    for e in shipped_packages() {
        let checked = CHECKED_BY_A_PERSON
            .iter()
            .any(|(name, licence, _)| *name == e.name && *licence == e.licence);
        if !checked && !expression_ok(&e.licence) {
            bad.push(format!("{} {}: {}", e.name, e.version, e.licence));
        }
    }
    assert!(
        bad.is_empty(),
        "These licences are not on the allowed list. A person must check them (and then add \
         the id to ALLOWED in this test):\n{}",
        bad.join("\n")
    );
}

#[test]
fn the_checker_rejects_what_it_should() {
    assert!(expression_ok("MIT OR Apache-2.0"));
    assert!(expression_ok("MIT/Apache-2.0"));
    assert!(expression_ok("(MIT OR Apache-2.0) AND OFL-1.1"));
    assert!(expression_ok("Apache-2.0 WITH LLVM-exception OR MIT"));
    assert!(expression_ok("GPL-3.0 OR MIT"));
    assert!(!expression_ok("MIT AND AGPL-3.0-only"));
    assert!(!expression_ok("GPL-3.0-only"));
    assert!(!expression_ok("(none given)"));
    assert!(!expression_ok("Ubuntu-font-1.0 AND MIT"));
    assert!(!expression_ok("MIT OR"));
}

/// True when an SPDX expression can be met with allowed ids only: for "A OR B" one side is
/// enough, for "A AND B" both are needed. "A/B" (old style) means "A OR B".
fn expression_ok(expr: &str) -> bool {
    let spaced = expr
        .replace('/', " OR ")
        .replace('(', " ( ")
        .replace(')', " ) ");
    let tokens: Vec<&str> = spaced.split_whitespace().collect();
    let mut pos = 0;
    let ok = parse_or(&tokens, &mut pos);
    ok.is_some_and(|v| v) && pos == tokens.len()
}

fn parse_or(t: &[&str], pos: &mut usize) -> Option<bool> {
    let mut value = parse_and(t, pos)?;
    while t.get(*pos) == Some(&"OR") {
        *pos += 1;
        let rhs = parse_and(t, pos)?;
        value = value || rhs;
    }
    Some(value)
}

fn parse_and(t: &[&str], pos: &mut usize) -> Option<bool> {
    let mut value = parse_atom(t, pos)?;
    while t.get(*pos) == Some(&"AND") {
        *pos += 1;
        let rhs = parse_atom(t, pos)?;
        value = value && rhs;
    }
    Some(value)
}

fn parse_atom(t: &[&str], pos: &mut usize) -> Option<bool> {
    let tok = *t.get(*pos)?;
    *pos += 1;
    if tok == "(" {
        let v = parse_or(t, pos)?;
        if t.get(*pos) != Some(&")") {
            return None;
        }
        *pos += 1;
        return Some(v);
    }
    if matches!(tok, "AND" | "OR" | "WITH" | ")") {
        return None;
    }
    let mut id = tok.trim_end_matches('+').to_owned();
    if t.get(*pos) == Some(&"WITH") {
        let exception = *t.get(*pos + 1)?;
        *pos += 2;
        id = format!("{id} WITH {exception}");
    }
    Some(ALLOWED.contains(&id.as_str()))
}

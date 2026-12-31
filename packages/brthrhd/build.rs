//! Puts the mods, their data and our artwork into the program.
//!
//! The mods are kept in `mods/` with their sources; what ships is each `dist` folder and the cosmetics' own resources.
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::{env, fs};

const SETS: [(&str, &str, &[&str]); 4] = [
    ("vconfig", "../../mods/v-config/dist", &["jar", "json"]),
    ("emotes", "../../mods/emotes/dist", &["jar", "json"]),
    ("cosmetics/mods", "../../mods/brthrhd-cosmetics/dist", &["jar"]),
    (
        "cosmetics",
        "../../mods/brthrhd-cosmetics/common/resources/assets/brthrhd_cosmetics",
        &["json", "png", "ttf"],
    ),
];

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(dir).unwrap_or_else(|err| panic!("{}: {err}", dir.display()));
    for entry in entries {
        let path = entry.expect("readable folder").path();
        if path.is_dir() {
            walk(&path, out);
        } else {
            out.push(path);
        }
    }
}

fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    let mut add = |name: &str, dir: PathBuf, kinds: &[&str]| {
        println!("cargo:rerun-if-changed={}", dir.display());
        let mut found = Vec::new();
        walk(&dir, &mut found);
        for file in found {
            let kind = file.extension().and_then(|e| e.to_str()).unwrap_or_default();
            if !kinds.contains(&kind) {
                continue;
            }
            let inside = file.strip_prefix(&dir).expect("found in there");
            let inside = inside.to_string_lossy().replace('\\', "/");
            files.push((format!("{name}/{inside}"), file));
        }
    };
    for (name, dir, kinds) in SETS {
        add(name, root.join(dir), kinds);
    }
    add("art", root.join("assets/art"), &["png"]);

    files.sort();
    let mut code = String::from("pub(super) static FILES: &[(&str, &[u8])] = &[\n");
    for (name, path) in &files {
        let path = fs::canonicalize(path).expect("exists");
        writeln!(code, "    ({name:?}, include_bytes!({:?})),", path.display().to_string()).expect("a string");
    }
    code.push_str("];\n");
    let out = PathBuf::from(env::var("OUT_DIR").expect("set by cargo")).join("bundled.rs");
    fs::write(out, code).expect("writable build folder");
    println!("cargo:rerun-if-changed=build.rs");
}

//! What a mod jar says about itself in its fabric.mod.json, and which other mods are inside it.

use serde_json::{Map, Value};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Seek};
use std::path::Path;
use zip::ZipArchive;

/// More than any mod's description of itself or a jar inside a jar has a reason to be
const MAX_ENTRY: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ModMeta {
    pub id: String,
    pub name: String,
    pub version: String,
    /// Mod id -> range, or a list of ranges
    pub depends: Map<String, Value>,
    /// The mods the game doesn't start with, in the same way
    pub breaks: Map<String, Value>,
}

impl ModMeta {
    #[must_use]
    pub fn from_json(o: &Value) -> Self {
        let text = |key: &str| o[key].as_str().unwrap_or_default().to_owned();
        let id = text("id");
        let name = text("name");
        Self {
            name: if name.is_empty() { id.clone() } else { name },
            version: text("version"),
            depends: o["depends"].as_object().cloned().unwrap_or_default(),
            breaks: o["breaks"].as_object().cloned().unwrap_or_default(),
            id,
        }
    }
}

/// What a mod jar is, needs and brings along
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ModJar {
    pub meta: ModMeta,
    /// The ids it goes by (its own and "provides") -> version
    pub own: BTreeMap<String, String>,
    /// The mods inside it, like the modules of Fabric API -> version
    pub nested: BTreeMap<String, String>,
}

/// Mods in the wild have line breaks inside their strings and a byte order mark in front, both of which Fabric reads
fn lenient_json(bytes: &[u8]) -> Option<Value> {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_start_matches('\u{feff}');
    if let Ok(value) = serde_json::from_str(text) {
        return Some(value);
    }
    let mut clean = String::with_capacity(text.len());
    let (mut inside, mut escaped) = (false, false);
    for c in text.chars() {
        match c {
            '"' if !escaped => inside = !inside,
            c if inside && c.is_control() => {
                clean.push(' ');
                escaped = false;
                continue;
            }
            _ => {}
        }
        escaped = inside && c == '\\' && !escaped;
        clean.push(c);
    }
    serde_json::from_str(&clean).ok()
}

fn entry<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str) -> Option<Vec<u8>> {
    let file = zip.by_name(name).ok()?;
    if file.size() > MAX_ENTRY {
        return None;
    }
    let mut out = Vec::with_capacity(usize::try_from(file.size()).ok()?);
    file.take(MAX_ENTRY).read_to_end(&mut out).ok()?;
    Some(out)
}

/// Keeps the newest when several jars bring the same mod, which is what Fabric loads
fn add_newest(to: &mut BTreeMap<String, String>, id: &str, version: &str) {
    let newer = to
        .get(id)
        .is_none_or(|have| crate::version::compare(version, have) != Ordering::Less);
    if newer {
        to.insert(id.to_owned(), version.to_owned());
    }
}

fn read<R: Read + Seek>(from: R, depth: u32) -> ModJar {
    let mut jar = ModJar::default();
    let Ok(mut zip) = ZipArchive::new(from) else {
        return jar;
    };
    let Some(json) = entry(&mut zip, "fabric.mod.json").and_then(|bytes| lenient_json(&bytes)) else {
        return jar;
    };
    jar.meta = ModMeta::from_json(&json);
    if jar.meta.id.is_empty() {
        return jar;
    }
    jar.own.insert(jar.meta.id.clone(), jar.meta.version.clone());
    for id in json["provides"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        jar.own.insert(id.to_owned(), jar.meta.version.clone());
    }
    if depth >= 3 {
        return jar;
    }
    for inner in json["jars"].as_array().into_iter().flatten().filter_map(|j| j["file"].as_str()) {
        let Some(bytes) = entry(&mut zip, inner) else {
            continue;
        };
        let child = read(Cursor::new(bytes), depth + 1);
        for (id, version) in child.own.iter().chain(&child.nested) {
            add_newest(&mut jar.nested, id, version);
        }
    }
    jar
}

impl ModJar {
    /// Empty when it isn't a jar, or isn't a Fabric mod
    #[must_use]
    pub fn read(path: &Path) -> Self {
        std::fs::File::open(path).map_or_else(|_| Self::default(), |f| read(std::io::BufReader::new(f), 0))
    }

    #[must_use]
    pub fn from_bytes(jar: &[u8]) -> Self {
        read(Cursor::new(jar), 0)
    }

    #[must_use]
    pub fn goes_by(&self, id: &str) -> bool {
        self.own.contains_key(id)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;

    /// A jar with these files in it
    pub(crate) fn make(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in files {
            out.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            out.write_all(bytes).unwrap();
        }
        out.finish().unwrap().into_inner()
    }

    #[test]
    fn reads_jars_inside_jars() {
        let module = make(&[("fabric.mod.json", br#"{"id":"rendering","version":"25.3","provides":["render"]}"#)]);
        let api = make(&[
            ("META-INF/jars/module.jar", &module),
            ("META-INF/jars/unlisted.jar", b"not a jar"),
            (
                "fabric.mod.json",
                br#"{"id":"api","name":"The API","version":"0.161","provides":["old-api"],
                     "depends":{"java":">=25"},"jars":[{"file":"META-INF/jars/module.jar"}]}"#,
            ),
        ]);
        let dir = polyio::testing::ScratchDir::new("brthrhd_jars");
        let path = dir.path().join("api.jar");
        std::fs::create_dir_all(dir.path()).unwrap();
        std::fs::write(&path, &api).unwrap();
        for jar in [ModJar::read(&path), ModJar::from_bytes(&api)] {
            assert_eq!(jar.meta.name, "The API");
            assert_eq!(jar.meta.depends["java"], ">=25");
            let pairs = |m: &BTreeMap<String, String>| -> Vec<String> { m.iter().map(|(k, v)| format!("{k} {v}")).collect() };
            assert_eq!(pairs(&jar.own), ["api 0.161", "old-api 0.161"]);
            assert_eq!(pairs(&jar.nested), ["render 25.3", "rendering 25.3"]);
        }
        assert!(ModJar::from_bytes(b"not a jar").own.is_empty());
        assert!(ModJar::read(&dir.path().join("missing.jar")).own.is_empty());
    }

    #[test]
    fn reads_untidy_descriptions() {
        let jar = make(&[(
            "fabric.mod.json",
            "\u{feff}{\"id\":\"m\",\"description\":\"two\nlines \\\" quoted\",\"version\":\"1\"}".as_bytes(),
        )]);
        assert_eq!(ModJar::from_bytes(&jar).meta.id, "m");
    }
}

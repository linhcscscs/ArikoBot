//! Puts every language file of the web UI (shared and per module) into one list, so a new module needs no edit here.
use std::{env, fs, path::PathBuf};

fn main() {
    let src = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../frontend/src");
    let mut dirs = vec![src.join("lang")];
    dirs.extend(fs::read_dir(src.join("modules")).unwrap().map(|m| m.unwrap().path().join("lang")).filter(|d| d.is_dir()));
    let mut out = String::new();
    for (name, code) in [("VI", "vi"), ("EN", "en"), ("ZH", "zh")] {
        out += &format!("pub const {name}: &[&str] = &[\n");
        for dir in &dirs {
            let file = dir.join(format!("{code}.json"));
            println!("cargo:rerun-if-changed={}", file.display());
            out += &format!("    include_str!({:?}),\n", file.canonicalize().unwrap());
        }
        out += "];\n";
    }
    fs::write(PathBuf::from(env::var("OUT_DIR").unwrap()).join("lang.rs"), out).unwrap();
}

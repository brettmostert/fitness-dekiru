//! For Android, lists the files in `assets/` so the app can carry them and unpack them on first
//! launch (`data::assets_dir`); a phone has no repo folder to read them from.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn main() {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets");
    println!("cargo:rerun-if-changed={}", assets.display());
    let mut files = Vec::new();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        walk(&assets, &mut files);
    }
    files.sort();
    let mut out = String::from("&[\n");
    for f in &files {
        let rel = f.strip_prefix(&assets).unwrap().to_string_lossy().replace('\\', "/");
        let abs = f.canonicalize().unwrap();
        writeln!(out, "    ({rel:?}, include_bytes!({:?}) as &[u8]),", abs.to_string_lossy()).unwrap();
    }
    out.push(']');
    let dest = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("bundled_assets.rs");
    std::fs::write(dest, out).unwrap();
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        println!("cargo:rerun-if-changed={}", p.display());
        if p.is_dir() {
            walk(&p, out);
        } else if !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) {
            out.push(p);
        }
    }
}

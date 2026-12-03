use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

fn content_type_for(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "json" => "application/json; charset=utf-8",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        _ => "application/octet-stream",
    }
}

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        println!("cargo:rerun-if-changed={}", path.display());
        if path.is_dir() {
            collect_files(root, &path, out);
        } else if path.is_file() {
            if let Ok(rel) = path.strip_prefix(root) {
                let key = rel.to_string_lossy().replace('\\', "/");
                out.push((key, path));
            }
        }
    }
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let dist_dir = manifest_dir.join("../pet-ui/dist");
    println!("cargo:rerun-if-changed={}", dist_dir.display());

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let dest = out_dir.join("embedded_ui.rs");
    let mut f = fs::File::create(&dest).expect("failed to create embedded_ui.rs");

    let mut files = Vec::new();
    if dist_dir.is_dir() {
        let abs_dist = fs::canonicalize(&dist_dir).unwrap_or(dist_dir);
        collect_files(&abs_dist, &abs_dist, &mut files);
    }

    writeln!(
        f,
        "pub fn get_embedded_asset(path: &str) -> Option<(&'static str, &'static [u8])> {{"
    )
    .unwrap();
    writeln!(f, "    match path {{").unwrap();
    for (key, abs_path) in &files {
        let mime = content_type_for(abs_path);
        let escaped_key = key.replace('\\', "\\\\").replace('"', "\\\"");
        let escaped_path = abs_path
            .to_string_lossy()
            .replace('\\', "\\\\")
            .replace('"', "\\\"");
        writeln!(
            f,
            "        \"{escaped_key}\" => Some((\"{mime}\", include_bytes!(\"{escaped_path}\"))),"
        )
        .unwrap();
    }
    writeln!(f, "        _ => None,").unwrap();
    writeln!(f, "    }}").unwrap();
    writeln!(f, "}}").unwrap();
}

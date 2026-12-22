use std::{env, fs, path::PathBuf};

// Embeds every icons/*.svg shipped in the repo into the exe as
// EMBEDDED_ICONS (key, svg source) pairs, so a standalone build carries its
// brand/generic icons with it. An icons/ folder next to the data config
// still overrides these at runtime (see icons.rs).
fn main() {
    println!("cargo:rerun-if-changed=icons");
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let icons_dir = manifest.join("icons");
    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    if let Ok(read_dir) = fs::read_dir(&icons_dir) {
        for entry in read_dir.flatten() {
            let path = entry.path();
            let is_svg = path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("svg"))
                && path.is_file();
            if is_svg {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    entries.push((stem.to_lowercase(), path));
                }
            }
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    let mut code = String::from("static EMBEDDED_ICONS: &[(&str, &str)] = &[\n");
    for (key, path) in entries {
        code.push_str(&format!(
            "    ({key:?}, include_str!(r#\"{}\"#)),\n",
            path.display()
        ));
    }
    code.push_str("];\n");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("embedded_icons.rs");
    fs::write(out, code).unwrap();
}

use std::{env, fs, path::PathBuf, process::Command};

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
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    fs::write(out_dir.join("embedded_icons.rs"), code).unwrap();

    embed_app_icon(&manifest, &out_dir);
}

// Embeds installer/rustmote.ico as the exe's application icon (resource ID
// 1: Explorer, shortcuts and the tray all pick it up) via the Windows SDK
// resource compiler. Missing rc.exe downgrades to a stock icon, not an
// error, so the build still works on machines without the SDK.
fn embed_app_icon(manifest: &PathBuf, out_dir: &PathBuf) {
    println!("cargo:rerun-if-changed=installer/rustmote.ico");
    let ico = manifest.join("installer").join("rustmote.ico");
    if !ico.exists() {
        return;
    }
    let Some(rc) = find_rc_exe() else {
        println!("cargo:warning=rc.exe not found; exe will use the stock icon");
        return;
    };
    let rc_file = out_dir.join("rustmote.rc");
    let res_file = out_dir.join("rustmote.res");
    // rc.exe treats backslashes in strings as escapes (\r broke the path);
    // forward slashes work fine and need no escaping.
    let rc_text = format!("1 ICON \"{}\"\n", ico.display().to_string().replace('\\', "/"));
    if fs::write(&rc_file, rc_text).is_err() {
        return;
    }
    let output = Command::new(&rc)
        .args(["/nologo", "/fo", &res_file.to_string_lossy(), &rc_file.to_string_lossy()])
        .output();
    match output {
        Ok(out) if out.status.success() => {
            println!("cargo:rustc-link-arg-bins={}", res_file.display());
        }
        Ok(out) => {
            let detail = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let detail = if detail.is_empty() {
                String::from_utf8_lossy(&out.stdout).trim().to_string()
            } else {
                detail
            };
            println!("cargo:warning=rc.exe failed: {detail}");
        }
        Err(e) => println!("cargo:warning=could not run rc.exe: {e}"),
    }
}

fn find_rc_exe() -> Option<PathBuf> {
    for root in [
        r"C:\Program Files (x86)\Windows Kits\10\bin",
        r"C:\Program Files\Windows Kits\10\bin",
    ] {
        let Ok(versions) = fs::read_dir(root) else {
            continue;
        };
        let mut candidates: Vec<PathBuf> = versions
            .flatten()
            .map(|v| v.path().join("x64").join("rc.exe"))
            .filter(|p| p.exists())
            .collect();
        candidates.sort();
        if let Some(found) = candidates.pop() {
            return Some(found);
        }
    }
    None
}

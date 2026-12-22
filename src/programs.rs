// Búsqueda de programas instalados y resolución de nombres pelados.
//
// Catálogo para el selector de /setup: accesos directos del menú Inicio
// (resueltos a su exe o a su shell:AppsFolder\...), registro de
// desinstalados y App Paths. Sin nada corriendo en segundo plano: se
// genera bajo demanda al abrir el buscador.
//
// Resolvedor al lanzar: un `cmd` sin ruta (spotify.exe) se busca en App
// Paths, el PATH y las carpetas típicas, para que funcione sin ruta exacta.

use std::collections::HashSet;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Once;

use serde::Serialize;
use windows::Win32::System::Com::{CLSCTX_ALL, CoIncrementMTAUsage, IPersistFile, STGM_READ};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegEnumKeyExW,
    RegOpenKeyExW, RegQueryValueExW,
};
use windows::Win32::UI::Shell::{IShellLinkW, SLGP_RAWPATH, ShellLink};
use windows::core::{Interface, PCWSTR, PWSTR};

#[derive(Serialize, Clone)]
pub(crate) struct ProgramCandidate {
    pub(crate) name: String,
    pub(crate) path: String,
}

static MTA: Once = Once::new();

fn ensure_mta() {
    // Igual que en bluetooth.rs: mantener el MTA vivo todo el proceso para
    // que ningún puntero COM cacheado quede colgando entre llamadas.
    MTA.call_once(|| {
        let _ = unsafe { CoIncrementMTAUsage() };
    });
    let _ = unsafe {
        windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        )
    };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn pwstr_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn expand_env(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let name = &after[..end];
                match std::env::var(name) {
                    Ok(v) => out.push_str(&v),
                    Err(_) => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn parse_display_icon(v: &str) -> Option<String> {
    let v = v.trim();
    let raw = if let Some(rest) = v.strip_prefix('"') {
        let end = rest.find('"')?;
        &rest[..end]
    } else {
        v.split(',').next()?
    };
    let raw = expand_env(raw.trim());
    if raw.to_ascii_lowercase().ends_with(".exe") {
        Some(raw)
    } else {
        None
    }
}

fn parse_app_path_value(v: &str) -> Option<String> {
    let v = v.trim();
    if let Some(rest) = v.strip_prefix('"') {
        let end = rest.find('"')?;
        return Some(expand_env(&rest[..end]));
    }
    let lower = v.to_ascii_lowercase();
    if let Some(idx) = lower.find(".exe") {
        return Some(expand_env(v[..idx + 4].trim()));
    }
    let first = v.split_whitespace().next()?;
    Some(expand_env(first))
}

// ── Registro de Windows ──

fn reg_query_string(hkey: HKEY, subkey: &str, value: Option<&str>) -> Option<String> {
    let sub_w = wide(subkey);
    let mut opened = HKEY::default();
    let err = unsafe { RegOpenKeyExW(hkey, PCWSTR(sub_w.as_ptr()), None, KEY_READ, &mut opened) };
    if err.ok().is_err() {
        return None;
    }
    let result = reg_query_string_open(opened, value);
    unsafe {
        let _ = RegCloseKey(opened);
    }
    result
}

fn reg_query_string_open(hkey: HKEY, value: Option<&str>) -> Option<String> {
    let name_w: Vec<u16>;
    let name_ptr = match value {
        Some(v) => {
            name_w = wide(v);
            PCWSTR(name_w.as_ptr())
        }
        None => PCWSTR(std::ptr::null()),
    };
    let mut size: u32 = 0;
    let err = unsafe { RegQueryValueExW(hkey, name_ptr, None, None, None, Some(&mut size)) };
    if err.ok().is_err() || size == 0 {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    let err = unsafe {
        RegQueryValueExW(
            hkey,
            name_ptr,
            None,
            None,
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        )
    };
    if err.ok().is_err() {
        return None;
    }
    let units: Vec<u16> = buf
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let s = String::from_utf16_lossy(&units);
    let trimmed = s.trim_end_matches('\0').trim().to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

fn reg_subkeys(hkey: HKEY, subkey: &str) -> Vec<String> {
    let sub_w = wide(subkey);
    let mut opened = HKEY::default();
    let err = unsafe { RegOpenKeyExW(hkey, PCWSTR(sub_w.as_ptr()), None, KEY_READ, &mut opened) };
    if err.ok().is_err() {
        return Vec::new();
    }
    let mut names = Vec::new();
    let mut idx: u32 = 0;
    loop {
        let mut buf = vec![0u16; 512];
        let mut len = buf.len() as u32;
        let err = unsafe {
            RegEnumKeyExW(
                opened,
                idx,
                Some(PWSTR(buf.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
        };
        if err.ok().is_err() {
            break;
        }
        names.push(String::from_utf16_lossy(&buf[..len as usize]));
        idx += 1;
    }
    unsafe {
        let _ = RegCloseKey(opened);
    }
    names
}

// ── Accesos directos del menú Inicio ──

fn resolve_lnk(path: &Path) -> Option<String> {
    let link: IShellLinkW =
        unsafe { windows::Win32::System::Com::CoCreateInstance(&ShellLink, None, CLSCTX_ALL) }
            .ok()?;
    let persist: IPersistFile = link.cast().ok()?;
    let wide_path: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe { persist.Load(PCWSTR(wide_path.as_ptr()), STGM_READ) }.ok()?;

    let mut buf = [0u16; 1024];
    unsafe { link.GetPath(&mut buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32) }.ok()?;
    let target = pwstr_to_string(&buf);
    if target.is_empty() {
        return None;
    }
    if Path::new(&target)
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("explorer.exe"))
    {
        let mut argbuf = [0u16; 1024];
        unsafe { link.GetArguments(&mut argbuf) }.ok()?;
        let args = pwstr_to_string(&argbuf);
        let args = args.trim().trim_matches('"');
        if args.to_ascii_lowercase().contains("shell:appsfolder") {
            return Some(args.to_string());
        }
        return None;
    }
    if Path::new(&target).exists() {
        Some(target)
    } else {
        None
    }
}

fn collect_lnks(dir: &Path, out: &mut Vec<ProgramCandidate>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_lnks(&path, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
        {
            let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if let Some(target) = resolve_lnk(&path) {
                out.push(ProgramCandidate {
                    name: name.to_string(),
                    path: target,
                });
            }
        }
    }
}

// ── Registro: desinstalados y App Paths ──

fn loose(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn uninstall_candidates() -> Vec<ProgramCandidate> {
    let roots: [(HKEY, &str); 3] = [
        (
            HKEY_LOCAL_MACHINE,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
    ];
    let mut out = Vec::new();
    for (hive, uninstall) in roots {
        for sub in reg_subkeys(hive, uninstall) {
            let full = format!(r"{uninstall}\{sub}");
            let Some(display) = reg_query_string(hive, &full, Some("DisplayName")) else {
                continue;
            };
            let display = display.trim().to_string();
            if display.is_empty() {
                continue;
            }
            let exe = reg_query_string(hive, &full, Some("DisplayIcon"))
                .and_then(|v| parse_display_icon(&v))
                .filter(|p| Path::new(p).exists())
                .or_else(|| {
                    let loc = reg_query_string(hive, &full, Some("InstallLocation"))?;
                    let expanded = expand_env(loc.trim());
                    let dir = Path::new(&expanded);
                    let mut exes: Vec<PathBuf> = std::fs::read_dir(dir)
                        .ok()?
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| {
                            p.is_file()
                                && p.extension()
                                    .and_then(|e| e.to_str())
                                    .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                        })
                        .collect();
                    if exes.len() == 1 {
                        exes.pop().map(|p| p.to_string_lossy().into_owned())
                    } else {
                        let want = loose(&display);
                        exes.into_iter()
                            .find(|p| {
                                p.file_stem()
                                    .and_then(|s| s.to_str())
                                    .is_some_and(|stem| loose(stem) == want)
                            })
                            .map(|p| p.to_string_lossy().into_owned())
                    }
                });
            if let Some(exe) = exe {
                out.push(ProgramCandidate {
                    name: display,
                    path: exe,
                });
            }
        }
    }
    out
}

fn app_paths_candidates() -> Vec<ProgramCandidate> {
    let mut out = Vec::new();
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        for sub in reg_subkeys(hive, r"Software\Microsoft\Windows\CurrentVersion\App Paths") {
            let full = format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{sub}");
            let Some(raw) = reg_query_string(hive, &full, None) else {
                continue;
            };
            let Some(path) = parse_app_path_value(&raw) else {
                continue;
            };
            if !Path::new(&path).exists() {
                continue;
            }
            let stem = sub
                .strip_suffix(".exe")
                .or_else(|| sub.strip_suffix(".EXE"))
                .unwrap_or(&sub)
                .to_string();
            out.push(ProgramCandidate { name: stem, path });
        }
    }
    out
}

fn dedupe_sort(mut items: Vec<ProgramCandidate>) -> Vec<ProgramCandidate> {
    // Canonizar cuando la ruta existe: fusiona alias y ruta real del mismo
    // exe (p. ej. el alias WindowsApps de wt.exe y su ruta de paquete).
    let mut seen = HashSet::new();
    items.retain(|c| {
        let key = std::fs::canonicalize(&c.path)
            .map(|p| p.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_else(|_| c.path.to_ascii_lowercase());
        seen.insert(key)
    });
    items.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.path.cmp(&b.path))
    });
    items
}

pub(crate) fn catalog() -> Vec<ProgramCandidate> {
    ensure_mta();
    let mut out: Vec<ProgramCandidate> = Vec::new();
    if let Ok(appdata) = std::env::var("APPDATA") {
        collect_lnks(
            &Path::new(&appdata).join(r"Microsoft\Windows\Start Menu\Programs"),
            &mut out,
        );
    }
    if let Ok(programdata) = std::env::var("PROGRAMDATA") {
        collect_lnks(
            &Path::new(&programdata).join(r"Microsoft\Windows\Start Menu\Programs"),
            &mut out,
        );
    }
    out.extend(uninstall_candidates());
    out.extend(app_paths_candidates());
    dedupe_sort(out)
}

// ── Resolución de nombres pelados al lanzar ──

fn app_path_lookup(exe_name: &str) -> Option<String> {
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        let full = format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{exe_name}");
        if let Some(raw) = reg_query_string(hive, &full, None) {
            if let Some(path) = parse_app_path_value(&raw) {
                if Path::new(&path).exists() {
                    return Some(path);
                }
            }
        }
    }
    None
}

fn well_known_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(v) = std::env::var("LOCALAPPDATA") {
        let base = PathBuf::from(&v);
        roots.push(base.join("Microsoft\\WindowsApps"));
        roots.push(base.join("Programs"));
        roots.push(base);
    }
    for var in ["ProgramFiles", "ProgramFiles(x86)", "PROGRAMDATA"] {
        if let Ok(v) = std::env::var(var) {
            roots.push(PathBuf::from(v));
        }
    }
    roots
}

fn resolve_one(exe_name: &str) -> Option<String> {
    if let Some(p) = app_path_lookup(exe_name) {
        return Some(p);
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let cand = dir.join(exe_name);
            if cand.is_file() {
                return Some(cand.to_string_lossy().into_owned());
            }
        }
    }
    for root in well_known_roots() {
        let direct = root.join(exe_name);
        if direct.is_file() {
            return Some(direct.to_string_lossy().into_owned());
        }
        if let Ok(entries) = std::fs::read_dir(&root) {
            for entry in entries.flatten() {
                let sub = entry.path();
                if sub.is_dir() {
                    let cand = sub.join(exe_name);
                    if cand.is_file() {
                        return Some(cand.to_string_lossy().into_owned());
                    }
                }
            }
        }
    }
    None
}

pub(crate) fn resolve_bare(name: &str) -> Option<String> {
    let mut candidates = vec![name.to_string()];
    if !name.contains('.') {
        candidates.push(format!("{name}.exe"));
    }
    if name.eq_ignore_ascii_case("terminal.exe") {
        candidates.push("wt.exe".to_string());
    }
    for cand in &candidates {
        if let Some(p) = resolve_one(cand) {
            return Some(p);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_display_icon_handles_quotes_and_index() {
        assert_eq!(
            parse_display_icon(r#""C:\Apps\app.exe",0"#).as_deref(),
            Some(r"C:\Apps\app.exe")
        );
        assert_eq!(
            parse_display_icon(r"C:\Apps\app.exe,0").as_deref(),
            Some(r"C:\Apps\app.exe")
        );
        assert_eq!(parse_display_icon(r"C:\Apps\app.ico,0"), None);
    }

    #[test]
    fn dedupe_keeps_first_and_sorts_by_name() {
        let items = vec![
            ProgramCandidate {
                name: "Zeta".into(),
                path: r"C:\a\z.exe".into(),
            },
            ProgramCandidate {
                name: "Alpha".into(),
                path: r"C:\a\a.exe".into(),
            },
            ProgramCandidate {
                name: "Alpha copia".into(),
                path: r"c:\A\A.exe".into(),
            },
        ];
        let out = dedupe_sort(items);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].name, "Alpha");
        assert_eq!(out[1].name, "Zeta");
    }
}

use std::process::Command;

use crate::constants::APP_NAME;

// Windows autostart = a value under HKCU\...\CurrentVersion\Run. Shelling
// out to reg.exe keeps this to a few lines with no unsafe registry calls;
// it only runs when the /setup switch is read or flipped.
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

pub(crate) fn is_enabled() -> bool {
    Command::new("reg")
        .args(["query", RUN_KEY, "/v", APP_NAME])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

pub(crate) fn set_enabled(on: bool) -> Result<(), String> {
    let mut cmd = Command::new("reg");
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        cmd.args([
            "add",
            RUN_KEY,
            "/v",
            APP_NAME,
            "/t",
            "REG_SZ",
            "/d",
            &format!("\"{}\"", exe.display()),
            "/f",
        ]);
    } else {
        cmd.args(["delete", RUN_KEY, "/v", APP_NAME, "/f"]);
    }
    let output = cmd.output().map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

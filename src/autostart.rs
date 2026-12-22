use windows::{
    Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
        RegSetValueExW,
    },
    core::PCWSTR,
};

use crate::constants::APP_NAME;

// Windows autostart = a value under HKCU\...\CurrentVersion\Run. Done with
// the registry API directly: shelling out to reg.exe from the (windowless)
// release exe makes Windows flash a temporary console window per call.
const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

const ERROR_SUCCESS: u32 = 0;
const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_MORE_DATA: u32 = 234;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

struct RunKey(HKEY);

impl Drop for RunKey {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn open_run_key(write: bool) -> Result<RunKey, String> {
    let subkey = wide(RUN_SUBKEY);
    let mut key = HKEY::default();
    let err = unsafe {
        if write {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut key,
                None,
            )
        } else {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                None,
                KEY_READ,
                &mut key,
            )
        }
    };
    if err.0 == ERROR_SUCCESS {
        Ok(RunKey(key))
    } else {
        Err(format!("registry open failed (error {})", err.0))
    }
}

pub(crate) fn is_enabled() -> bool {
    let Ok(key) = open_run_key(false) else {
        return false;
    };
    let name = wide(APP_NAME);
    let mut buffer = vec![0u8; 1024];
    let mut size = buffer.len() as u32;
    let err = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR(name.as_ptr()),
            None,
            None,
            Some(buffer.as_mut_ptr()),
            Some(&mut size),
        )
    };
    // Present (even if the value is longer than the buffer) counts as on.
    err.0 == ERROR_SUCCESS || err.0 == ERROR_MORE_DATA
}

pub(crate) fn set_enabled(on: bool) -> Result<(), String> {
    let key = open_run_key(true)?;
    let name = wide(APP_NAME);
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let data: Vec<u8> = wide(&format!("\"{}\"", exe.display()))
            .iter()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        let err = unsafe {
            RegSetValueExW(key.0, PCWSTR(name.as_ptr()), None, REG_SZ, Some(&data))
        };
        if err.0 == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(format!("registry write failed (error {})", err.0))
        }
    } else {
        let err = unsafe { RegDeleteValueW(key.0, PCWSTR(name.as_ptr())) };
        // Already absent is fine: the goal state is reached either way.
        if err.0 == ERROR_SUCCESS || err.0 == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(format!("registry delete failed (error {})", err.0))
        }
    }
}

// Selección de salida de audio de Windows: enumerar endpoints (wasapi) y
// fijar el predeterminado vía IPolicyConfig (COM no documentado, slot 13),
// igual que SoundSwitch. Sin herramientas externas: todo dentro del exe.
// Las funciones públicas deben llamarse desde spawn_blocking (apartamento COM).

use std::ffi::c_void;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use serde::Serialize;
use tokio::sync::broadcast;
use wasapi::{Device, DeviceEnumerator, Direction};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::System::Com::CLSCTX_ALL;

#[derive(Serialize)]
pub(crate) struct AudioDeviceInfo {
    pub(crate) id: String,
    pub(crate) name: String,
}

#[derive(Serialize)]
pub(crate) struct AudioState {
    pub(crate) devices: Vec<AudioDeviceInfo>,
    pub(crate) default_id: String,
    pub(crate) volume: f32,
    pub(crate) muted: bool,
}

fn enumerate() -> Result<(DeviceEnumerator, Vec<AudioDeviceInfo>), String> {
    let enumerator = DeviceEnumerator::new().map_err(|e| e.to_string())?;
    let collection = enumerator
        .get_device_collection(Direction::Render)
        .map_err(|e| e.to_string())?;
    let mut devices = Vec::new();
    for dev in &collection {
        let dev = dev.map_err(|e| e.to_string())?;
        devices.push(AudioDeviceInfo {
            id: dev.get_id().map_err(|e| e.to_string())?,
            name: dev.get_friendlyname().unwrap_or_else(|_| "?".into()),
        });
    }
    Ok((enumerator, devices))
}

fn endpoint_volume(device: &Device) -> Option<(f32, bool)> {
    let vol: IAudioEndpointVolume = unsafe {
        device
            .as_immdevice()
            .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            .ok()?
    };
    let level = unsafe { vol.GetMasterVolumeLevelScalar() }.ok()?;
    let muted = unsafe { vol.GetMute() }.ok()?.as_bool();
    Some((level, muted))
}

pub(crate) fn get_state() -> Result<AudioState, String> {
    let _ = wasapi::initialize_mta();
    let (enumerator, devices) = enumerate()?;
    let default = enumerator
        .get_default_device(Direction::Render)
        .map_err(|e| e.to_string())?;
    let default_id = default.get_id().map_err(|e| e.to_string())?;
    let (volume, muted) = endpoint_volume(&default).unwrap_or((0.5, false));
    Ok(AudioState {
        devices,
        default_id,
        volume,
        muted,
    })
}

pub(crate) fn set_volume(level: f32) -> Result<(), String> {
    let _ = wasapi::initialize_mta();
    let enumerator = DeviceEnumerator::new().map_err(|e| e.to_string())?;
    let default = enumerator
        .get_default_device(Direction::Render)
        .map_err(|e| e.to_string())?;
    let vol: IAudioEndpointVolume = unsafe {
        default
            .as_immdevice()
            .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            .map_err(|e| e.to_string())?
    };
    unsafe { vol.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), std::ptr::null()) }
        .map_err(|e| e.to_string())
}

// ── Vigía de volumen: polling cada 2 s, evento solo si cambia ──
// Hilo dedicado que mantiene su apartamento MTA durante toda la vida del
// proceso. Si volume_sync está apagado, no lee nada y no emite eventos.
pub(crate) fn watch_volume(events: broadcast::Sender<&'static str>, enabled: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let _ = wasapi::initialize_mta();
        let Ok(enumerator) = DeviceEnumerator::new() else {
            return;
        };
        let mut last: Option<(i32, bool)> = None;
        loop {
            std::thread::sleep(Duration::from_secs(2));
            if !enabled.load(Ordering::Relaxed) || events.receiver_count() == 0 {
                last = None;
                continue;
            }
            let current = enumerator
                .get_default_device(Direction::Render)
                .ok()
                .and_then(|d| endpoint_volume(&d))
                .map(|(level, muted)| ((level * 100.0).round() as i32, muted));
            if let Some(cur) = current {
                if last.is_some_and(|prev| prev != cur) {
                    let _ = events.send("volume");
                }
                last = Some(cur);
            } else {
                last = None;
            }
        }
    });
}

// ── Fijar el predeterminado vía IPolicyConfig (slot 13) ──
#[repr(C)]
struct Guid {
    d1: u32,
    d2: u16,
    d3: u16,
    d4: [u8; 8],
}

// CLSID CPolicyConfigClient {870af99c-171d-4f9e-af0d-e63df40c2bc9}
// IID IPolicyConfig       {f8679f50-850a-41cf-9c72-430f290290c8}
const CLSID_POLICY_CLIENT: Guid = Guid {
    d1: 0x870a_f99c,
    d2: 0x171d,
    d3: 0x4f9e,
    d4: [0xaf, 0x0d, 0xe6, 0x3d, 0xf4, 0x0c, 0x2b, 0xc9],
};
const IID_POLICY_CONFIG: Guid = Guid {
    d1: 0xf867_9f50,
    d2: 0x850a,
    d3: 0x41cf,
    d4: [0x9c, 0x72, 0x43, 0x0f, 0x29, 0x02, 0x90, 0xc8],
};

type Filler = unsafe extern "system" fn(*mut c_void) -> i32;

#[repr(C)]
struct PolicyVTable {
    query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    _f3: Filler,
    _f4: Filler,
    _f5: Filler,
    _f6: Filler,
    _f7: Filler,
    _f8: Filler,
    _f9: Filler,
    _f10: Filler,
    _f11: Filler,
    _f12: Filler,
    // Slot 13: SetDefaultEndpoint(PCWSTR deviceId, ERole role)
    set_default_endpoint: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> i32,
    _f14: Filler,
}

#[repr(C)]
struct PolicyConfig {
    vtable: *const PolicyVTable,
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoCreateInstance(
        rclsid: *const Guid,
        p_outer: *mut c_void,
        cls_context: u32,
        riid: *const Guid,
        ppv: *mut *mut c_void,
    ) -> i32;
}

pub(crate) fn set_default(device_id: &str) -> Result<(), String> {
    let _ = wasapi::initialize_mta();
    let (_, devices) = enumerate()?;
    if !devices.iter().any(|d| d.id == device_id) {
        return Err("Dispositivo no encontrado.".into());
    }
    let wide: Vec<u16> = device_id.encode_utf16().chain([0]).collect();
    unsafe {
        let mut factory: *mut PolicyConfig = std::ptr::null_mut();
        let hr = CoCreateInstance(
            &CLSID_POLICY_CLIENT,
            std::ptr::null_mut(),
            0x17, // CLSCTX_ALL como u32 para el FFI manual
            &IID_POLICY_CONFIG,
            &mut factory as *mut _ as *mut *mut c_void,
        );
        if hr < 0 {
            return Err(format!("CoCreateInstance falló: 0x{hr:08x}"));
        }
        let mut result = Ok(());
        for role in [0, 1, 2] {
            let set_default = (*(*factory).vtable).set_default_endpoint;
            let hr = set_default(factory as *mut c_void, wide.as_ptr(), role);
            if hr < 0 {
                result = Err(format!("SetDefaultEndpoint (rol {role}): 0x{hr:08x}"));
                break;
            }
        }
        let release = (*(*factory).vtable).release;
        release(factory as *mut c_void);
        result
    }
}

// Bluetooth del PC: encender/apagar la radio vía WinRT (Windows.Devices.Radios).
// Debe llamarse desde spawn_blocking (apartamento COM MTA).

use std::sync::Once;
use std::time::Duration;

use serde::Serialize;
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Win32::System::Com::CoIncrementMTAUsage;
use windows_future::IAsyncOperation;

#[derive(Serialize)]
pub(crate) struct BluetoothState {
    pub(crate) supported: bool,
    pub(crate) on: bool,
}

static MTA: Once = Once::new();

fn wait<T: windows::core::RuntimeType>(op: IAsyncOperation<T>) -> windows::core::Result<T> {
    loop {
        match op.Status() {
            Ok(s) if s.0 == 1 => return op.GetResults(), // Completed
            Ok(s) if s.0 >= 2 => return op.GetResults(), // Canceled/Error: propagar error
            Ok(_) => std::thread::sleep(Duration::from_millis(5)),
            Err(e) => return Err(e),
        }
    }
}

fn init_com() {
    // CoIncrementMTAUsage mantiene vivo el MTA durante toda la vida del proceso.
    // Si solo usásemos CoInitializeEx por hilo, al cerrar Tokio un hilo ocioso
    // de spawn_blocking (10 s) Windows desmonta el MTA e invalida el puntero de
    // factoría cacheado por windows_core::imp::FactoryCache (0xc0000005).
    MTA.call_once(|| {
        let _ = unsafe { CoIncrementMTAUsage() };
    });
}

fn find_bluetooth_radio() -> Result<Option<Radio>, String> {
    let radios =
        wait(Radio::GetRadiosAsync().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    for i in 0..radios.Size().unwrap_or(0) {
        let Ok(radio) = radios.GetAt(i) else { continue };
        if radio
            .Kind()
            .map(|k| k == RadioKind::Bluetooth)
            .unwrap_or(false)
        {
            return Ok(Some(radio));
        }
    }
    Ok(None)
}

pub(crate) fn get_state() -> Result<BluetoothState, String> {
    init_com();
    match find_bluetooth_radio()? {
        Some(radio) => {
            let on = radio.State().map(|s| s == RadioState::On).unwrap_or(false);
            Ok(BluetoothState {
                supported: true,
                on,
            })
        }
        None => Ok(BluetoothState {
            supported: false,
            on: false,
        }),
    }
}

pub(crate) fn set(on: bool) -> Result<(), String> {
    init_com();
    let radio = find_bluetooth_radio()?.ok_or("Este PC no tiene Bluetooth.")?;
    let target = if on { RadioState::On } else { RadioState::Off };
    wait(radio.SetStateAsync(target).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(())
}

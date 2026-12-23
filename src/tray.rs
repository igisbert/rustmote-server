use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        UI::{
            Shell::{
                NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_SETVERSION,
                NOTIFYICONDATAW, NOTIFYICON_VERSION_4, Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
                DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetCursorPos, GetMessageW,
                GetWindowLongPtrW, HICON, LoadIconW, MF_SEPARATOR, MF_STRING,
                MSG, PostMessageW, PostQuitMessage, RegisterClassW, SetForegroundWindow,
                SetWindowLongPtrW, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON,
                TrackPopupMenu, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP,
                WM_CLOSE, WM_COMMAND, WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONDBLCLK, WM_NULL,
                WM_RBUTTONUP, WNDCLASSW,
            },
        },
    },
    core::{PCWSTR, w},
};

pub(crate) enum TrayCommand {
    OpenSetup,
    OpenFiles,
    ToggleServer,
    Exit,
}

const TRAY_MESSAGE: u32 = WM_APP + 1;
const ID_OPEN_SETUP: u32 = 1001;
const ID_OPEN_FILES: u32 = 1002;
const ID_TOGGLE_SERVER: u32 = 1003;
const ID_EXIT: u32 = 1004;

struct TrayCtx {
    commands: tokio::sync::mpsc::UnboundedSender<TrayCommand>,
    server_running: Arc<AtomicBool>,
}

// Runs the Win32 message loop on this thread; sends TrayCommands to the
// async side, which owns the HTTP server lifecycle.
pub(crate) fn run(
    commands: tokio::sync::mpsc::UnboundedSender<TrayCommand>,
    server_running: Arc<AtomicBool>,
) {
    let _ = run_inner(Box::leak(Box::new(TrayCtx {
        commands,
        server_running,
    })));
}

fn run_inner(ctx: &'static mut TrayCtx) -> windows::core::Result<()> {
    unsafe {
        let instance: windows::Win32::Foundation::HINSTANCE =
            windows::Win32::System::LibraryLoader::GetModuleHandleW(None)?.into();
        let class_atom = RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: w!("RustmoteTray"),
            ..Default::default()
        });
        if class_atom == 0 {
            return Err(windows::core::Error::from_thread());
        }
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("RustmoteTray"),
            w!("Rustmote"),
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )?;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ctx as *mut TrayCtx as isize);

        // Resource ID 1 is our own icon, embedded in the exe by build.rs
        // (installer/rustmote.ico); LoadIconW picks the best-sized frame.
        let icon: HICON = LoadIconW(Some(instance), PCWSTR(1 as *const u16))?;
        let mut nid = NOTIFYICONDATAW::default();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = TRAY_MESSAGE;
        nid.hIcon = icon;
        for (slot, ch) in nid.szTip.iter_mut().zip("Rustmote".encode_utf16()) {
            *slot = ch;
        }
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
        nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &nid);

        let mut msg = MSG::default();
        loop {
            let ret = GetMessageW(&mut msg, None, 0, 0);
            if ret.0 == -1 || ret.0 == 0 {
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        Ok(())
    }
}

unsafe fn ctx(hwnd: HWND) -> Option<&'static TrayCtx> {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if ptr == 0 {
        None
    } else {
        Some(unsafe { &*(ptr as *const TrayCtx) })
    }
}

unsafe fn show_menu(hwnd: HWND, ctx: &TrayCtx) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
        let setup_label = wide("Abrir configuración");
        let files_label = wide("Enviar archivos");
        let server_label = wide(if ctx.server_running.load(Ordering::Relaxed) {
            "Detener servidor"
        } else {
            "Iniciar servidor"
        });
        let exit_label = wide("Salir");
        let _ = AppendMenuW(menu, MF_STRING, ID_OPEN_SETUP as usize, PCWSTR(setup_label.as_ptr()));
        let _ = AppendMenuW(menu, MF_STRING, ID_OPEN_FILES as usize, PCWSTR(files_label.as_ptr()));
        let _ = AppendMenuW(menu, MF_STRING, ID_TOGGLE_SERVER as usize, PCWSTR(server_label.as_ptr()));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, ID_EXIT as usize, PCWSTR(exit_label.as_ptr()));

        let _ = SetForegroundWindow(hwnd);
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            Some(0),
            hwnd,
            None,
        );
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match msg {
            WM_COMMAND => {
                if let Some(ctx) = ctx(hwnd) {
                    let _ = match wparam.0 & 0xffff {
                        x if x == ID_OPEN_SETUP as usize => ctx.commands.send(TrayCommand::OpenSetup),
                        x if x == ID_OPEN_FILES as usize => ctx.commands.send(TrayCommand::OpenFiles),
                        x if x == ID_TOGGLE_SERVER as usize => {
                            ctx.commands.send(TrayCommand::ToggleServer)
                        }
                        x if x == ID_EXIT as usize => {
                            let _ = ctx.commands.send(TrayCommand::Exit);
                            let _ = DestroyWindow(hwnd);
                            Ok(())
                        }
                        _ => Ok(()),
                    };
                }
                LRESULT(0)
            }
            WM_CONTEXTMENU => {
                if let Some(ctx) = ctx(hwnd) {
                    show_menu(hwnd, ctx);
                }
                LRESULT(0)
            }
            x if x == TRAY_MESSAGE => {
                if let Some(ctx) = ctx(hwnd) {
                    match lparam.0 & 0xffff {
                        y if y == WM_LBUTTONDBLCLK as isize => {
                            let _ = ctx.commands.send(TrayCommand::OpenSetup);
                        }
                        y if y == WM_RBUTTONUP as isize => show_menu(hwnd, ctx),
                        _ => {}
                    }
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
                if ptr != 0 {
                    drop(Box::from_raw(ptr as *mut TrayCtx));
                }
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

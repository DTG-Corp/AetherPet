#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{
    menu::{MenuBuilder, MenuItemBuilder},
    tray::TrayIconBuilder,
    Emitter, Manager, RunEvent, WindowEvent,
};

struct DaemonProcess(Mutex<Option<Child>>);

#[tauri::command]
fn set_click_through(window: tauri::Window, ignore: bool) -> Result<(), String> {
    window
        .set_ignore_cursor_events(ignore)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn resize_pet_window(window: tauri::Window, width: f64, height: f64) -> Result<(), String> {
    window
        .set_size(tauri::Size::Logical(tauri::LogicalSize { width, height }))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn open_dashboard_window(app: tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("dashboard") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
        let _ = win.emit("refresh-dashboard", ());
    }
}

#[tauri::command]
fn quit_app(app: tauri::AppHandle) {
    app.exit(0);
}

fn find_daemon_binary() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join("monitor-daemon");
            if sibling.exists() {
                return Some(sibling);
            }
        }
    }
    let candidates = [
        PathBuf::from("target/release/monitor-daemon"),
        PathBuf::from("target/debug/monitor-daemon"),
        PathBuf::from("../../../target/release/monitor-daemon"),
        PathBuf::from("../../../target/debug/monitor-daemon"),
    ];
    candidates.into_iter().find(|p| p.exists())
}

fn daemon_already_running() -> bool {
    TcpStream::connect_timeout(
        &"127.0.0.1:7878".parse().unwrap(),
        Duration::from_millis(150),
    )
    .is_ok()
}

fn open_url_in_browser(url: &str) {
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg(url).spawn();
    #[cfg(target_os = "windows")]
    let _ = Command::new("cmd").args(["/C", "start", "", url]).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = Command::new("xdg-open").arg(url).spawn();
}

fn stop_child_daemon(state: &DaemonProcess) {
    if let Ok(mut guard) = state.0.lock() {
        if let Some(mut child) = guard.take() {
            #[cfg(unix)]
            {
                let pid = child.id().to_string();
                let _ = Command::new("kill").args(["-TERM", &pid]).status();
                let deadline = std::time::Instant::now() + Duration::from_secs(3);
                while std::time::Instant::now() < deadline {
                    match child.try_wait() {
                        Ok(Some(_)) => return,
                        Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                        Err(_) => break,
                    }
                }
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn main() {
    let app = tauri::Builder::default()
        .manage(DaemonProcess(Mutex::new(None)))
        .invoke_handler(tauri::generate_handler![
            set_click_through,
            resize_pet_window,
            open_dashboard_window,
            quit_app
        ])
        .on_window_event(|window, event| {
            if window.label() == "dashboard" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .setup(|app| {
            if let Some(win) = app.get_webview_window("pet") {
                let _ = win.center();
                let _ = win.show();
                let _ = win.set_always_on_top(true);
                let _ = win.set_focus();
            }

            let open_dash = MenuItemBuilder::with_id("dashboard", "Open Dashboard").build(app)?;
            let open_web = MenuItemBuilder::with_id("web_ui", "Open Web UI").build(app)?;
            let center_pet = MenuItemBuilder::with_id("center_pet", "Center Pet").build(app)?;
            let exit_item = MenuItemBuilder::with_id("exit", "Exit AetherPet").build(app)?;
            let tray_menu = MenuBuilder::new(app)
                .items(&[&open_dash, &open_web, &center_pet, &exit_item])
                .build()?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&tray_menu)
                .tooltip("AetherPet LLM Monitor")
                .on_menu_event(|app_handle, event| match event.id().as_ref() {
                    "dashboard" => {
                        open_dashboard_window(app_handle.clone());
                    }
                    "web_ui" => {
                        open_url_in_browser("http://127.0.0.1:7878/?view=dashboard");
                    }
                    "center_pet" => {
                        if let Some(win) = app_handle.get_webview_window("pet") {
                            let _ = win.center();
                            let _ = win.show();
                            let _ = win.set_always_on_top(true);
                            let _ = win.set_focus();
                        }
                    }
                    "exit" => {
                        app_handle.exit(0);
                    }
                    _ => {}
                });
            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            tray_builder.build(app)?;

            if !daemon_already_running() {
                if let Some(bin) = find_daemon_binary() {
                    if let Ok(child) = Command::new(bin)
                        .args(["--mode", "mitm", "--auto-setup", "run"])
                        .spawn()
                    {
                        if let Ok(mut guard) = app.state::<DaemonProcess>().0.lock() {
                            *guard = Some(child);
                        }
                    }
                }
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building AetherPet UI");

    app.run(|app_handle, event| {
        if matches!(event, RunEvent::Exit | RunEvent::ExitRequested { .. }) {
            stop_child_daemon(&app_handle.state::<DaemonProcess>());
        }
    });
}

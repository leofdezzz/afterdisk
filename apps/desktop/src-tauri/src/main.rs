#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use afterdisk_app::Service;
use afterdisk_core::store::Store;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tauri::{Manager, State};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;

/// The single entry point for the interface. Runs off the UI thread.
#[tauri::command(async)]
fn rpc(
    service: State<'_, Arc<Service>>,
    name: String,
    args: serde_json::Value,
) -> Result<serde_json::Value, String> {
    service.call(&name, args).map_err(|e| e.to_string())
}

/// Shows an item in the system's file manager. Never opens or runs the item.
#[tauri::command(async)]
fn reveal(app: tauri::AppHandle, base: String, path: String) -> Result<(), String> {
    let full = PathBuf::from(base).join(path);
    // The item may be from the past: fall back to the nearest folder left.
    let target = full.ancestors().find(|p| p.exists()).ok_or("nothing left at that path")?;
    app.opener().reveal_item_in_dir(target).map_err(|e| e.to_string())
}

fn main() {
    let store = match Store::open_default() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("afterdisk: cannot open history: {e}");
            std::process::exit(1);
        }
    };
    let service = Arc::new(Service::new(store));
    let scheduler = service.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(60));
            scheduler.tick();
        }
    });
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .setup({
            let service = service.clone();
            move |app| {
                let handle = app.handle().clone();
                service.set_notifier(move |title, text| {
                    // Notifications are a courtesy; the app shows the same facts.
                    let _ = handle.notification().builder().title(title).body(text).show();
                });
                service.sync_watch(false);
                Ok(())
            }
        })
        .manage(service)
        .invoke_handler(tauri::generate_handler![rpc, reveal])
        .run(tauri::generate_context!())
        .expect("run Afterdisk");
}

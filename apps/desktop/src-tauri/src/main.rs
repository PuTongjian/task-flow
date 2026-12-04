#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use task_flow_core::{Core, Operation};
use tauri::{
    AppHandle, Manager, RunEvent, State, WindowEvent,
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
};
use tokio_util::sync::CancellationToken;

struct Services {
    core: Core,
    stop: CancellationToken,
    quitting: AtomicBool,
    stopped: CancellationToken,
}

#[tauri::command]
async fn dispatch(services: State<'_, Services>, operation: Operation) -> Result<Value, String> {
    services
        .core
        .dispatch(operation, &services.stop)
        .await
        .map_err(|error| format!("{error:#}"))
}

fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn shutdown(app: &AppHandle) {
    let services = app.state::<Services>();
    if services.quitting.swap(true, Ordering::AcqRel) {
        return;
    }
    services.stop.cancel();
    let stopped = services.stopped.clone();
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        stopped.cancelled().await;
        handle.exit(0);
    });
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(|app| {
            let core = tauri::async_runtime::block_on(async {
                Core::open(task_flow_core::data_dir()?).await
            })?;
            let stop = CancellationToken::new();
            let stopped = CancellationToken::new();
            app.manage(Services {
                core: core.clone(),
                stop: stop.clone(),
                stopped: stopped.clone(),
                quitting: AtomicBool::new(false),
            });
            tauri::async_runtime::spawn(async move {
                if let Err(error) = core.serve_worker(stop).await {
                    eprintln!("Task Flow Worker: {error:#}");
                }
                stopped.cancel();
            });
            let open = MenuItem::with_id(app, "show", "打开 Task Flow", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "退出 Task Flow", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &quit])?;
            let mut tray = TrayIconBuilder::new()
                .tooltip("Task Flow")
                .menu(&menu)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => show(app),
                    "quit" => shutdown(app),
                    _ => {}
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![dispatch])
        .build(tauri::generate_context!())
        .expect("无法启动 Task Flow")
        .run(|app, event| match event {
            RunEvent::ExitRequested { api, .. }
                if !app.state::<Services>().stopped.is_cancelled() =>
            {
                api.prevent_exit();
                shutdown(app);
            }
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { .. } => show(app),
            _ => {}
        });
}

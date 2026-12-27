#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod commands;
mod converter;
mod detection;
mod overlays;
mod shortcuts;
mod updates;
use lazymidi_core::runtime::Runtime;
use tauri::Manager;

fn main() {
    let mut arguments = std::env::args_os().skip(1);
    let command = arguments.next();
    match command.as_deref().and_then(|s| s.to_str()) {
        Some(flag @ ("--transkun-worker" | "--transkun-probe")) => {
            std::process::exit(converter::transcription_child(
                arguments.collect(),
                flag == "--transkun-probe",
            ));
        }
        Some("--verify-native-engine") => {
            if let Err(error) = converter::verify_engine(arguments.collect()) {
                eprintln!("{error}");
                std::process::exit(1);
            }
            return;
        }
        _ => {}
    }
    let smoke_path = if command.is_some_and(|a| a == "--smoke-test") {
        arguments.next().map(std::path::PathBuf::from)
    } else {
        None
    };
    let runtime = if let Some(path) = &smoke_path {
        Runtime::start_at(path.with_extension("settings.json"))
    } else {
        Runtime::start()
    }
    .expect("Cannot create application worker threads");
    let smoke_flags: Vec<_> = arguments.collect();
    let smoke_manual = smoke_path.is_some() && smoke_flags.iter().any(|a| a == "--manual");
    let smoke_overlays = smoke_path.is_some() && smoke_flags.iter().any(|a| a == "--overlays");
    let smoke_converter = smoke_path.is_some() && smoke_flags.iter().any(|a| a == "--converter");
    let converter = converter::Converter::default();
    let converter_cancel = converter.cancel.clone();
    tauri::Builder::default()
        .register_asynchronous_uri_scheme_protocol("converter", |context, request, responder| {
            let handle = context.app_handle().clone();
            std::thread::spawn(move || responder.respond(converter::media(&handle, request)));
        })
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(commands::App {
            runtime,
            operations: std::sync::Mutex::new(()),
            smoke_path,
            smoke_manual,
            smoke_overlays,
            smoke_converter,
            scroll_keys: Default::default(),
            sheet: std::sync::Mutex::new(serde_json::json!({"text":""})),
            sheet_generation: std::sync::atomic::AtomicU64::new(0),
            visualizer: std::sync::Mutex::new(serde_json::json!({"revision":0})),
            converter: std::sync::Mutex::new(converter),
            converter_cancel,
        })
        .invoke_handler(tauri::generate_handler![
            detection::transpose_preview,
            shortcuts::sheet_shortcuts,
            commands::get_state,
            commands::native_smoke_ready,
            commands::app_command,
            commands::import_file,
            commands::export_file,
            commands::save_project,
            commands::load_project,
            commands::shutdown,
            updates::check_for_update,
            updates::open_update_release,
            overlays::open_overlay,
            overlays::overlay_options,
            overlays::overlay_sheet,
            overlays::get_sheet,
            converter::manual::manual_transposes,
            overlays::transpose_imported_sheet,
            overlays::export_qwerty_image,
            overlays::export_piano_sheet,
            overlays::generate_sheet,
            overlays::open_visualizer,
            overlays::get_visualizer,
            converter::converter_request,
            converter::converter_status,
            converter::converter_install,
            converter::converter_use_environment,
            converter::converter_stop,
            converter::converter_pick,
            converter::converter_open_cookies,
            converter::converter_export
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                use tauri::Emitter;
                let mut shortcuts = None;
                let mut geometry_saved = std::time::Instant::now();
                let mut last_emitted_sequence: Option<u64> = None;
                let mut last_sheet = 0;
                let mut last_read = 0;
                let mut monitor_was_visible = false;
                loop {
                    let state = handle.state::<commands::App>();
                    state
                        .runtime
                        .wait_for_transpose(std::time::Duration::from_millis(34));
                    if state.runtime.is_stopped() {
                        break;
                    }
                    if geometry_saved.elapsed() >= std::time::Duration::from_secs(1) {
                        overlays::save_all(&handle);
                        geometry_saved = std::time::Instant::now();
                    }
                    let mut snapshot = state.runtime.snapshot();
                    let monitor_visible = crate::shortcuts::monitor_visible(&handle);
                    if monitor_visible
                        && state
                            .sheet_generation
                            .load(std::sync::atomic::Ordering::SeqCst)
                            > last_sheet
                    {
                        if let Err(error) =
                            commands::pick_up_sheet(&state, &mut snapshot, &mut last_sheet)
                        {
                            let _ = handle.emit("module-error", error);
                        }
                    }
                    let opened = monitor_visible
                        && (overlays::START_MONITOR
                            .swap(false, std::sync::atomic::Ordering::AcqRel)
                            || !monitor_was_visible);
                    monitor_was_visible = monitor_visible;
                    let bindings = &snapshot.settings.profile().transpose;
                    if opened
                        && snapshot.settings.show_transposer
                        && !snapshot.transpose.armed
                        && !snapshot.transpose.busy
                        && !snapshot.transpose.editing
                        && bindings.up.is_some()
                        && bindings.down.is_some()
                    {
                        if let Ok(armed) =
                            state
                                .runtime
                                .command(lazymidi_core::runtime::Command::Transpose {
                                    action: "arm".into(),
                                    value: None,
                                    index: None,
                                })
                        {
                            snapshot = armed;
                        }
                    }
                    if monitor_visible
                        && snapshot.transpose.detecting
                        && snapshot.transpose.job != last_read
                    {
                        last_read = snapshot.transpose.job;
                        detection::start(handle.clone(), &snapshot);
                    }
                    // macOS does not emit a resize event when a window is minimized.
                    if snapshot.transpose.armed
                        && !monitor_visible
                        && (snapshot.transpose.detecting
                            || handle.get_webview_window("monitor").is_some())
                    {
                        match state
                            .runtime
                            .command(lazymidi_core::runtime::Command::Transpose {
                                action: "pause".into(),
                                value: None,
                                index: None,
                            }) {
                            Ok(paused) => snapshot = paused,
                            Err(error) => {
                                let _ = handle.emit("module-error", error);
                            }
                        }
                    }
                    if !snapshot.settings.show_converter && !state.smoke_converter {
                        state
                            .converter_cancel
                            .store(true, std::sync::atomic::Ordering::Release);
                        if let Ok(mut converter) = state.converter.try_lock() {
                            converter.stop();
                        }
                    }
                    for (name, enabled) in [
                        ("monitor", snapshot.settings.show_transposer),
                        (
                            "visualizer",
                            snapshot.settings.show_converter || state.smoke_converter,
                        ),
                        (
                            "sheet",
                            snapshot.settings.show_transposer || snapshot.settings.show_converter,
                        ),
                    ] {
                        if !enabled {
                            if let Some(w) = handle.get_webview_window(name) {
                                if w.is_visible().unwrap_or(false) {
                                    let _ = w.close();
                                }
                            }
                        }
                    }
                    let desired = (
                        snapshot.settings.show_transposer,
                        state
                            .scroll_keys
                            .lock()
                            .is_ok_and(|keys| keys.iter().any(Option::is_some))
                            && shortcuts::sheet_visible(&handle),
                        snapshot.transpose.editing,
                        monitor_visible,
                        crate::shortcuts::MONITOR_REVISION
                            .load(std::sync::atomic::Ordering::SeqCst),
                        snapshot.settings.profile().transpose.clone(),
                    );
                    if shortcuts.as_ref() != Some(&desired)
                        && (state.smoke_path.is_none() || state.smoke_manual)
                    {
                        let installer = handle.clone();
                        let _ = handle.run_on_main_thread(move || {
                            let state = installer.state::<commands::App>();
                            if let Err(error) =
                                crate::shortcuts::install(&installer, &state.runtime.snapshot())
                            {
                                let _ = installer.emit("module-error", error);
                                let _ = state.runtime.command(
                                    lazymidi_core::runtime::Command::Transpose {
                                        action: "pause".into(),
                                        value: None,
                                        index: None,
                                    },
                                );
                            }
                        });
                        shortcuts = Some(desired);
                    }
                    if last_emitted_sequence != Some(snapshot.state_sequence) {
                        last_emitted_sequence = Some(snapshot.state_sequence);
                        let _ = handle.emit("state", snapshot);
                    }
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                if window.label() == "monitor"
                    && (matches!(
                        event,
                        tauri::WindowEvent::CloseRequested { .. } | tauri::WindowEvent::Destroyed
                    ) || matches!(event, tauri::WindowEvent::Resized(_))
                        && window.is_minimized().unwrap_or(true))
                {
                    if let Err(error) = shortcuts::suspend(window.app_handle()) {
                        use tauri::Emitter;
                        let _ = window.app_handle().emit("module-error", error);
                    }
                }
                if window.label() == "sheet" {
                    use tauri::Emitter;
                    if matches!(
                        event,
                        tauri::WindowEvent::Resized(_)
                            | tauri::WindowEvent::Focused(_)
                            | tauri::WindowEvent::CloseRequested { .. }
                    ) {
                        let visible = !matches!(event, tauri::WindowEvent::CloseRequested { .. })
                            && window.is_visible().unwrap_or(false)
                            && !window.is_minimized().unwrap_or(true);
                        let _ = window.emit("sheet-visibility", visible);
                    }
                }
                if matches!(
                    event,
                    tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_)
                ) {
                    overlays::save_geometry(window);
                }
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    overlays::save_geometry(window);
                    if window.label() == "visualizer" || window.label() == "sheet" {
                        use tauri::Emitter;
                        api.prevent_close();
                        let _ = window.emit(&format!("{}-visibility", window.label()), false);
                        let _ = window.hide();
                    }
                }
                return;
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let handle = window.app_handle().clone();
                std::thread::spawn(move || {
                    let state = handle.state::<commands::App>();
                    let _ = state
                        .runtime
                        .command(lazymidi_core::runtime::Command::Panic);
                    let dirty = state.runtime.snapshot().project_dirty;
                    if dirty {
                        use tauri_plugin_dialog::{
                            DialogExt, MessageDialogButtons, MessageDialogKind,
                        };
                        if !handle
                            .dialog()
                            .message("The project has unsaved changes. Close without saving?")
                            .title("lazymidi")
                            .kind(MessageDialogKind::Warning)
                            .buttons(MessageDialogButtons::OkCancel)
                            .blocking_show()
                        {
                            return;
                        }
                    }
                    overlays::save_all(&handle);
                    state
                        .converter_cancel
                        .store(true, std::sync::atomic::Ordering::Release);
                    state
                        .converter
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .stop();
                    state.runtime.stop();
                    handle.exit(0);
                });
            }
        })
        .run(tauri::generate_context!())
        .expect("Desktop runtime failed");
}

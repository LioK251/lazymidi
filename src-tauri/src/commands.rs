use lazymidi_core::{
    config,
    runtime::{Command, Runtime, Snapshot},
    sequencer::Project,
};
use serde::Serialize;
use std::{path::PathBuf, sync::Mutex};
use tauri::{Manager, State};

pub struct App {
    pub runtime: Runtime,
    pub operations: Mutex<()>,
    pub smoke_path: Option<PathBuf>,
    pub smoke_manual: bool,
    pub smoke_overlays: bool,
    pub smoke_converter: bool,
    pub scroll_keys: Mutex<[Option<String>; 2]>,
    pub sheet: Mutex<serde_json::Value>,
    pub sheet_generation: std::sync::atomic::AtomicU64,
    pub visualizer: Mutex<serde_json::Value>,
    pub converter: Mutex<crate::converter::Converter>,
    pub converter_cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
}
#[derive(Debug, Serialize)]
pub struct Error {
    code: &'static str,
    message: String,
}
impl From<String> for Error {
    fn from(message: String) -> Self {
        Self {
            code: "operation_failed",
            message,
        }
    }
}
#[tauri::command]
pub fn get_state(app: State<App>) -> serde_json::Value {
    let mut value = serde_json::to_value(app.runtime.snapshot()).expect("Snapshot serializes");
    value["native_smoke"] = serde_json::Value::Bool(app.smoke_path.is_some() && !app.smoke_manual);
    value["native_smoke_overlays"] = serde_json::Value::Bool(app.smoke_overlays);
    value["native_smoke_converter"] = serde_json::Value::Bool(app.smoke_converter);
    value
}
#[tauri::command]
pub async fn native_smoke_ready(app: tauri::AppHandle, error: Option<String>) -> Result<(), Error> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<App>();
        let path = state
            .smoke_path
            .as_ref()
            .ok_or_else(|| "Native smoke mode is not enabled.".to_string())?;
        let snapshot = state.runtime.snapshot();
        let mut overlays = Vec::new();
        let mut audio = None;
        if error.is_none() {
        if state.smoke_overlays {
            for name in ["monitor", "sheet"] {
                let window = app.get_webview_window(name)
                    .ok_or_else(|| format!("{name} did not open"))?;
                if !window.is_visible().map_err(|e| e.to_string())? {
                    return Err(format!("{name} is not visible"));
                }
                if window.is_decorated().map_err(|e| e.to_string())? != cfg!(target_os = "macos")
                    || cfg!(target_os = "macos") && (!window.is_closable().map_err(|e| e.to_string())?
                        || !window.is_minimizable().map_err(|e| e.to_string())?
                        || !window.is_maximizable().map_err(|e| e.to_string())?) {
                    return Err(format!("{name} has incorrect platform window controls"));
                }
                overlays.push(name);
            }
        }
        if snapshot.qwerty_enabled || snapshot.analog_enabled || snapshot.sdk_version.is_some() {
            return Err("Optional output/SDK unexpectedly initialized on startup.".to_string());
        }
        if state.smoke_converter && !state.converter.lock().map_err(|e| e.to_string())?
            .status.lock().map_err(|e| e.to_string())?.running {
            return Err("Native converter service did not start.".into());
        }
        if state.smoke_converter {
            let visualizer=app.get_webview_window("visualizer").ok_or("Visualizer did not open.")?;
            if !visualizer.is_visible().map_err(|e|e.to_string())?||visualizer.is_always_on_top().map_err(|e|e.to_string())? {return Err("Visualizer window options failed.".into());}
            if visualizer.is_decorated().map_err(|e|e.to_string())? != cfg!(target_os = "macos")
                || cfg!(target_os = "macos") && (!visualizer.is_closable().map_err(|e|e.to_string())?
                    || !visualizer.is_minimizable().map_err(|e|e.to_string())?
                    || !visualizer.is_maximizable().map_err(|e|e.to_string())?) {return Err("Visualizer has incorrect platform window controls.".into());}
            let wav = path.with_extension("wav");
            if wav.is_file() {
                audio = Some(crate::converter::smoke_audio(&app, &wav)?);
            }
        }
        }
        config::atomic_save(
            path,
            &serde_json::json!({"native_frontend_ready":error.is_none(),"error":error,"overlays":overlays,"converter":state.smoke_converter,"audio":audio,"snapshot":snapshot}),
        )?;
        if let Some(message) = &error {
            eprintln!("Native smoke check failed: {message}");
        }
        state
            .converter_cancel
            .store(true, std::sync::atomic::Ordering::Release);
        state
            .converter
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .stop();
        state.runtime.stop();
        app.exit(i32::from(error.is_some()));
        Ok::<_, String>(())
    })
    .await
    .map_err(|e| Error::from(e.to_string()))?
    .map_err(Error::from)
}
#[tauri::command]
pub async fn app_command(app: tauri::AppHandle, command: Command) -> Result<Snapshot, Error> {
    tauri::async_runtime::spawn_blocking(move || apply_command(&app.state::<App>(), command))
        .await
        .map_err(|e| Error::from(e.to_string()))?
        .map_err(Error::from)
}

fn apply_command(app: &App, command: Command) -> Result<Snapshot, String> {
    let _guard = app
        .operations
        .lock()
        .map_err(|_| "Command lock unavailable.".to_string())?;
    if let Command::Settings {
        settings,
        expected_revision,
    }
    | Command::SheetSettings {
        settings,
        expected_revision,
    } = &command
    {
        settings.validate()?;
        for profile in &settings.profiles {
            crate::shortcuts::validate(profile)?;
        }
        if let Some(keys) = settings.page_scroll.as_ref().filter(|keys| keys.enabled) {
            let scroll =
                [&keys.next, &keys.previous].map(|key| (!key.is_empty()).then(|| key.clone()));
            crate::shortcuts::validate_keys(settings.profile(), &scroll)?;
        }
        let previous = app.runtime.snapshot();
        if *expected_revision != previous.revision {
            return Err("Preferences changed. Reload your draft before applying.".into());
        }
        // Disk failure must not apply a half-saved configuration in memory.
        config::atomic_save(&app.runtime.settings_path, settings)?;
        return match app.runtime.command(command) {
            Ok(snapshot) => {
                if previous.settings.profile() != snapshot.settings.profile() {
                    crate::shortcuts::MONITOR_REVISION
                        .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                }
                Ok(snapshot)
            }
            Err(error) => {
                config::atomic_save(&app.runtime.settings_path, &previous.settings)
                    .map_err(|save| format!("{error}; rollback save failed: {save}"))?;
                Err(error)
            }
        };
    }
    app.runtime.command(command)
}

pub fn pick_up_sheet(
    app: &App,
    snapshot: &mut Snapshot,
    last_sheet: &mut u64,
) -> Result<(), String> {
    if (snapshot.transpose.busy && !snapshot.transpose.detecting)
        || snapshot.transpose.editing
        || !snapshot.settings.show_transposer
    {
        return Ok(());
    }
    let Ok(sheet) = app.sheet.try_lock() else {
        return Ok(());
    };
    let Some(revision) = sheet["revision"].as_u64() else {
        return Ok(());
    };
    if revision <= *last_sheet {
        return Ok(());
    }
    *last_sheet = revision;
    let Some(text) = sheet["text"].as_str() else {
        return Ok(());
    };
    let sequence = lazymidi_core::qwerty_sheet::transpose_sequence(text)?;
    if sequence.is_empty() {
        return Ok(());
    }
    if sequence == snapshot.settings.profile().transpose.sequence
        && snapshot.transpose.selected == 0
        && !(snapshot.transpose.armed && snapshot.settings.detect_transposition)
    {
        return Ok(());
    }
    let mut settings = snapshot.settings.clone();
    let profile = settings
        .profiles
        .iter_mut()
        .find(|p| p.id == settings.selected_profile)
        .ok_or("Selected profile is unavailable.")?;
    profile.transpose.sequence = sequence;
    *snapshot = apply_command(
        app,
        Command::SheetSettings {
            settings,
            expected_revision: snapshot.revision,
        },
    )?;
    Ok(())
}
#[tauri::command]
pub async fn import_file(path: PathBuf) -> Result<lazymidi_core::config::Profile, Error> {
    tauri::async_runtime::spawn_blocking(move || {
        let value: serde_json::Value = config::read_json(&path)?;
        config::import_profile(&value.to_string())
    })
    .await
    .map_err(|e| Error::from(e.to_string()))?
    .map_err(Error::from)
}
#[tauri::command]
pub async fn export_file(app: tauri::AppHandle, path: PathBuf, kind: String) -> Result<(), Error> {
    tauri::async_runtime::spawn_blocking(move || {
        let app = app.state::<App>();
        let snapshot = app.runtime.command(Command::CommitRecording)?;
        match kind.as_str() {
            "profile" => config::atomic_save(
                &path,
                &serde_json::json!({"version":1,"profile":snapshot.settings.profile()}),
            ),
            "analog" => config::atomic_save(&path, &snapshot.settings.profile().analog),
            "diagnostics" => config::atomic_save(&path, &snapshot),
            _ => Err("Unknown export type.".into()),
        }
    })
    .await
    .map_err(|e| Error::from(e.to_string()))?
    .map_err(Error::from)
}
#[tauri::command]
pub async fn save_project(app: tauri::AppHandle, path: PathBuf) -> Result<Snapshot, Error> {
    tauri::async_runtime::spawn_blocking(move || {
        let app = app.state::<App>();
        let _guard = app
            .operations
            .lock()
            .map_err(|_| "Command lock unavailable.".to_string())?;
        let snapshot = app.runtime.command(Command::CommitRecording)?;
        snapshot.project.validate()?;
        config::atomic_save(&path, &snapshot.project)?;
        app.runtime.command(Command::ProjectSaved {
            project: snapshot.project,
        })
    })
    .await
    .map_err(|e| Error::from(e.to_string()))?
    .map_err(Error::from)
}
#[tauri::command]
pub async fn load_project(app: tauri::AppHandle, path: PathBuf) -> Result<Snapshot, Error> {
    tauri::async_runtime::spawn_blocking(move || {
        let app = app.state::<App>();
        let _guard = app
            .operations
            .lock()
            .map_err(|_| "Command lock unavailable.".to_string())?;
        let project: Project = config::read_json(&path)?;
        project.validate()?;
        let snapshot = app.runtime.command(Command::Transport {
            action: "stop".into(),
        })?;
        app.runtime.command(Command::Project {
            project: project.clone(),
            expected_revision: snapshot.revision,
        })?;
        app.runtime.command(Command::ProjectSaved { project })
    })
    .await
    .map_err(|e| Error::from(e.to_string()))?
    .map_err(Error::from)
}
#[tauri::command]
pub async fn shutdown(app: tauri::AppHandle) -> Result<(), Error> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::overlays::save_all(&app);
        let state = app.state::<App>();
        state
            .converter_cancel
            .store(true, std::sync::atomic::Ordering::Release);
        state
            .converter
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .stop();
        state.runtime.stop();
        app.exit(0);
    })
    .await
    .map_err(|e| Error::from(e.to_string()))?;
    Ok(())
}

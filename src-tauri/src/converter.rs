mod assets;
mod cuda;
mod extension;
mod hands;
mod library;
pub(crate) mod manual;
mod score_download;
mod service;
mod worker;

use crate::commands::{App, Error};
pub(super) use lazymidi_transkun::worker::child as transcription_child;
use library::{msg, Result as NativeResult};
use serde::Serialize;
use serde_json::{json, Value};
use service::Native;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tauri::Manager;

#[derive(Clone, Default, Serialize)]
pub struct Status {
    pub running: bool,
    pub installing: bool,
    pub component: Option<&'static str>,
    pub phase: Option<String>,
    pub received: u64,
    pub total: u64,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct Converter {
    pub status: Arc<Mutex<Status>>,
    pub cancel: Arc<AtomicBool>,
    setup_thread: Option<std::thread::JoinHandle<()>>,
    native: Option<Arc<Native>>,
}
struct ManagedProcess {
    child: Child,
    #[cfg(windows)]
    _job: std::os::windows::io::OwnedHandle,
}
impl Drop for ManagedProcess {
    fn drop(&mut self) {
        #[cfg(unix)]
        unsafe {
            libc::kill(-(self.child.id() as i32), libc::SIGKILL);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn spawn_managed(command: &mut Command) -> Result<ManagedProcess, String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000 | 0x00004000);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let child = command.spawn().map_err(|e| e.to_string())?;
    #[cfg(windows)]
    let mut child = child;
    #[cfg(windows)]
    let job = unsafe {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::System::JobObjects::*;
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Cannot create converter process group.".into());
        }
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &limits as *const _ as _,
            std::mem::size_of_val(&limits) as u32,
        ) == 0
            || AssignProcessToJobObject(job, child.as_raw_handle() as _) == 0
        {
            windows_sys::Win32::Foundation::CloseHandle(job);
            let _ = child.kill();
            let _ = child.wait();
            return Err("Cannot isolate converter process tree.".into());
        }
        OwnedHandle::from_raw_handle(job)
    };
    Ok(ManagedProcess {
        child,
        #[cfg(windows)]
        _job: job,
    })
}
pub(super) fn root(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    if let Some(path) = &app.state::<App>().smoke_path {
        return Ok(path.with_extension("converter"));
    }
    app.path()
        .app_local_data_dir()
        .map(|p| p.join("converter"))
        .map_err(|e| e.to_string())
}
fn source(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    if cfg!(debug_assertions) {
        Ok(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../converter"))
    } else {
        app.path()
            .resource_dir()
            .map(|p| p.join("_up_/converter"))
            .map_err(|e| e.to_string())
    }
}
fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 240
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':', '\0', '<', '>', '"', '|', '?', '*'])
        && !name.ends_with(['.', ' '])
        && ![
            "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7",
            "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
        ]
        .contains(
            &name
                .split('.')
                .next()
                .unwrap_or("")
                .to_ascii_uppercase()
                .as_str(),
        )
}
fn scoped_file(scope: &Path, name: &str) -> Result<PathBuf, String> {
    if !safe_name(name) {
        return Err("Invalid media ID.".into());
    }
    let scope = scope.canonicalize().map_err(|e| e.to_string())?;
    let file = scope.join(name).canonicalize().map_err(|e| e.to_string())?;
    if !file.starts_with(scope) {
        return Err("Media escaped converter storage.".into());
    }
    Ok(file)
}
pub(super) fn check_midi(app: &tauri::AppHandle, name: &str) -> Result<(), String> {
    if !name.to_ascii_lowercase().ends_with(".mid") && !name.to_ascii_lowercase().ends_with(".midi")
    {
        return Err("Choose a MIDI file.".into());
    }
    scoped_file(&root(app)?.join("data/converted"), name)?;
    Ok(())
}
pub(super) fn save_sheet(app: &tauri::AppHandle, name: &str, text: &str) -> Result<(), String> {
    write_sheet(&root(app)?.join("data"), name, text)
}
fn write_sheet(data: &Path, name: &str, text: &str) -> Result<(), String> {
    if !safe_name(name) || !name.ends_with("_sheets.txt") {
        return Err("Invalid sheet ID.".into());
    }
    let directory = data.join("converted");
    if directory.join(name).exists() {
        scoped_file(&directory, name)?;
    }
    let mut temporary = tempfile::NamedTempFile::new_in(&directory).map_err(|e| e.to_string())?;
    std::io::Write::write_all(&mut temporary, text.as_bytes()).map_err(|e| e.to_string())?;
    temporary.as_file().sync_all().map_err(|e| e.to_string())?;
    temporary
        .persist(directory.join(name))
        .map_err(|e| e.to_string())?;
    Ok(())
}
fn approved(path: &str, method: &str) -> bool {
    let base = path.split('?').next().unwrap_or("");
    let exact = match method {
        "GET" => [
            "/api/health",
            "/api/history",
            "/api/settings",
            "/api/midi-files",
            "/api/sheet-content",
            "/api/soundfonts",
        ]
        .contains(&base),
        "POST" => [
            "/api/convert",
            "/api/history/delete",
            "/api/settings",
            "/api/convert-to-sheets",
            "/api/piano-sheet",
            "/api/piano-hands",
            "/api/youtube-cookies/clear",
        ]
        .contains(&base),
        _ => false,
    };
    exact
        || ((method == "GET" && base.starts_with("/api/status/"))
            || (method == "POST" && base.starts_with("/api/stop/")))
            && uuid::Uuid::parse_str(base.rsplit('/').next().unwrap_or("")).is_ok()
}
impl Converter {
    fn open(&mut self, app: &tauri::AppHandle) -> NativeResult<Arc<Native>> {
        let state = app.state::<App>();
        if !state.smoke_converter && !state.runtime.snapshot().settings.show_converter {
            return Err("Enable Convert in Settings.".into());
        }
        if let Some(service) = &self.native {
            return Ok(service.clone());
        }
        let (service, _) = Native::start(&root(app)?, &source(app)?, state.smoke_path.is_some())?;
        self.status.lock().map_err(msg)?.running = true;
        self.native = Some(service.clone());
        Ok(service)
    }
    pub(super) fn commit_score(&self, score: &mut Value) -> NativeResult<()> {
        self.native
            .as_ref()
            .ok_or("Converter stopped.")?
            .library
            .lock()
            .map_err(msg)?
            .commit_score(score)
    }
    pub fn stop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        if let Some(service) = self.native.take() {
            service.shutdown();
        }
        if let Some(setup) = self.setup_thread.take() {
            let _ = setup.join();
        }
        self.status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .running = false;
    }
    pub(super) fn request(
        &mut self,
        app: &tauri::AppHandle,
        method: &str,
        path: &str,
        body: Value,
    ) -> NativeResult<Value> {
        if !approved(path, method) {
            return Err("Converter operation not allowed.".into());
        }
        self.open(app)?.request(method, path, body)
    }
}
fn native(app: &tauri::AppHandle) -> NativeResult<Arc<Native>> {
    app.state::<App>().converter.lock().map_err(msg)?.open(app)
}
pub(super) fn smoke_audio(app: &tauri::AppHandle, wav: &Path) -> NativeResult<Value> {
    use lazymidi_core::smf::{EventKind, Smf};
    use std::time::{Duration, Instant};

    let service = native(app)?;
    let queued = service.pick("media", wav, None)?;
    let id = queued["task_id"]
        .as_str()
        .ok_or("Audio smoke job was not queued.")?;
    let deadline = Instant::now() + Duration::from_secs(240);
    let completed = loop {
        let job = service.job(id, false, false)?;
        match job["status"].as_str() {
            Some("completed") => break job,
            Some("queued" | "processing") => {}
            _ => return Err(format!("Packaged audio conversion failed: {job}")),
        }
        if Instant::now() >= deadline {
            service.job(id, true, false)?;
            return Err(format!("Packaged audio conversion timed out: {job}"));
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let name = completed["midi_name"]
        .as_str()
        .ok_or("Conversion returned no MIDI filename.")?;
    let score = service.request("POST", "/api/piano-sheet", json!({"midi_filename":name}))?;
    let xml = score["musicxml"]
        .as_str()
        .ok_or("Converted MIDI produced no MusicXML.")?;
    let piano_notes = xml.matches("<pitch>").count();
    let path = service.library.lock().map_err(msg)?.midi_path(name)?;
    let smf = Smf::parse(&library::read_limited(&path, 8 * 1024 * 1024)?)?;
    let pitches: Vec<_> = smf
        .tracks
        .iter()
        .flatten()
        .filter_map(|event| match &event.kind {
            EventKind::Channel { status, data } if status >> 4 == 9 && data[1] > 0 => Some(data[0]),
            _ => None,
        })
        .collect();
    if ![60, 64, 67].iter().all(|pitch| pitches.contains(pitch)) || piano_notes < 3 {
        return Err(format!("Expected C4, E4 and G4 in the saved MIDI and score, found pitches {pitches:?} and {piano_notes} written notes."));
    }
    Ok(json!({"midi_filename":name,"pitches":pitches,"piano_notes":piano_notes}))
}
#[tauri::command]
pub async fn converter_request(
    app: tauri::AppHandle,
    method: String,
    path: String,
    body: Option<Value>,
) -> Result<Value, Error> {
    tauri::async_runtime::spawn_blocking(move || {
        if !approved(&path, &method) {
            return Err("Converter operation not allowed.".to_string());
        }
        native(&app)?.request(&method, &path, body.unwrap_or_default())
    })
    .await
    .map_err(msg)?
    .map_err(Error::from)
}
#[tauri::command]
pub async fn converter_status(app: tauri::AppHandle) -> Result<Value, Error> {
    tauri::async_runtime::spawn_blocking(move || -> NativeResult<Value> {
        let native = native(&app)?;
        let state = app.state::<App>();
        let status = state
            .converter
            .lock()
            .map_err(msg)?
            .status
            .lock()
            .map_err(msg)?
            .clone();
        let mut components = assets::inventory(&native.base);
        components["youtube_cookies"] =
            json!(native.library.lock().map_err(msg)?.has_youtube_cookies());
        Ok(json!({"status":status,"components":components,"variants":assets::variants(),
            "platform":format!("{}-{}",std::env::consts::OS,std::env::consts::ARCH),"version":"2.0"}))
    })
    .await
    .map_err(msg)?
    .map_err(Error::from)
}
fn begin_setup(
    app: &tauri::AppHandle,
    variant: String,
    device: Option<String>,
    custom: Option<PathBuf>,
) -> NativeResult<()> {
    let state = app.state::<App>();
    let mut converter = state.converter.lock().map_err(msg)?;
    let service = converter.open(app)?;
    let status = converter.status.clone();
    let cancel = converter.cancel.clone();
    let mut progress = status.lock().map_err(msg)?;
    if progress.installing {
        return Err("A component setup is already running.".into());
    }
    service.set_setup(true)?;
    progress.installing = true;
    progress.component = None;
    progress.received = 0;
    progress.total = 0;
    progress.phase = Some("preparing".into());
    progress.error = None;
    cancel.store(false, Ordering::Release);
    drop(progress);
    let run_service = service.clone();
    let run_status = status.clone();
    let spawn = std::thread::Builder::new()
        .name("converter-setup".into())
        .spawn(move || {
            let result = assets::install_components(
                &run_service.base,
                &variant,
                device.as_deref(),
                custom.as_deref(),
                &cancel,
                &run_status,
            );
            let _ = run_service.set_setup(false);
            let mut status = run_status.lock().unwrap_or_else(|e| e.into_inner());
            status.installing = false;
            status.component = None;
            status.phase = None;
            status.error = result.err();
        });
    match spawn {
        Ok(thread) => converter.setup_thread = Some(thread),
        Err(error) => {
            service.set_setup(false)?;
            let mut status = status.lock().map_err(msg)?;
            status.installing = false;
            status.phase = None;
            status.error = Some(error.to_string());
            return Err(msg(error));
        }
    }
    Ok(())
}
#[tauri::command]
pub async fn converter_install(
    app: tauri::AppHandle,
    variant: String,
    device: Option<String>,
) -> Result<(), Error> {
    tauri::async_runtime::spawn_blocking(move || begin_setup(&app, variant, device, None))
        .await
        .map_err(msg)?
        .map_err(Error::from)
}
#[tauri::command]
pub async fn converter_use_environment(app: tauri::AppHandle, device: String) -> Result<(), Error> {
    use tauri_plugin_dialog::DialogExt;
    tauri::async_runtime::spawn_blocking(move || -> NativeResult<()> {
        let Some(folder) = app
            .dialog()
            .file()
            .set_title("Choose an exported Transkun ONNX model folder")
            .blocking_pick_folder()
        else {
            return Ok(());
        };
        begin_setup(&app, device, None, Some(folder.into_path().map_err(msg)?))
    })
    .await
    .map_err(msg)?
    .map_err(Error::from)
}
#[tauri::command]
pub async fn converter_stop(app: tauri::AppHandle) {
    let _ = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<App>();
        let mut converter = state.converter.lock().unwrap_or_else(|e| e.into_inner());
        converter.cancel.store(true, Ordering::Release);
        if converter
            .status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .installing
        {
            converter
                .status
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .phase = Some("cancelling".into());
        } else {
            converter.stop();
        }
    })
    .await;
}
pub(super) fn verify_engine(args: Vec<std::ffi::OsString>) -> NativeResult<()> {
    let [dir, device] = args.as_slice() else {
        return Err("Expected an isolated directory and a compute device.".into());
    };
    let base = Path::new(dir);
    if !base.is_absolute() {
        return Err("Use an absolute test directory.".into());
    }
    fs::create_dir_all(base).map_err(msg)?;
    assets::install_engine(
        base,
        device.to_str().ok_or("Unknown compute device.")?,
        None,
        &AtomicBool::new(false),
        &Mutex::default(),
    )
}
#[tauri::command]
pub async fn converter_pick(
    app: tauri::AppHandle,
    kind: String,
    device: Option<String>,
) -> Result<Option<serde_json::Value>, Error> {
    tauri::async_runtime::spawn_blocking(move || -> Result<Option<serde_json::Value>, String> {
        use tauri_plugin_dialog::DialogExt;
        let extensions = match kind.as_str() {
            "midi" => vec!["mid", "midi"],
            "media" => vec![
                "mp3", "wav", "flac", "m4a", "aac", "ogg", "opus", "wma", "mp4", "webm", "avi",
                "mov", "mkv", "flv", "wmv", "m4v",
            ],
            "soundfont" => vec!["sf2"],
            "background" => vec!["png", "jpg", "jpeg", "webp", "gif", "mp4", "webm", "mov"],
            "cookies" => vec!["txt"],
            "import" => vec![],
            _ => return Err("Unknown converter file type.".into()),
        };
        let path = if kind == "import" {
            app.dialog()
                .file()
                .set_title("Import MIDI folder")
                .blocking_pick_folder()
        } else {
            let mut dialog = app.dialog().file().add_filter(&kind, &extensions);
            if kind == "cookies" {
                dialog = dialog.set_title("Choose YouTube cookies.txt");
            }
            dialog.blocking_pick_file()
        };
        let Some(path) = path else {
            return Ok(None);
        };
        let path = path.into_path().map_err(|e| e.to_string())?;
        let service = native(&app)?;
        service.pick(&kind, &path, device.as_deref()).map(Some)
    })
    .await
    .map_err(msg)?
    .map_err(Error::from)
}
#[tauri::command]
pub async fn converter_open_cookies(app: tauri::AppHandle) -> Result<(), Error> {
    tauri::async_runtime::spawn_blocking(move || -> NativeResult<()> {
        let path = native(&app)?
            .library
            .lock()
            .map_err(msg)?
            .existing_cookies_path()?;
        open::that_detached(&path).map_err(|e| format!("Could not open cookies.txt: {e}"))
    })
    .await
    .map_err(msg)?
    .map_err(Error::from)
}
pub(crate) fn export_name(name: &str) -> String {
    let (stem, extension) = name.rsplit_once('.').unwrap_or((name, ""));
    if let Some((base, tail)) = stem.to_ascii_lowercase().rsplit_once("_transkun") {
        let number = tail
            .strip_suffix("_sheets")
            .or_else(|| tail.strip_suffix("_hands"))
            .unwrap_or(tail);
        if number.is_empty()
            || number
                .strip_prefix('_')
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        {
            return format!(
                "{}_lazymidi{}.{}",
                &stem[..base.len()],
                &stem[base.len() + "_transkun".len()..],
                extension
            );
        }
    }
    name.to_owned()
}
#[tauri::command]
pub async fn converter_export(
    app: tauri::AppHandle,
    id: String,
    split_hands: Option<bool>,
) -> Result<(), Error> {
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        use tauri_plugin_dialog::DialogExt;
        let split = split_hands.unwrap_or(false);
        if !safe_name(&id)
            || !matches!(
                library::ext(Path::new(&id)).as_str(),
                "mid" | "midi" | "txt"
            )
        {
            return Err("Invalid export ID.".into());
        }
        let data = root(&app)?.join("data");
        let source = scoped_file(&data.join("converted"), &id)?;
        let mut name = export_name(&id);
        let bytes = if split {
            check_midi(&app, &id)?;
            let bytes = library::read_limited(&source, 128 * 1024 * 1024)?;
            let service = native(&app)?;
            let settings = service
                .library
                .lock()
                .map_err(msg)?
                .hand_settings(&bytes)?
                .1;
            name = format!("{}_hands.mid", name.rsplit_once('.').unwrap().0);
            Some(lazymidi_core::piano_sheet::split_midi(&bytes, &settings)?)
        } else {
            None
        };
        if let Some(path) = app.dialog().file().set_file_name(name).blocking_save_file() {
            let path = path.into_path().map_err(|e| e.to_string())?;
            let parent = path.parent().ok_or("Invalid export directory.")?;
            let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
            if let Some(bytes) = bytes {
                if path.canonicalize().is_ok_and(|p| p == source) {
                    return Err("Choose a different filename to preserve the original MIDI.".into());
                }
                std::io::Write::write_all(&mut temp, &bytes).map_err(msg)?;
            } else {
                std::io::copy(&mut fs::File::open(source).map_err(msg)?, &mut temp).map_err(msg)?;
            }
            temp.as_file().sync_all().map_err(|e| e.to_string())?;
            temp.persist(path).map_err(|e| e.to_string())?;
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(Error::from)
}
const MEDIA_CHUNK_BYTES: u64 = 8 * 1024 * 1024;
fn media_range(length: u64, range: Option<&str>) -> Result<(u64, u64, u16), String> {
    if length == 0 {
        return Err("Empty media.".into());
    }
    let Some(range) = range else {
        if length > 64 * 1024 * 1024 {
            return Err("Media requires byte-range loading.".into());
        }
        return Ok((0, length - 1, 200));
    };
    let (a, b) = range
        .strip_prefix("bytes=")
        .and_then(|r| r.split_once('-'))
        .ok_or("Invalid range.")?;
    let start = a.parse::<u64>().map_err(|e| e.to_string())?;
    let requested_end = if b.is_empty() {
        length - 1
    } else {
        b.parse::<u64>().map_err(|e| e.to_string())?.min(length - 1)
    };
    let end = requested_end.min(start.saturating_add(MEDIA_CHUNK_BYTES - 1));
    if start > end || end >= length {
        return Err("Invalid range.".into());
    }
    Ok((start, end, 206))
}
fn media_file(data: &Path, section: &str, name: &str) -> Result<PathBuf, String> {
    if !safe_name(name) {
        return Err("Invalid media ID.".into());
    }
    match section {
        "visualizer-backgrounds" => {
            let current = data.join("visualizer_backgrounds");
            if current.join(name).exists() {
                scoped_file(&current, name)
            } else {
                scoped_file(&data.join("visualizer-backgrounds"), name)
            }
        }
        "converted" | "soundfonts" => scoped_file(&data.join(section), name),
        _ => Err("Invalid media section.".into()),
    }
}
pub fn media(
    app: &tauri::AppHandle,
    request: tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Vec<u8>> {
    let result = (|| -> Result<tauri::http::Response<Vec<u8>>, String> {
        use std::io::{Seek, SeekFrom};
        if request.method() != tauri::http::Method::GET {
            return Err("Read-only media.".into());
        }
        let origin = request
            .headers()
            .get("Origin")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if ![
            "",
            "http://tauri.localhost",
            "https://tauri.localhost",
            "tauri://localhost",
            "http://127.0.0.1:1420",
        ]
        .contains(&origin)
        {
            return Err("Untrusted media origin.".into());
        }
        let path = percent_encoding::percent_decode_str(request.uri().path())
            .decode_utf8()
            .map_err(|e| e.to_string())?;
        let parts: Vec<_> = path.trim_start_matches('/').split('/').collect();
        if parts.len() != 2
            || !["converted", "soundfonts", "visualizer-backgrounds"].contains(&parts[0])
            || !safe_name(parts[1])
        {
            return Err("Invalid media ID.".into());
        }
        if !app.state::<App>().smoke_converter
            && !app
                .state::<App>()
                .runtime
                .snapshot()
                .settings
                .show_converter
        {
            return Err("Converter disabled.".into());
        }
        let file = media_file(&root(app)?.join("data"), parts[0], parts[1])?;
        let extension = file
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        let mime = match extension.as_str() {
            "mid" | "midi" => "audio/midi",
            "txt" => "text/plain; charset=utf-8",
            "sf2" => "application/octet-stream",
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "webp" => "image/webp",
            "gif" => "image/gif",
            "mp4" => "video/mp4",
            "webm" => "video/webm",
            "mov" => "video/quicktime",
            _ => return Err("Unsupported media.".into()),
        };
        let mut file = fs::File::open(file).map_err(|e| e.to_string())?;
        let length = file.metadata().map_err(|e| e.to_string())?.len();
        // WebView2 copies response bodies; a whole multi-GB SF2 crashes the host.
        let (start, end, status) = media_range(
            length,
            request.headers().get("Range").and_then(|v| v.to_str().ok()),
        )?;
        file.seek(SeekFrom::Start(start))
            .map_err(|e| e.to_string())?;
        let mut bytes = Vec::new();
        file.take(end - start + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        let mut response = tauri::http::Response::builder()
            .status(status)
            .header("Content-Type", mime)
            .header(
                "Access-Control-Allow-Origin",
                if origin.is_empty() {
                    "http://tauri.localhost"
                } else {
                    origin
                },
            )
            .header("Accept-Ranges", "bytes")
            .header("Content-Length", bytes.len())
            .header("Access-Control-Expose-Headers", "Content-Range");
        if status == 206 {
            response = response.header("Content-Range", format!("bytes {start}-{end}/{length}"));
        }
        response.body(bytes).map_err(|e| e.to_string())
    })();
    result.unwrap_or_else(|e| {
        tauri::http::Response::builder()
            .status(404)
            .body(e.into_bytes())
            .unwrap()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uploaded_and_legacy_backgrounds_share_native_lookup() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path();
        fs::create_dir(data.join("visualizer_backgrounds")).unwrap();
        fs::create_dir(data.join("visualizer-backgrounds")).unwrap();
        fs::write(data.join("visualizer_backgrounds/test.png"), b"new").unwrap();
        fs::write(data.join("visualizer-backgrounds/test.png"), b"old").unwrap();
        assert_eq!(
            fs::read(media_file(data, "visualizer-backgrounds", "test.png").unwrap()).unwrap(),
            b"new"
        );
        fs::remove_file(data.join("visualizer_backgrounds/test.png")).unwrap();
        assert_eq!(
            fs::read(media_file(data, "visualizer-backgrounds", "test.png").unwrap()).unwrap(),
            b"old"
        );
        assert!(media_file(data, "visualizer-backgrounds", "../settings.json").is_err());
        assert!(media_file(data, "../", "test.png").is_err());
    }
    #[test]
    fn media_delivery_is_bounded_even_for_multi_gigabyte_fonts() {
        let size = 1_817_430_906;
        assert!(media_range(size, None).is_err());
        assert_eq!(
            media_range(size, Some("bytes=0-1817430905")).unwrap(),
            (0, MEDIA_CHUNK_BYTES - 1, 206)
        );
        assert_eq!(
            media_range(size, Some("bytes=1817430896-")).unwrap(),
            (size - 10, size - 1, 206)
        );
        assert_eq!(media_range(10, None).unwrap(), (0, 9, 200));
        for range in [
            "bytes=20-30",
            "bytes=5-2",
            "bytes=0-1,3-4",
            "bytes=18446744073709551615-",
        ] {
            assert!(media_range(10, Some(range)).is_err());
        }
    }
    #[test]
    fn export_names_brand_legacy_conversions_without_renaming_storage_ids() {
        for (source, expected) in [
            ("Piano_transkun.mid", "Piano_lazymidi.mid"),
            ("Piano_transkun_2_sheets.txt", "Piano_lazymidi_2_sheets.txt"),
            ("曲_TRANSKUN.MIDI", "曲_lazymidi.MIDI"),
            ("transkun_song.mid", "transkun_song.mid"),
            ("Song_transkun_remix.mid", "Song_transkun_remix.mid"),
            ("My song.mid", "My song.mid"),
        ] {
            assert_eq!(export_name(source), expected);
        }
    }
    #[test]
    fn exports_and_media_reads_stay_inside_storage() {
        let temp = tempfile::tempdir().unwrap();
        let scope = temp.path().join("converted");
        let outside = temp.path().join("outside");
        fs::create_dir(&scope).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(scope.join("test.mid"), b"MThd").unwrap();
        assert_eq!(
            scoped_file(&scope, "test.mid").unwrap(),
            scope.join("test.mid").canonicalize().unwrap()
        );
        for name in ["../outside", "missing.mid", "C:\\outside.mid"] {
            assert!(scoped_file(&scope, name).is_err());
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            assert!(Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(scope.join("escaped"))
                .arg(&outside)
                .creation_flags(0x08000000)
                .output()
                .unwrap()
                .status
                .success());
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, scope.join("escaped")).unwrap();
        assert!(scoped_file(&scope, "escaped")
            .unwrap_err()
            .contains("escaped"));
    }
    #[test]
    fn approved_operations_exclude_arbitrary_paths() {
        assert!(approved("/api/history?limit=200", "GET"));
        assert!(approved("/api/youtube-cookies/clear", "POST"));
        assert!(!approved("/api/youtube-cookies/clear", "GET"));
        assert!(!approved("/api/import-data", "POST"));
        assert!(!approved("http://example.com", "GET"));
        assert!(!approved("/api/status/../../settings", "GET"));
        assert!(!safe_name("../python.exe"));
        assert!(!safe_name("CON.txt"));
        assert!(!safe_name("path."));
    }
}

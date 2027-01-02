use super::{
    assets, extension,
    library::{ext, msg, name_for, now, read_limited, valid_settings, Library, Result},
    worker::{self, Input},
};
use base64::Engine as _;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
};

struct Job {
    cancel: Arc<AtomicBool>,
    pending: bool,
    extension: bool,
    result: Value,
    order: u64,
}
#[derive(Default)]
struct Jobs {
    entries: HashMap<String, Job>,
    waiting: VecDeque<Task>,
    next: u64,
    setup: bool,
}
struct Task {
    id: String,
    input: Input,
    device: String,
    cancel: Arc<AtomicBool>,
}
pub(super) struct Native {
    pub base: PathBuf,
    pub library: Mutex<Library>,
    pub closed: AtomicBool,
    pub(super) ffmpeg: PathBuf,
    jobs: Mutex<Jobs>,
    wake: mpsc::SyncSender<()>,
    listener: tokio::sync::watch::Sender<bool>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}
impl Native {
    pub fn start(root: &Path, resources: &Path, isolated: bool) -> Result<(Arc<Self>, u16)> {
        let base = root.join("native");
        fs::create_dir_all(&base).map_err(msg)?;
        let library = Library::open(root.join("data"))?;
        let ffmpeg = resources
            .join("runtime-tools")
            .join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));
        let (wake, rx) = mpsc::sync_channel(1);
        let (listener, stop) = tokio::sync::watch::channel(false);
        let this = Arc::new(Self {
            base,
            library: Mutex::new(library),
            closed: AtomicBool::new(false),
            ffmpeg,
            jobs: Default::default(),
            wake,
            listener,
            thread: Default::default(),
        });
        let port = extension::listen(Arc::downgrade(&this), stop, isolated)?;
        let weak = Arc::downgrade(&this);
        let handle = std::thread::Builder::new()
            .name("converter-jobs".into())
            .spawn(move || {
                let mut session = None;
                loop {
                    // Keep one warm model across nearby jobs, then give its memory back to the OS.
                    if session.is_some() {
                        match rx.recv_timeout(std::time::Duration::from_secs(60)) {
                            Ok(()) => {}
                            Err(mpsc::RecvTimeoutError::Timeout) => {
                                session = None;
                                continue;
                            }
                            Err(mpsc::RecvTimeoutError::Disconnected) => return,
                        }
                    } else if rx.recv().is_err() {
                        return;
                    }
                    loop {
                        let Some(service) = weak.upgrade() else {
                            return;
                        };
                        let task = {
                            let mut jobs = service.jobs.lock().unwrap_or_else(|e| e.into_inner());
                            if service.closed.load(Ordering::Acquire) {
                                return;
                            }
                            jobs.waiting.pop_front()
                        };
                        let Some(task) = task else {
                            break;
                        };
                        let process = || {
                            assets::cancelled(&task.cancel)?;
                            let mut result = worker::convert(
                                &service,
                                task.input,
                                &task.device,
                                &mut session,
                                &task.cancel,
                                |step| {
                                    if let Some(job) = service
                                        .jobs
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .entries
                                        .get_mut(&task.id)
                                    {
                                        if !job.cancel.load(Ordering::Acquire) {
                                            job.result =
                                                json!({"status":"processing","progress":step});
                                        }
                                    }
                                },
                            )?;
                            // Serialize the commit against cancellation. A cancelled job can never publish a partial result.
                            let mut jobs = service.jobs.lock().map_err(msg)?;
                            assets::cancelled(&task.cancel)?;
                            let job = jobs.entries.get_mut(&task.id).ok_or("Missing task.")?;
                            let file = service.library.lock().map_err(msg)?.publish_midi(
                                &result.midi,
                                &result.stem,
                                Some(&mut result.record),
                                result.artwork.as_ref(),
                            )?;
                            let mut completed = result.record;
                            completed["download_url"] = file["download_url"].clone();
                            completed["status"] = json!("completed");
                            job.result = completed;
                            job.pending = false;
                            Ok::<(), String>(())
                        };
                        if let Err(error) = process() {
                            if let Some(job) = service
                                .jobs
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .entries
                                .get_mut(&task.id)
                            {
                                job.pending = false;
                                job.result = if job.cancel.load(Ordering::Acquire) {
                                    json!({"status":"cancelled"})
                                } else {
                                    json!({"status":"error","error":error})
                                };
                            }
                        }
                    }
                }
            })
            .map_err(msg)?;
        *this.thread.lock().map_err(msg)? = Some(handle);
        Ok((this, port))
    }
    pub fn shutdown(&self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        let _ = self.listener.send(true);
        {
            let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
            for job in jobs.entries.values_mut().filter(|job| job.pending) {
                job.cancel.store(true, Ordering::Release);
                job.result = json!({"status":"cancelled"});
            }
            while let Some(task) = jobs.waiting.pop_front() {
                if let Some(job) = jobs.entries.get_mut(&task.id) {
                    job.pending = false;
                }
            }
        }
        let _ = self.wake.try_send(());
        if let Some(worker) = self.thread.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = worker.join();
        }
    }
    pub fn set_setup(&self, on: bool) -> Result<()> {
        let mut jobs = self.jobs.lock().map_err(msg)?;
        if on && self.closed.load(Ordering::Acquire) {
            return Err("Converter is stopped.".into());
        }
        if on && (jobs.setup || jobs.entries.values().any(|j| j.pending)) {
            return Err(
                "Finish or cancel the current conversion before changing components.".into(),
            );
        }
        jobs.setup = on;
        Ok(())
    }
    pub fn submit(&self, input: Input, device: Option<&str>, extension: bool) -> Result<Value> {
        let mut jobs = self.jobs.lock().map_err(msg)?;
        if self.closed.load(Ordering::Acquire) {
            return Err("Converter is stopped.".into());
        }
        if jobs.setup {
            return Err("Converter setup is in progress.".into());
        }
        let active = jobs.entries.values().filter(|j| j.pending).count();
        if extension && active >= 8 {
            return Err("The conversion queue is full.".into());
        }
        if !extension && active > 0 {
            return Err("A conversion is already running.".into());
        }
        let settings = self.library.lock().map_err(msg)?.settings()?;
        let preferred = device
            .or_else(|| settings["compute_device"].as_str())
            .unwrap_or("cpu");
        let mut device = if preferred == "gpu" {
            "cuda"
        } else {
            preferred
        };
        if !matches!(input, Input::Link(_, "musescore")) {
            if assets::engine(&self.base, device).is_none() {
                device = "cpu";
            }
            if assets::engine(&self.base, device).is_none() {
                device = assets::variants()
                    .into_iter()
                    .find(|d| assets::engine(&self.base, d).is_some())
                    .ok_or(input.setup_hint())?;
            }
            if matches!(input, Input::Link(..)) && assets::tool(&self.base, "yt-dlp").is_none() {
                return Err(input.setup_hint().into());
            }
            if !self.ffmpeg.is_file() {
                return Err("The bundled FFmpeg is missing. Reinstall LazyMIDI.".into());
            }
        }
        // A single wake is enough to drain the waiting queue. Cancelled inputs never accumulate in the channel.
        if let Err(mpsc::TrySendError::Disconnected(())) = self.wake.try_send(()) {
            return Err("Conversion worker stopped.".into());
        }
        if jobs.entries.len() >= 100 {
            if let Some(old) = jobs
                .entries
                .iter()
                .filter(|(_, j)| !j.pending)
                .min_by_key(|(_, j)| j.order)
                .map(|(id, _)| id.clone())
            {
                jobs.entries.remove(&old);
            }
        }
        let id = uuid::Uuid::new_v4().to_string();
        let cancel = Arc::new(AtomicBool::new(false));
        jobs.next += 1;
        let order = jobs.next;
        jobs.entries.insert(
            id.clone(),
            Job {
                cancel: cancel.clone(),
                pending: true,
                extension,
                order,
                result: json!({"status":"queued","progress":"Queued for processing"}),
            },
        );
        jobs.waiting.push_back(Task {
            id: id.clone(),
            input,
            device: device.into(),
            cancel,
        });
        Ok(json!({"status":"queued","task_id":id}))
    }
    pub fn job(&self, id: &str, stop: bool, extension: bool) -> Result<Value> {
        let mut jobs = self.jobs.lock().map_err(msg)?;
        let Jobs {
            entries, waiting, ..
        } = &mut *jobs;
        let job = entries
            .get_mut(id)
            .filter(|j| !extension || j.extension)
            .ok_or("Unknown task.")?;
        if stop && job.pending {
            job.cancel.store(true, Ordering::Release);
            job.result = json!({"status":"cancelled","error":"Conversion cancelled by user."});
            if let Some(index) = waiting.iter().position(|task| task.id == id) {
                waiting.remove(index);
                job.pending = false;
            }
        }
        Ok(job.result.clone())
    }
    pub fn request(&self, method: &str, path: &str, body: Value) -> Result<Value> {
        if self.closed.load(Ordering::Acquire) {
            return Err("Converter is stopped.".into());
        }
        let (route, query) = path.split_once('?').unwrap_or((path, ""));
        let query: HashMap<String, String> =
            reqwest::Url::parse(&format!("http://localhost/?{query}"))
                .map_err(msg)?
                .query_pairs()
                .into_owned()
                .collect();
        let lib = || self.library.lock().map_err(msg);
        match (method, route) {
            ("GET", "/api/health") => Ok(json!({"status":"ok","message":"Native converter ready"})),
            ("GET", "/api/settings") => lib()?.settings(),
            ("POST", "/api/settings") => lib()?.update_settings(body),
            ("GET", "/api/midi-files") => lib()?.list(),
            ("GET", "/api/history") => lib()?.history(
                query
                    .get("limit")
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(10),
            ),
            ("POST", "/api/history/delete") => lib()?.delete(&body),
            ("POST", "/api/youtube-cookies/clear") => lib()?.clear_youtube_cookies(),
            ("GET", "/api/soundfonts") => lib()?.soundfonts(),
            ("GET", "/api/sheet-content") => {
                lib()?.sheet_content(query.get("filename").ok_or("Missing sheet filename.")?)
            }
            ("POST", "/api/convert") => self.submit(
                worker::link(body["media_url"].as_str().ok_or("Missing media URL.")?)?,
                body["device"].as_str(),
                false,
            ),
            ("GET", r) if r.starts_with("/api/status/") => self.job(&r[12..], false, false),
            ("POST", r) if r.starts_with("/api/stop/") => self.job(&r[10..], true, false),
            ("POST", "/api/piano-hands") => {
                let path = lib()?.midi_path(
                    body["midi_filename"]
                        .as_str()
                        .ok_or("Choose a MIDI file.")?,
                )?;
                let bytes = read_limited(&path, 128 * 1024 * 1024)?;
                lib()?.hand_map(&bytes, &body)
            }
            ("POST", "/api/piano-sheet" | "/api/convert-to-sheets") => {
                let name = body["midi_filename"]
                    .as_str()
                    .ok_or("Choose a MIDI file.")?;
                let path = lib()?.midi_path(name)?;
                if route == "/api/piano-sheet" {
                    let tracks = body
                        .get("track_ids")
                        .filter(|v| !v.is_null())
                        .map(|v| serde_json::from_value::<Vec<String>>(v.clone()))
                        .transpose()
                        .map_err(msg)?;
                    let bytes = read_limited(&path, 8 * 1024 * 1024)?;
                    let rhythm = body
                        .get("rhythm")
                        .map(|v| v.as_str().ok_or("Invalid rhythm detail."))
                        .transpose()?
                        .unwrap_or("readable");
                    let (hash, mut prefs) = lib()?.hand_settings(&bytes)?;
                    if let Some(split) = body.get("split") {
                        prefs.split = split
                            .as_u64()
                            .and_then(|n| n.try_into().ok())
                            .ok_or("Invalid staff split.")?;
                    }
                    let score = lazymidi_core::piano_sheet::generate_with_hands(
                        &bytes,
                        name,
                        tracks.as_deref(),
                        &prefs,
                        rhythm,
                    )?;
                    let mut value = score.metadata;
                    value["hands"]["hash"] = hash.into();
                    value["hands"]["revision"] = prefs.revision.into();
                    value["midi_base64"] =
                        json!(base64::engine::general_purpose::STANDARD.encode(score.playback));
                    Ok(value)
                } else {
                    let mut settings =
                        valid_settings(body.get("settings").cloned().unwrap_or_else(|| json!({})))?;
                    let preview = body
                        .get("preview")
                        .map(|v| v.as_bool().ok_or("Invalid preview flag."))
                        .transpose()?
                        .unwrap_or(false);
                    let bytes = read_limited(&path, 128 * 1024 * 1024)?;
                    let mut manual = Value::Null;
                    if preview
                        && settings["transpose_mode"] == "manual"
                        && body.get("manual_edit").is_some()
                    {
                        manual = super::manual::midi(&lib()?.data, &bytes)?;
                        super::manual::apply(&mut settings, &manual, body["manual_edit"].as_str())?;
                    }
                    let smf = lazymidi_core::smf::Smf::parse(&bytes)?;
                    let sheet = lazymidi_core::qwerty_sheet::generate(&smf, &settings)?;
                    let output = format!(
                        "{}_sheets.txt",
                        Path::new(name).file_stem().unwrap().to_string_lossy()
                    );
                    if !preview {
                        super::write_sheet(&lib()?.data, &output, &sheet.text)?;
                    }
                    let mut result = json!({"success":true,"sheets_filename":output,"download_url":format!("/converted/{output}"),"sheet_text":sheet.text,"line_chord_map":sheet.line_chord_map,"line_chord_spans":sheet.line_chord_spans});
                    if !manual.is_null() {
                        result["manual_token"] = manual["token"].take();
                        result["manual_settings"] = settings;
                    }
                    Ok(result)
                }
            }
            _ => Err("Converter operation not allowed.".into()),
        }
    }
    pub fn pick(&self, kind: &str, path: &Path, device: Option<&str>) -> Result<Value> {
        if self.closed.load(Ordering::Acquire) {
            return Err("Converter is stopped.".into());
        }
        if kind == "import" {
            let jobs = self.jobs.lock().map_err(msg)?;
            if jobs.setup || jobs.entries.values().any(|j| j.pending) {
                return Err("Finish the current conversion before importing a folder.".into());
            }
            return self.library.lock().map_err(msg)?.import_folder(path);
        }
        if path.metadata().map_err(msg)?.len() > 2 * 1024 * 1024 * 1024 {
            return Err("File exceeds 2 GiB.".into());
        }
        match kind {
            "media" => self.submit(Input::File(path.to_owned()), device, false),
            "midi" => {
                if !["mid", "midi"].contains(&ext(path).as_str()) {
                    return Err("Choose a MIDI file.".into());
                }
                let bytes = read_limited(path, 128 * 1024 * 1024)?;
                lazymidi_core::smf::Smf::parse(&bytes)?;
                let stem = name_for(
                    path.file_stem().and_then(|s| s.to_str()).unwrap_or("Piano"),
                    "Piano",
                );
                self.library
                    .lock()
                    .map_err(msg)?
                    .publish_midi(&bytes, &stem, None, None)
            }
            "background" | "soundfont" => {
                self.library.lock().map_err(msg)?.import_asset(path, kind)
            }
            "cookies" => self
                .library
                .lock()
                .map_err(msg)?
                .import_youtube_cookies(path),
            _ => Err("Unknown converter file type.".into()),
        }
    }
    pub fn extension_midi(
        &self,
        file: &[u8],
        filename: &str,
        fields: &HashMap<String, String>,
    ) -> Result<Value> {
        if self.closed.load(Ordering::Acquire) {
            return Err("Converter is stopped.".into());
        }
        if file.len() > 20 * 1024 * 1024 {
            return Err("MIDI file is too large.".into());
        }
        lazymidi_core::smf::Smf::parse(file)?;
        let field = |key: &str| fields.get(key).map(String::as_str).unwrap_or("").trim();
        let title = field("title");
        let stem = if title.is_empty() {
            Path::new(filename)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("MuseScore")
        } else {
            title
        };
        let source = reqwest::Url::parse(field("source_url"))
            .ok()
            .filter(|u| matches!(u.scheme(), "http" | "https"))
            .map(|u| u.to_string());
        let mut record = json!({"type":"musescore","musescore_url":source,
            "video_title":stem,"thumbnail_url":worker::thumbnail(field("thumbnail_url")),"timestamp":now(),"library":"MuseScore","conversion_time":0});
        self.library
            .lock()
            .map_err(msg)?
            .publish_midi(file, stem, Some(&mut record), None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    const MIDI:&[u8]=b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0MTrk\x00\x00\x00\x0d\x00\x90\x3c\x50\x83\x60\x80\x3c\x00\x00\xff\x2f\x00";
    #[test]
    fn hand_corrections_follow_content_after_restart_and_reject_stale_writes() {
        let dir = tempfile::tempdir().unwrap();
        let start = || Native::start(dir.path(), dir.path(), true).unwrap().0;
        let service = start();
        let converted = dir.path().join("data/converted");
        fs::write(converted.join("test.mid"), MIDI).unwrap();
        let initial = service
            .request(
                "POST",
                "/api/piano-hands",
                json!({"midi_filename":"test.mid"}),
            )
            .unwrap();
        let mut edit = json!({"midi_filename":"test.mid","hash":initial["hash"],"revision":0,"overrides":{"0:9":"left"}});
        assert!(service
            .request("POST", "/api/piano-hands", edit.clone())
            .is_err());
        edit["overrides"] = json!({"0:0":"left"});
        let saved = service
            .request("POST", "/api/piano-hands", edit.clone())
            .unwrap();
        assert_eq!(saved["notes"][0][5], "left");
        assert_eq!(saved["source_hands"], false);
        assert_eq!(saved["revision"], 1);
        assert!(service.request("POST", "/api/piano-hands", edit).is_err());
        service.shutdown();
        fs::rename(
            converted.join("test.mid"),
            converted.join("new_lazymidi.mid"),
        )
        .unwrap();
        let service = start();
        let score = service
            .request(
                "POST",
                "/api/piano-sheet",
                json!({"midi_filename":"new_lazymidi.mid"}),
            )
            .unwrap();
        assert_eq!(score["rhythm"], "readable");
        assert_eq!(score["hands"]["revision"], 1);
        assert_eq!(score["hands"]["notes"], saved["notes"]);
        assert_eq!(score["hands"]["source_hands"], saved["source_hands"]);
        let mut changed = service
            .request(
                "POST",
                "/api/piano-sheet",
                json!({"midi_filename":"new_lazymidi.mid","split":64}),
            )
            .unwrap();
        let lib = service.library.lock().unwrap();
        assert_eq!(lib.hand_settings(MIDI).unwrap().1.split, 60);
        lib.commit_score(&mut changed).unwrap();
        assert_eq!(changed["hands"]["revision"], 2);
        assert!(lib.commit_score(&mut score.clone()).is_err());
        let (_, state) = lib.hand_settings(MIDI).unwrap();
        assert_eq!(state.split, 64);
        assert_eq!(state.overrides.len(), 1);
        drop(lib);
        let download = service
            .request(
                "POST",
                "/api/piano-hands",
                json!({"midi_filename":"new_lazymidi.mid","split_midi":true,"hash":saved["hash"]}),
            )
            .unwrap();
        assert_eq!(
            base64::engine::general_purpose::STANDARD
                .decode(download["midi_base64"].as_str().unwrap())
                .unwrap(),
            lazymidi_core::piano_sheet::split_midi(MIDI, &state).unwrap()
        );
        assert!(score["musicxml"]
            .as_str()
            .unwrap()
            .contains("<work-title>new</work-title>"));
        assert_eq!(fs::read(converted.join("new_lazymidi.mid")).unwrap(), MIDI);
        service.shutdown();
    }
    #[test]
    fn fresh_library_and_extension_work_without_models_or_python() {
        let dir = tempfile::tempdir().unwrap();
        let (service, port) = Native::start(&dir.path().join("app"), dir.path(), true).unwrap();
        let source = dir.path().join("Piano.mid");
        fs::write(&source, MIDI).unwrap();
        let file = service.pick("midi", &source, None).unwrap();
        let name = file["midi_name"].as_str().unwrap();
        let sheet = service
            .request(
                "POST",
                "/api/convert-to-sheets",
                json!({"midi_filename":name,"preview":true}),
            )
            .unwrap();
        assert!(!sheet["sheet_text"].as_str().unwrap().is_empty());
        assert!(!dir
            .path()
            .join("app/data/converted/Piano_sheets.txt")
            .exists());
        let score = service
            .request("POST", "/api/piano-sheet", json!({"midi_filename":name}))
            .unwrap();
        assert!(score["musicxml"]
            .as_str()
            .unwrap()
            .contains("score-partwise"));
        assert_eq!(fs::read(&source).unwrap(), MIDI);
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(4))
            .build()
            .unwrap();
        let base = format!("http://127.0.0.1:{port}");
        let handshake = || {
            client
                .get(format!("{base}/api/extension-connect"))
                .header("X-Lazymidi-Extension", "1")
        };
        assert_eq!(
            handshake()
                .header("Origin", "https://example.org")
                .send()
                .unwrap()
                .status(),
            401
        );
        let handshake: Value = handshake()
            .header("Origin", "chrome-extension://example")
            .send()
            .unwrap()
            .json()
            .unwrap();
        assert_eq!(handshake["protocol"], 1);
        let token = handshake["token"].as_str().unwrap();
        let health = client
            .get(format!("{base}/api/extension-health"))
            .header("X-Lazymidi-Token", token)
            .send()
            .unwrap();
        assert_eq!(health.status(), 200);
        let history = client
            .get(format!("{base}/api/history"))
            .header("X-Lazymidi-Token", token)
            .send()
            .unwrap();
        assert_eq!(history.status(), 403);
        let form = reqwest::blocking::multipart::Form::new()
            .part(
                "file",
                reqwest::blocking::multipart::Part::bytes(MIDI).file_name("export.mid"),
            )
            .text("title", "Browser score")
            .text("source_url", "https://musescore.com/scores/1");
        let import = client
            .post(format!("{base}/api/import-midi"))
            .header("X-Lazymidi-Token", token)
            .multipart(form)
            .send()
            .unwrap();
        assert_eq!(import.status(), 200);
        assert_eq!(
            service.library.lock().unwrap().history(1).unwrap()[0]["type"],
            "musescore"
        );
        service.set_setup(true).unwrap();
        assert!(service
            .submit(
                worker::link("https://youtube.com/watch?v=a").unwrap(),
                None,
                true
            )
            .unwrap_err()
            .contains("setup"));
        assert_eq!(
            service.request("GET", "/api/health", Value::Null).unwrap()["status"],
            "ok"
        );
        service.set_setup(false).unwrap();
        assert!(service
            .submit(worker::link("https://youtu.be/a").unwrap(), None, true)
            .unwrap_err()
            .contains("Set up media links"));
        assert!(service
            .pick("media", &source, None)
            .unwrap_err()
            .contains("Set up audio conversion"));
        service.shutdown();
    }
    #[test]
    fn only_owned_jobs_can_be_polled_or_stopped_and_cancelled_workers_hold_the_slot() {
        let dir = tempfile::tempdir().unwrap();
        let (service, _) = Native::start(dir.path(), dir.path(), true).unwrap();
        let flag = Arc::new(AtomicBool::new(false));
        service.jobs.lock().unwrap().entries.insert(
            "desktop".into(),
            Job {
                cancel: flag.clone(),
                pending: true,
                extension: false,
                order: 1,
                result: json!({"status":"processing"}),
            },
        );
        assert!(service.job("desktop", true, true).is_err());
        assert!(!flag.load(Ordering::Acquire));
        assert_eq!(
            service.job("desktop", true, false).unwrap()["status"],
            "cancelled"
        );
        assert!(flag.load(Ordering::Acquire));
        assert!(service.set_setup(true).is_err());
        assert!(service
            .submit(Input::File("second.wav".into()), None, false)
            .unwrap_err()
            .contains("already running"));
        service.shutdown();
    }
    #[test]
    fn cancelling_waiting_inputs_releases_capacity_and_shutdown_finishes_the_queue() {
        let dir = tempfile::tempdir().unwrap();
        let (wake, _worker) = mpsc::sync_channel(1);
        let (listener, _stop) = tokio::sync::watch::channel(false);
        let service = Native {
            base: dir.path().join("native"),
            library: Mutex::new(Library::open(dir.path().join("data")).unwrap()),
            closed: AtomicBool::new(false),
            ffmpeg: dir.path().join("ffmpeg"),
            jobs: Default::default(),
            wake,
            listener,
            thread: Default::default(),
        };
        let submit = || {
            service
                .submit(
                    worker::link("https://musescore.com/scores/1").unwrap(),
                    None,
                    true,
                )
                .map(|job| job["task_id"].as_str().unwrap().to_string())
        };
        let ids: Vec<_> = (0..8).map(|_| submit().unwrap()).collect();
        assert!(submit().unwrap_err().contains("queue is full"));
        for _ in 0..100 {
            let first = service
                .jobs
                .lock()
                .unwrap()
                .waiting
                .front()
                .unwrap()
                .id
                .clone();
            assert_eq!(
                service.job(&first, true, true).unwrap()["status"],
                "cancelled"
            );
            assert!(!service.jobs.lock().unwrap().entries[&first].pending);
            submit().unwrap();
        }
        let queued: Vec<_> = service
            .jobs
            .lock()
            .unwrap()
            .waiting
            .iter()
            .map(|task| task.id.clone())
            .collect();
        assert_eq!(queued.len(), 8);
        assert!(!queued.contains(&ids[0]));
        service.shutdown();
        assert!(submit().unwrap_err().contains("stopped"));
        assert!(service.set_setup(true).is_err());
        for id in queued {
            assert_eq!(
                service.job(&id, false, true).unwrap()["status"],
                "cancelled"
            );
        }
        let jobs = service.jobs.lock().unwrap();
        assert!(jobs.waiting.is_empty());
        assert!(jobs.entries.values().all(|job| !job.pending));
    }
    #[test]
    #[ignore = "Measure the release-build service using the same MIDI fixture as the Python baseline"]
    fn measure_native_library_and_sheets() {
        let dir = tempfile::tempdir().unwrap();
        let start = Instant::now();
        let (service, _) = Native::start(dir.path(), dir.path(), true).unwrap();
        eprintln!(
            "Native service ready {:.3} ms",
            start.elapsed().as_secs_f64() * 1000.
        );
        let midi = std::env::var_os("LAZYMIDI_BENCH_MIDI").expect("Provide a reference .mid");
        fs::copy(midi, dir.path().join("data/converted/sample.mid")).unwrap();
        for (method, path) in [
            ("GET", "/api/midi-files"),
            ("POST", "/api/convert-to-sheets"),
            ("POST", "/api/piano-sheet"),
        ] {
            let mut samples = Vec::new();
            for _ in 0..6 {
                let start = Instant::now();
                service
                    .request(
                        method,
                        path,
                        json!({"midi_filename":"sample.mid","preview":true}),
                    )
                    .unwrap();
                samples.push(start.elapsed().as_secs_f64() * 1000.);
            }
            let cold = samples.remove(0);
            samples.sort_by(f64::total_cmp);
            eprintln!("{path} cold {cold:.3} ms warm median {:.3} ms", samples[2]);
        }
        service.shutdown();
    }
}

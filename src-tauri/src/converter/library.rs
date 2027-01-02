use super::{safe_name, scoped_file};
use chrono::{Local, TimeZone};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) type Result<T> = std::result::Result<T, String>;
pub(super) fn msg(error: impl std::fmt::Display) -> String {
    error.to_string()
}
pub(super) fn now() -> f64 {
    seconds(SystemTime::now())
}
fn seconds(time: SystemTime) -> f64 {
    time.duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}
fn local_time(time: f64) -> String {
    Local
        .timestamp_opt(time.floor() as i64, 0)
        .single()
        .map(|t| t.format("%d.%m.%Y %H:%M").to_string())
        .unwrap_or_else(|| "—".into())
}
pub(super) fn ext(path: &Path) -> String {
    path.extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}
pub(super) fn linked(path: &Path) -> Result<bool> {
    let meta = fs::symlink_metadata(path).map_err(msg)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        Ok(meta.file_attributes() & 0x400 != 0)
    }
    #[cfg(not(windows))]
    {
        Ok(meta.file_type().is_symlink())
    }
}
fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}
pub(super) fn read_limited(path: &Path, max: u64) -> Result<Vec<u8>> {
    let file = File::open(path).map_err(msg)?;
    let len = file.metadata().map_err(msg)?.len();
    if len > max {
        return Err(format!("File exceeds {} KiB.", max / 1024));
    }
    let mut bytes = Vec::with_capacity(len as usize);
    file.take(max + 1).read_to_end(&mut bytes).map_err(msg)?;
    if bytes.len() as u64 > max {
        return Err("File grew beyond the allowed size.".into());
    }
    Ok(bytes)
}
fn stage_bytes(path: &Path, bytes: &[u8]) -> Result<tempfile::NamedTempFile> {
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().ok_or("Invalid destination")?)
        .map_err(msg)?;
    tmp.write_all(bytes).map_err(msg)?;
    tmp.as_file().sync_all().map_err(msg)?;
    Ok(tmp)
}
pub(super) fn atomic_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    stage_bytes(path, bytes)?.persist(path).map_err(msg)?;
    Ok(())
}
pub(super) struct Artwork {
    bytes: Vec<u8>,
    extension: &'static str,
}
impl Artwork {
    pub const MAX_BYTES: usize = 2 * 1024 * 1024;

    pub fn from_bytes(bytes: Vec<u8>) -> Option<Self> {
        if bytes.len() > Self::MAX_BYTES {
            return None;
        }
        let extension = if bytes.starts_with(b"\xff\xd8\xff") {
            "jpg"
        } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
            "png"
        } else if bytes.starts_with(b"RIFF")
            && bytes.get(8..12) == Some(b"WEBP")
            && matches!(bytes.get(12..16), Some(b"VP8 " | b"VP8L" | b"VP8X"))
        {
            "webp"
        } else {
            return None;
        };
        Some(Self { bytes, extension })
    }

    // Only a newly created file belongs to this transaction's rollback.
    fn publish(&self, dir: &Path) -> Result<(String, Option<PathBuf>)> {
        let name = format!(
            "thumbnail-{:x}.{}",
            Sha256::digest(&self.bytes),
            self.extension
        );
        let path = dir.join(&name);
        let created = match stage_bytes(&path, &self.bytes)?.persist_noclobber(&path) {
            Ok(_) => Some(path),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
                if linked(&path)?
                    || !path.is_file()
                    || read_limited(&path, Self::MAX_BYTES as u64)? != self.bytes
                {
                    return Err("Artwork filename collision.".into());
                }
                None
            }
            Err(e) => return Err(msg(e)),
        };
        Ok((format!("/converted/{name}"), created))
    }
}
fn parse_json(path: &Path, default: &Value) -> Result<Value> {
    if linked(path)? {
        return Err("Linked metadata file.".into());
    }
    let bytes = read_limited(path, 4 * 1024 * 1024)?;
    let value: Value =
        serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))
            .map_err(msg)?;
    if default.is_array() != value.is_array() || default.is_object() != value.is_object() {
        return Err("Invalid converter metadata.".into());
    }
    Ok(value)
}
pub(super) fn store_json(path: &Path, value: &Value) -> Result<()> {
    let bytes = serde_json::to_vec(value).map_err(msg)?;
    if bytes.len() > 4 * 1024 * 1024 {
        return Err("Converter metadata exceeds 4 MiB.".into());
    }
    if path.try_exists().map_err(msg)? {
        if linked(path)? {
            return Err("Linked converter metadata.".into());
        }
        let backup = if parse_json(path, value).is_ok() {
            suffixed(path, ".bak")
        } else {
            suffixed(path, &format!(".invalid-{}", uuid::Uuid::new_v4().simple()))
        };
        atomic_copy(path, &backup, true)?;
    }
    atomic_bytes(path, &bytes)
}
pub(super) fn read_store(path: &Path, default: Value) -> Result<Value> {
    if path.is_file() {
        if linked(path)? {
            return Err("Linked converter metadata.".into());
        }
        if let Ok(value) = parse_json(path, &default) {
            return Ok(value);
        }
    }
    let backup = suffixed(path, ".bak");
    if backup.is_file() {
        if let Ok(value) = parse_json(&backup, &default) {
            store_json(path, &value)?;
            return Ok(value);
        }
    }
    if path.is_file() {
        // Retain the invalid original once, without overwriting the last valid backup.
        fs::rename(
            path,
            suffixed(path, &format!(".invalid-{}", uuid::Uuid::new_v4().simple())),
        )
        .map_err(msg)?;
    }
    Ok(default)
}
fn atomic_copy(from: &Path, to: &Path, replace: bool) -> Result<()> {
    let mut tmp =
        tempfile::NamedTempFile::new_in(to.parent().ok_or("Invalid destination")?).map_err(msg)?;
    std::io::copy(&mut File::open(from).map_err(msg)?, &mut tmp).map_err(msg)?;
    tmp.as_file().sync_all().map_err(msg)?;
    if replace {
        tmp.persist(to).map_err(msg)?;
    } else {
        tmp.persist_noclobber(to).map_err(msg)?;
    }
    Ok(())
}
fn restore_deletion(
    stage: tempfile::TempDir,
    moved: Vec<(PathBuf, PathBuf)>,
    error: String,
) -> String {
    let mut failures = Vec::new();
    for (from, to) in moved.into_iter().rev() {
        let result = match fs::hard_link(&from, &to) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(msg(e)),
            Err(_) => atomic_copy(&from, &to, false),
        };
        match result {
            Ok(()) => {
                let _ = fs::remove_file(&from);
            }
            Err(reason) => failures.push(format!("{} ({reason})", to.display())),
        }
    }
    if failures.is_empty() {
        return error;
    }
    format!(
        "{error} Could not restore {}. Recover the staged files from {}.",
        failures.join(", "),
        stage.keep().display()
    )
}
fn digest(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut File::open(path).map_err(msg)?, &mut hash).map_err(msg)?;
    Ok(format!("{:x}", hash.finalize()))
}
pub(super) fn name_for(title: &str, default: &str) -> String {
    let text: String = title
        .chars()
        .take(150)
        .map(|ch| {
            if ch.is_control() || "/\\:*?\"<>|".contains(ch) {
                '_'
            } else {
                ch
            }
        })
        .collect();
    let name = text.trim_matches([' ', '.']);
    if !safe_name(name) {
        default.into()
    } else {
        name.into()
    }
}
pub(super) fn valid_settings(mut value: Value) -> Result<Value> {
    if serde_json::to_vec(&value).map_err(msg)?.len() > 1024 * 1024 {
        return Err("Invalid converter settings.".into());
    }
    let obj = value.as_object_mut().ok_or("Invalid converter settings.")?;
    obj.remove("visualizer_hands");
    obj.remove("youtube_cookies_browser");
    for (key, low, high) in [
        ("quantize", 0., 1000.),
        ("resilience", 0., 100.),
        ("break_lines_every", 1., 1000.),
        ("visualizer_speed", 50., 800.),
    ] {
        if obj
            .get(key)
            .is_some_and(|v| !v.as_f64().is_some_and(|n| n >= low && n <= high))
        {
            return Err(format!("Invalid {key}"));
        }
    }
    for (key, options) in [
        ("compute_device", &["cpu", "cuda", "mps"][..]),
        ("transpose_mode", &["none", "auto", "multi", "manual"]),
        ("place_shifted_notes", &["start", "end", "inorder"]),
        ("place_out_of_range_notes", &["start", "end", "inorder"]),
        ("break_lines_how", &["manually", "automatically"]),
    ] {
        if obj
            .get(key)
            .is_some_and(|v| !v.as_str().is_some_and(|s| options.contains(&s)))
        {
            return Err(format!("Invalid {key}"));
        }
    }
    for key in [
        "always_open_float",
        "sequential_quantizes",
        "classic_chord_order",
        "include_out_of_range",
        "show_bpm_changes_as_comments",
        "show_tempo_timing_marks",
        "visualizer_performance_mode",
    ] {
        if obj.get(key).is_some_and(|v| !v.is_boolean()) {
            return Err(format!("Invalid {key}"));
        }
    }
    if let Some(v) = obj.get("manual_transpose_points") {
        if !v.as_array().is_some_and(|a| {
            a.len() <= 10_000
                && a.iter().all(|p| {
                    p["chord"].is_u64()
                        && p["value"].as_i64().is_some_and(|n| (-50..=50).contains(&n))
                })
        }) {
            return Err("Invalid manual transpose points".into());
        }
    }
    if let Some(v) = obj.get("visualizer_scenes") {
        for scene in v.as_object().ok_or("Invalid visualizer scenes")?.values() {
            let scene = scene.as_object().ok_or("Invalid visualizer scenes")?;
            if scene.get("show_clothing").is_some_and(|v| !v.is_boolean()) {
                return Err("Invalid show_clothing".into());
            }
            if let Some(url) = scene.get("media_url").filter(|v| !v.is_null()) {
                let url = url.as_str().ok_or("Invalid background URL")?;
                if !url.is_empty()
                    && (url.contains("..")
                        || ![
                            "/visualizer-backgrounds/",
                            "http://converter.localhost/",
                            "https://converter.localhost/",
                            "converter://localhost/",
                        ]
                        .iter()
                        .any(|p| url.starts_with(p)))
                {
                    return Err("Background must be imported into the converter".into());
                }
            }
        }
    }
    Ok(value)
}

pub(super) struct Library {
    pub data: PathBuf,
    hashes: HashMap<PathBuf, (SystemTime, u64, String)>,
}
impl Library {
    pub fn open(data: PathBuf) -> Result<Self> {
        fs::create_dir_all(&data).map_err(msg)?;
        for section in ["converted", "soundfonts", "visualizer_backgrounds"] {
            let dir = data.join(section);
            fs::create_dir_all(&dir).map_err(msg)?;
            if linked(&dir)? {
                return Err("Linked converter storage directory.".into());
            }
        }
        Ok(Self {
            data,
            hashes: HashMap::new(),
        })
    }
    pub fn settings(&self) -> Result<Value> {
        let mut v = read_store(&self.data.join("settings.json"), json!({}))?;
        v.as_object_mut().unwrap().remove("visualizer_hands");
        Ok(v)
    }
    // Merge while the service holds the library lock across both the read and the write.
    pub fn update_settings(&self, changes: Value) -> Result<Value> {
        let Value::Object(changes) = changes else {
            return Err("Invalid converter settings.".into());
        };
        let mut current = self.settings()?;
        current.as_object_mut().unwrap().extend(changes);
        self.save_settings(current)
    }
    fn save_settings(&self, v: Value) -> Result<Value> {
        store_json(&self.data.join("settings.json"), &valid_settings(v)?)?;
        Ok(json!({"status":"success","message":"Settings saved"}))
    }
    pub(super) fn cookies_path(&self) -> PathBuf {
        self.data.join("cookies.txt")
    }
    pub(super) fn existing_cookies_path(&self) -> Result<PathBuf> {
        let path = self.cookies_path();
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err("No saved cookies.txt file found.".into());
            }
            Err(e) => return Err(msg(e)),
            Ok(_) => {}
        }
        if linked(&path)? {
            return Err("Linked cookies.txt is not supported.".into());
        }
        if !path.is_file() {
            return Err("No saved cookies.txt file found.".into());
        }
        Ok(path)
    }
    pub(super) fn has_youtube_cookies(&self) -> bool {
        let path = self.cookies_path();
        path.is_file() && !linked(&path).unwrap_or(true)
    }
    pub(super) fn import_youtube_cookies(&self, path: &Path) -> Result<Value> {
        if linked(path)? {
            return Err("Linked cookie files are not supported.".into());
        }
        if ext(path) != "txt" {
            return Err("Choose a cookies.txt file.".into());
        }
        let bytes = read_limited(path, 4 * 1024 * 1024)?;
        let text = std::str::from_utf8(&bytes)
            .map_err(|_| "Choose a valid Netscape cookies.txt file.".to_string())?;
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let has_cookie = text.lines().any(|line| {
            if line.trim().is_empty() {
                return false;
            }
            let entry = if let Some(rest) = line.strip_prefix("#HttpOnly_") {
                rest
            } else if line.starts_with('#') {
                return false;
            } else {
                line
            };
            let mut fields = entry.split('\t');
            let domain = fields.next().unwrap_or("");
            let _flag = fields.next();
            let _path = fields.next();
            let _secure = fields.next();
            let _expiration = fields.next();
            let name = fields.next().unwrap_or("");
            let value = fields.next();
            let extra = fields.next();
            !domain.trim().is_empty()
                && !name.trim().is_empty()
                && value.is_some()
                && extra.is_none()
        });
        if !has_cookie {
            return Err("Choose a valid Netscape cookies.txt file.".into());
        }
        let dest = self.cookies_path();
        match fs::symlink_metadata(&dest) {
            Ok(_) => {
                if linked(&dest)? {
                    return Err("Linked cookies.txt is not supported.".into());
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(msg(e)),
        }
        let mut tmp = tempfile::NamedTempFile::new_in(&self.data).map_err(msg)?;
        tmp.write_all(text.as_bytes()).map_err(msg)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            tmp.as_file()
                .set_permissions(fs::Permissions::from_mode(0o600))
                .map_err(msg)?;
        }
        tmp.as_file().sync_all().map_err(msg)?;
        tmp.persist(&dest).map_err(msg)?;
        Ok(json!({"youtube_cookies": true}))
    }
    pub(super) fn clear_youtube_cookies(&self) -> Result<Value> {
        let dest = self.cookies_path();
        match fs::symlink_metadata(&dest) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(json!({"youtube_cookies": false}));
            }
            Err(e) => return Err(msg(e)),
            Ok(_) => {}
        }
        if linked(&dest)? {
            return Err("Linked cookies.txt is not supported.".into());
        }
        fs::remove_file(&dest).map_err(msg)?;
        Ok(json!({"youtube_cookies": false}))
    }
    fn records(&self) -> Result<Vec<Value>> {
        match read_store(&self.data.join("history.json"), json!([]))? {
            Value::Array(v) => Ok(v),
            _ => Err("Invalid converter history".into()),
        }
    }
    pub fn history(&self, limit: usize) -> Result<Value> {
        let mut records = self.records()?;
        records.reverse();
        if limit != 0 {
            records.truncate(limit);
        }
        for v in records.iter_mut().filter(|v| v.is_object()) {
            v["time_str"] = json!(local_time(v["timestamp"].as_f64().unwrap_or_default()));
            if let Some(name) = v["midi_name"].as_str() {
                v["download_url"] = json!(format!("/converted/{}", url_name(name)));
            }
        }
        Ok(Value::Array(records))
    }
    fn append(&self, record: Value) -> Result<()> {
        let mut records = self.records()?;
        records.push(record);
        if records.len() > 200 {
            records.drain(..records.len() - 200);
        }
        store_json(&self.data.join("history.json"), &Value::Array(records))
    }
    fn destination(&self, stem: &str, extension: &str) -> Result<PathBuf> {
        let dir = self.data.join("converted");
        if linked(&dir)? {
            return Err("Linked converter storage directory.".into());
        }
        for n in 0.. {
            let filename = if n == 0 {
                format!("{stem}.{extension}")
            } else {
                format!("{stem}_{n}.{extension}")
            };
            if !safe_name(&filename) {
                return Err("Invalid storage filename.".into());
            }
            let path = dir.join(filename);
            if fs::symlink_metadata(&path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            {
                return Ok(path);
            }
            if !path.try_exists().map_err(msg)? {
                return Err("Invalid storage destination.".into());
            }
        }
        unreachable!()
    }
    pub fn publish_midi(
        &self,
        bytes: &[u8],
        stem: &str,
        entry: Option<&mut Value>,
        artwork: Option<&Artwork>,
    ) -> Result<Value> {
        if !bytes.starts_with(b"MThd") {
            return Err("That is not a MIDI file.".into());
        }
        let path = self.destination(&name_for(stem, "Piano"), "mid")?;
        let name = path.file_name().unwrap().to_string_lossy();
        stage_bytes(&path, bytes)?
            .persist_noclobber(&path)
            .map_err(msg)?;
        if let Some(record) = entry {
            let mut new_artwork = None;
            if let Some((url, created)) = artwork.and_then(|a| a.publish(path.parent()?).ok()) {
                record["thumbnail_url"] = json!(url);
                new_artwork = created;
            }
            record["midi_name"] = json!(name);
            if let Err(mut error) = self.append(record.clone()) {
                for file in std::iter::once(path.as_path()).chain(new_artwork.as_deref()) {
                    if let Err(e) = fs::remove_file(file) {
                        error.push_str(&format!(" Could not remove {}: {e}", file.display()));
                    }
                }
                return Err(error);
            }
        }
        Ok(
            json!({"success":true,"midi_filename":name,"midi_name":name,"download_url":format!("/converted/{}",url_name(&name))}),
        )
    }
    pub fn midi_path(&self, name: &str) -> Result<PathBuf> {
        if !["mid", "midi"].contains(&ext(Path::new(name)).as_str()) {
            return Err("Invalid MIDI filename.".into());
        }
        scoped_file(&self.data.join("converted"), name)
    }
    pub fn list(&mut self) -> Result<Value> {
        let records = self.records()?;
        let history: HashMap<_, _> = records
            .iter()
            .filter_map(|r| Some((r["midi_name"].as_str()?, r)))
            .collect();
        let mut files = Vec::new();
        for entry in fs::read_dir(self.data.join("converted")).map_err(msg)? {
            let entry = entry.map_err(msg)?;
            let path = entry.path();
            if !["mid", "midi"].contains(&ext(&path).as_str())
                || !entry.file_type().map_err(msg)?.is_file()
            {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let meta = entry.metadata().map_err(msg)?;
            let mtime = meta.modified().map_err(msg)?;
            let size = meta.len();
            let cached = self
                .hashes
                .get(&path)
                .filter(|(m, s, _)| *m == mtime && *s == size);
            let hash = if let Some((_, _, h)) = cached {
                h.clone()
            } else {
                let h = digest(&path)?;
                self.hashes.insert(path, (mtime, size, h.clone()));
                h
            };
            files.push((mtime, name, size, hash));
        }
        self.hashes.retain(|p, _| p.is_file());
        files.sort_unstable_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let mut seen = HashSet::new();
        let mut items = Vec::new();
        for (mtime, name, size, hash) in files {
            if !seen.insert(hash.clone()) {
                continue;
            }
            let rec = history.get(name.as_str()).copied().unwrap_or(&Value::Null);
            let field = |k: &str| rec[k].as_str().unwrap_or("");
            let source = field("type");
            let mut thumb = field("thumbnail_url").to_owned();
            if thumb.is_empty() && source == "youtube" && !field("video_id").is_empty() {
                thumb = format!(
                    "https://img.youtube.com/vi/{}/mqdefault.jpg",
                    field("video_id")
                );
            }
            items.push(json!({"filename":name,"download_url":format!("/converted/{}",url_name(&name)),"file_size":size,
                "modified_time":seconds(mtime),"time_str":local_time(seconds(mtime)),"thumbnail_url":thumb,"video_title":field("video_title"),
                "video_id":field("video_id"),"source_type":source,"source_url":field(&format!("{source}_url")),"content_hash":&hash[..16]}));
        }
        Ok(json!({"midi_files":items}))
    }
    pub fn delete(&self, body: &Value) -> Result<Value> {
        let name = body["midi_filename"].as_str();
        let history = body.get("timestamp").is_some();
        if !history && name.is_none() {
            return Err("A history record or MIDI filename is required.".into());
        }
        let records = self.records()?;
        let (remove, keep): (Vec<_>, Vec<_>) = records.into_iter().partition(|r| {
            if !history {
                return r["midi_name"].as_str() == name;
            }
            r["timestamp"].as_f64() == body["timestamp"].as_f64()
                && name.is_none_or(|id| r["midi_name"].as_str() == Some(id))
                && body.get("type").is_none_or(|kind| r["type"] == *kind)
        });
        if history
            && (remove.len() != 1
                || !(body["timestamp"].is_number()
                    || body["timestamp"].is_null() && name.is_some()))
        {
            return Err("History entry is missing or ambiguous. Refresh the library.".into());
        }
        let mut names: HashSet<&str> = remove
            .iter()
            .filter_map(|r| r["midi_name"].as_str())
            .collect();
        if !history {
            names.extend(name);
        }
        let converted = self.data.join("converted");
        let stage = tempfile::tempdir_in(&converted).map_err(msg)?;
        let mut moved = Vec::new();
        let result = (|| {
            let mut deleted = Vec::new();
            for name in names {
                if keep.iter().any(|r| r["midi_name"].as_str() == Some(name)) {
                    continue;
                }
                if !safe_name(name) || !["mid", "midi"].contains(&ext(Path::new(name)).as_str()) {
                    return Err("Invalid MIDI filename.".into());
                }
                let file = converted.join(name);
                if !file.try_exists().map_err(msg)? && remove.is_empty() {
                    return Err("MIDI file not found.".into());
                }
                let stem = file.file_stem().unwrap().to_string_lossy();
                let other = if ext(&file) == "mid" { "midi" } else { "mid" };
                let mut paths = vec![file.clone()];
                if !file.with_extension(other).exists() {
                    paths.push(converted.join(format!("{stem}_sheets.txt")));
                }
                for path in paths {
                    if path.try_exists().map_err(msg)? {
                        if linked(&path)? || !path.is_file() {
                            return Err("Expected a regular library file.".into());
                        }
                        let staged = stage.path().join(path.file_name().unwrap());
                        fs::rename(&path, &staged).map_err(msg)?;
                        moved.push((staged, path));
                    }
                }
                deleted.push(name.to_owned());
            }
            if !remove.is_empty() {
                store_json(&self.data.join("history.json"), &Value::Array(keep))?;
            }
            Ok(json!({"status":"success","deleted_midi_names":deleted}))
        })();
        result.map_err(|error| restore_deletion(stage, moved, error))
    }
    pub fn sheet_content(&self, name: &str) -> Result<Value> {
        if ext(Path::new(name)) != "txt" {
            return Err("Invalid sheet filename.".into());
        }
        let path = scoped_file(&self.data.join("converted"), name)?;
        let mut bytes = Vec::new();
        File::open(path)
            .map_err(msg)?
            .take(512 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(msg)?;
        let truncated = bytes.len() > 512 * 1024;
        bytes.truncate(512 * 1024);
        Ok(
            json!({"success":true,"filename":name,"content":String::from_utf8_lossy(&bytes),"truncated":truncated}),
        )
    }
    pub fn soundfonts(&self) -> Result<Value> {
        let mut paths = fs::read_dir(self.data.join("soundfonts"))
            .map_err(msg)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| ext(p) == "sf2")
            .collect::<Vec<_>>();
        paths.sort();
        let mut items = Vec::new();
        let mut unnamed = 0;
        for path in paths {
            if !path.is_file() || linked(&path)? {
                continue;
            }
            let name = path.file_name().unwrap().to_string_lossy();
            let stem = path.file_stem().unwrap().to_string_lossy();
            let hex = stem.split('_').next().unwrap_or("");
            let label = if hex.len() == 32 && hex.bytes().all(|c| c.is_ascii_hexdigit()) {
                let props = read_store(&suffixed(&path, ".json"), json!({}))?;
                props["display_name"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_owned)
                    .or_else(|| bank_name(&path))
                    .unwrap_or_else(|| {
                        unnamed += 1;
                        format!("Imported SoundFont {unnamed}")
                    })
            } else {
                name.to_string()
            };
            items.push(json!({"filename":name,"display_name":label,"url":format!("/soundfonts/{}",url_name(&name)),"size":path.metadata().map_err(msg)?.len()}));
        }
        Ok(json!({"soundfonts":items}))
    }
    pub fn import_asset(&self, path: &Path, kind: &str) -> Result<Value> {
        let extension = ext(path);
        let size = path.metadata().map_err(msg)?.len();
        if kind == "soundfont" {
            let mut header = [0; 12];
            File::open(path)
                .map_err(msg)?
                .read_exact(&mut header)
                .map_err(msg)?;
            if extension != "sf2" || &header[..4] != b"RIFF" || &header[8..] != b"sfbk" {
                return Err("Choose a valid SF2 SoundFont.".into());
            }
            let name = format!("{}.sf2", uuid::Uuid::new_v4().simple());
            let dest = self.data.join("soundfonts").join(&name);
            let label = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Imported SoundFont.sf2")
                .chars()
                .filter(|c| !c.is_control())
                .take(254)
                .collect::<String>();
            let metadata = suffixed(&dest, ".json");
            atomic_bytes(
                &metadata,
                &serde_json::to_vec(&json!({"display_name":label})).map_err(msg)?,
            )?;
            if let Err(e) = atomic_copy(path, &dest, false) {
                let _ = fs::remove_file(metadata);
                return Err(e);
            }
            return Ok(json!({"filename":name}));
        }
        let image = ["png", "jpg", "jpeg", "webp", "gif"].contains(&extension.as_str());
        if !image && !["mp4", "webm", "mov"].contains(&extension.as_str()) {
            return Err("Unsupported visualizer background.".into());
        }
        if size > if image { 25 } else { 250 } * 1024 * 1024 {
            return Err("Visualizer background too large.".into());
        }
        let name = format!("{}.{extension}", uuid::Uuid::new_v4().simple());
        atomic_copy(
            path,
            &self.data.join("visualizer_backgrounds").join(&name),
            false,
        )?;
        Ok(
            json!({"url":format!("/visualizer-backgrounds/{name}"),"type":if image {"image"} else {"video"}}),
        )
    }
}

fn url_name(name: &str) -> String {
    let mut url = reqwest::Url::parse("http://localhost/").unwrap();
    url.path_segments_mut().unwrap().pop_if_empty().push(name);
    url.path()[1..].to_string()
}
fn bank_name(path: &Path) -> Option<String> {
    let mut data = Vec::new();
    File::open(path)
        .ok()?
        .take(65536)
        .read_to_end(&mut data)
        .ok()?;
    if data.get(..4)? != b"RIFF" || data.get(8..16)? != b"sfbkLIST" || data.get(20..24)? != b"INFO"
    {
        return None;
    }
    let end = (20usize
        .saturating_add(u32::from_le_bytes(data.get(16..20)?.try_into().ok()?) as usize))
    .min(data.len());
    let mut pos = 24;
    while pos + 8 <= end {
        let size = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().ok()?) as usize;
        let start = pos + 8;
        if size > end - start {
            break;
        }
        if &data[pos..pos + 4] == b"INAM" && (1..=256).contains(&size) {
            let raw = data[start..start + size].split(|c| *c == 0).next()?;
            let label = String::from_utf8_lossy(raw).trim().to_owned();
            return (!label.is_empty()).then_some(label);
        }
        pos = start + size + (size & 1);
    }
    None
}

impl Library {
    pub fn import_folder(&self, source: &Path) -> Result<Value> {
        if linked(source)? {
            return Err("Choose a real folder, not a link.".into());
        }
        let mut source = source.canonicalize().map_err(msg)?;
        if !source.is_dir() {
            return Err("Choose a converter or MIDI folder.".into());
        }
        if source
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("converted"))
        {
            source.pop();
        }
        let target = self.data.canonicalize().map_err(msg)?;
        if source.starts_with(&target) || target.starts_with(&source) {
            return Err("Choose a separate converter installation.".into());
        }
        let history_path = source.join("history.json");
        let history = if history_path.is_file() && !linked(&history_path)? {
            parse_json(&history_path, &json!([]))?
        } else {
            json!([])
        };
        let history = history.as_array().unwrap();
        if history.iter().any(|r| {
            !r.is_object()
                || ["midi_name", "video_title", "type", "thumbnail_url"]
                    .iter()
                    .any(|k| !r[*k].is_null() && !r[*k].is_string())
                || !r["timestamp"].is_null() && !r["timestamp"].is_number()
        }) {
            return Err("Invalid history entry.".into());
        }
        let settings_path = source.join("settings.json");
        let mut settings = if !target.join("settings.json").exists()
            && settings_path.is_file()
            && !linked(&settings_path)?
        {
            let mut v = parse_json(&settings_path, &json!({}))?;
            v.as_object_mut().unwrap().retain(|k, _| {
                let s = k.to_ascii_lowercase();
                !s.contains("cookie") && !s.contains("path") && !s.starts_with("site_")
            });
            let scenes = v.as_object_mut().unwrap().remove("visualizer_scenes");
            let mut v = valid_settings(v)?;
            if let Some(s) = scenes {
                if !s
                    .as_object()
                    .is_some_and(|o| o.values().all(Value::is_object))
                {
                    return Err("Invalid visualizer scenes.".into());
                }
                v["visualizer_scenes"] = s;
            }
            Some(v)
        } else {
            None
        };
        let mut names = HashMap::new();
        let (mut copied, mut midis, mut skipped) = (0, 0, 0);
        for (key, extensions) in [
            (
                "converted",
                &["mid", "midi", "txt", "png", "jpg", "jpeg", "webp"][..],
            ),
            ("soundfonts", &["sf2"]),
            (
                "visualizer_backgrounds",
                &["png", "jpg", "jpeg", "webp", "gif", "mp4", "webm", "mov"],
            ),
        ] {
            let mut folder = source.join(key);
            if key == "converted" && !folder.is_dir() {
                folder = source.clone();
            }
            if key == "visualizer_backgrounds" && source.join("visualizer-backgrounds").is_dir() {
                folder = source.join("visualizer-backgrounds");
            }
            if !folder.is_dir() || linked(&folder)? {
                continue;
            }
            let dest_dir = target.join(key);
            if linked(&dest_dir)? {
                return Err("Linked import destination.".into());
            }
            for entry in fs::read_dir(folder).map_err(msg)? {
                let path = entry.map_err(msg)?.path();
                let extension = ext(&path);
                if !path.is_file() || linked(&path)? || !extensions.contains(&extension.as_str()) {
                    continue;
                }
                let Some(name) = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .filter(|s| safe_name(s))
                else {
                    continue;
                };
                let mut dest = dest_dir.join(name);
                let mut duplicate = false;
                if dest.try_exists().map_err(msg)? {
                    if linked(&dest)? {
                        return Err("Linked import destination.".into());
                    }
                    let hash = digest(&path)?;
                    if digest(&dest)? != hash {
                        let stem = path.file_stem().unwrap().to_string_lossy();
                        dest = dest_dir.join(format!(
                            "{stem}_import_{}.{}",
                            &hash[..12],
                            path.extension().unwrap().to_string_lossy()
                        ));
                    }
                    if dest.try_exists().map_err(msg)? {
                        if linked(&dest)? || digest(&dest)? != hash {
                            return Err("Imported filename collision.".into());
                        }
                        duplicate = true;
                    }
                }
                if duplicate {
                    skipped += 1;
                } else {
                    atomic_copy(&path, &dest, false)?;
                    copied += 1;
                    if key == "converted" && ["mid", "midi"].contains(&extension.as_str()) {
                        midis += 1;
                    }
                }
                names.insert(
                    (key, name.to_owned()),
                    dest.file_name().unwrap().to_string_lossy().into_owned(),
                );
            }
        }
        if names.is_empty() {
            return Err(
                "No MIDI, sheets or supported converter assets found in this folder.".into(),
            );
        }
        let mut records = self.records()?;
        let mut added = 0;
        for old in history {
            let Some(name) = old["midi_name"].as_str() else {
                continue;
            };
            if !["mid", "midi"].contains(&ext(Path::new(name)).as_str()) {
                continue;
            }
            let Some(mapped) = names.get(&("converted", name.into())) else {
                continue;
            };
            let mut item = old.clone();
            item["midi_name"] = json!(mapped);
            if let Some(filename) = old["thumbnail_url"]
                .as_str()
                .and_then(|v| v.strip_prefix("/converted/"))
            {
                item["thumbnail_url"] = json!(names
                    .get(&("converted", filename.into()))
                    .map(|n| format!("/converted/{n}"))
                    .unwrap_or_default());
            }
            if !records.iter().any(|e| {
                ["midi_name", "timestamp", "type"]
                    .iter()
                    .all(|k| e[*k] == item[*k])
            }) {
                records.push(item);
                added += 1;
            }
        }
        if added > 0 {
            store_json(&target.join("history.json"), &Value::Array(records))?;
        }
        if let Some(v) = settings.as_mut() {
            if let Some(scenes) = v["visualizer_scenes"].as_object_mut() {
                for scene in scenes.values_mut() {
                    if let Some(url) = scene["media_url"].as_str().filter(|s| !s.is_empty()) {
                        let name = url.rsplit(['/', '\\']).next().unwrap_or("");
                        scene["media_url"] = json!(names
                            .get(&("visualizer_backgrounds", name.into()))
                            .map(|n| format!("/visualizer-backgrounds/{n}"))
                            .unwrap_or_default());
                    }
                }
            }
            self.save_settings(v.take())?;
        }
        Ok(json!({"copied":copied,"midis":midis,"skipped":skipped,"history":added}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn downloaded_artwork_is_shared_and_rolled_back_with_its_midi() {
        let temp = tempfile::tempdir().unwrap();
        let mut lib = Library::open(temp.path().to_owned()).unwrap();
        let dir = lib.data.join("converted");
        let bytes = include_bytes!("../../icons/32x32.png").to_vec();
        let artwork = Artwork::from_bytes(bytes.clone()).unwrap();
        let mut tiktok =
            json!({"type":"tiktok","video_id":"1","video_title":"Piano","thumbnail_url":""});
        let mut discord = json!({"type":"discord","video_id":"2","thumbnail_url":""});
        lib.publish_midi(b"MThd one", "one", Some(&mut tiktok), Some(&artwork))
            .unwrap();
        lib.publish_midi(b"MThd two", "two", Some(&mut discord), Some(&artwork))
            .unwrap();
        let url = tiktok["thumbnail_url"].as_str().unwrap();
        let path = dir.join(url.strip_prefix("/converted/").unwrap());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(discord["thumbnail_url"], url);
        assert_eq!(lib.history(0).unwrap()[0]["thumbnail_url"], url);
        assert!(lib.list().unwrap()["midi_files"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["thumbnail_url"] == url));
        assert_eq!(dir.read_dir().unwrap().count(), 3);

        // Deny the next history backup while leaving the committed history readable.
        let backup = lib.data.join("history.json.bak");
        fs::remove_file(&backup).unwrap();
        fs::create_dir(&backup).unwrap();
        let other = Artwork::from_bytes(include_bytes!("../../icons/64x64.png").to_vec()).unwrap();
        for cover in [&artwork, &other] {
            assert!(lib
                .publish_midi(b"MThd three", "three", Some(&mut json!({})), Some(cover))
                .is_err());
            assert_eq!(dir.read_dir().unwrap().count(), 3);
            assert!(!dir.join("three.mid").exists());
            assert_eq!(fs::read(&path).unwrap(), bytes);
            assert_eq!(lib.history(0).unwrap().as_array().unwrap().len(), 2);
        }
    }
    #[test]
    fn unsupported_or_conflicting_artwork_preserves_library_files_and_preview_fallbacks() {
        let temp = tempfile::tempdir().unwrap();
        let mut lib = Library::open(temp.path().to_owned()).unwrap();
        assert!(Artwork::from_bytes(b"<html>not an image</html>".to_vec()).is_none());
        let mut large = include_bytes!("../../icons/32x32.png").to_vec();
        large.resize(Artwork::MAX_BYTES + 1, 0);
        assert!(Artwork::from_bytes(large).is_none());
        let bytes = include_bytes!("../../icons/32x32.png").to_vec();
        let collision = lib
            .data
            .join("converted")
            .join(format!("thumbnail-{:x}.png", Sha256::digest(&bytes)));
        fs::write(&collision, b"existing user file").unwrap();
        let artwork = Artwork::from_bytes(bytes).unwrap();
        for (source, cover) in [
            ("tiktok", Some(&artwork)),
            ("discord", None),
            ("youtube", None),
        ] {
            let mut record = json!({"type":source,"video_id":"example","thumbnail_url":""});
            let midi = format!("MThd {source}");
            lib.publish_midi(midi.as_bytes(), source, Some(&mut record), cover)
                .unwrap();
        }
        assert_eq!(fs::read(collision).unwrap(), b"existing user file");
        for item in lib.list().unwrap()["midi_files"].as_array().unwrap() {
            assert_eq!(
                item["thumbnail_url"],
                if item["source_type"] == "youtube" {
                    "https://img.youtube.com/vi/example/mqdefault.jpg"
                } else {
                    ""
                }
            );
        }
    }
    #[test]
    fn deletion_rollback_preserves_collisions_and_restores_other_files() {
        let temp = tempfile::tempdir().unwrap();
        let stage = tempfile::tempdir_in(temp.path()).unwrap();
        let recovery = stage.path().to_owned();
        let piano = temp.path().join("piano.mid");
        let sheet = temp.path().join("piano_sheets.txt");
        let staged_piano = recovery.join("piano.mid");
        let staged_sheet = recovery.join("piano_sheets.txt");
        fs::write(&staged_piano, b"original music").unwrap();
        fs::write(&staged_sheet, b"original sheet").unwrap();
        fs::write(&sheet, b"new sheet").unwrap();
        let error = restore_deletion(
            stage,
            vec![
                (staged_piano, piano.clone()),
                (staged_sheet.clone(), sheet.clone()),
            ],
            "History write failed.".into(),
        );
        assert!(error.contains("History write failed."));
        assert!(error.contains(&*recovery.to_string_lossy()));
        assert_eq!(fs::read(piano).unwrap(), b"original music");
        assert_eq!(fs::read(sheet).unwrap(), b"new sheet");
        assert_eq!(fs::read(staged_sheet).unwrap(), b"original sheet");
    }
    #[test]
    fn settings_from_different_windows_survive_reopening() {
        let temp = tempfile::tempdir().unwrap();
        let open = || Library::open(temp.path().to_owned()).unwrap();
        let lib = open();
        lib.update_settings(json!({"hand_left_color":"#12abcd","visualizer_particles":false}))
            .unwrap();
        lib.update_settings(json!({"quantize":80})).unwrap();
        lib.update_settings(json!({
            "visualizer_scenes":{"classic":{"sheet":true,"show_clothing":false}},
            "visualizer_performance_mode":true,
        }))
        .unwrap();
        lib.update_settings(json!({"visualizer_soundfont":"builtin"}))
            .unwrap();
        assert!(lib.update_settings(json!({"visualizer_speed":0})).is_err());
        assert!(lib
            .update_settings(json!({"visualizer_performance_mode":"false"}))
            .is_err());
        assert!(lib
            .update_settings(json!({"visualizer_scenes":{"lumen":{"show_clothing":0}}}))
            .is_err());
        drop(lib);
        let saved = open().settings().unwrap();
        assert_eq!(saved["hand_left_color"], "#12abcd");
        assert_eq!(saved["visualizer_particles"], false);
        assert_eq!(saved["visualizer_scenes"]["classic"]["sheet"], true);
        assert_eq!(
            saved["visualizer_scenes"]["classic"]["show_clothing"],
            false
        );
        assert_eq!(saved["visualizer_performance_mode"], true);
        assert_eq!(saved["quantize"], 80);
        assert_eq!(saved["visualizer_soundfont"], "builtin");
        assert!(saved.get("visualizer_speed").is_none());
    }
    #[test]
    fn recovery_keeps_last_valid_data_and_quarantines_bad_json() {
        let temp = tempfile::tempdir().unwrap();
        let lib = Library::open(temp.path().to_owned()).unwrap();
        lib.save_settings(json!({"quantize":5})).unwrap();
        lib.save_settings(json!({"quantize":10})).unwrap();
        fs::write(temp.path().join("settings.json"), "{").unwrap();
        assert_eq!(lib.settings().unwrap()["quantize"], 5);
        assert!(fs::read_dir(temp.path()).unwrap().any(|e| e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("settings.json.invalid-")));
        assert!(lib.save_settings(json!({"quantize":-1})).is_err());
    }
    #[test]
    fn delete_history_targets_one_file_even_with_colliding_timestamps() {
        let temp = tempfile::tempdir().unwrap();
        let lib = Library::open(temp.path().to_owned()).unwrap();
        let dir = temp.path().join("converted");
        for (name, time) in [("a", 1.0), ("b", 1.0), ("c", 1.0005)] {
            fs::write(dir.join(format!("{name}.mid")), b"MThd").unwrap();
            fs::write(dir.join(format!("{name}_sheets.txt")), b"notes").unwrap();
            lib.append(json!({"midi_name":format!("{name}.mid"), "timestamp":time, "type":"file"}))
                .unwrap();
        }
        assert!(lib.delete(&json!({"timestamp":1})).is_err());
        let entry = json!({"timestamp":1,"midi_filename":"a.mid","type":"file"});
        lib.delete(&entry).unwrap();
        assert!(lib.delete(&entry).is_err());
        assert_eq!(lib.records().unwrap().len(), 2);
        for name in ["a", "b", "c"] {
            assert_eq!(dir.join(format!("{name}.mid")).exists(), name != "a");
            assert_eq!(dir.join(format!("{name}_sheets.txt")).exists(), name != "a");
        }
    }

    #[test]
    fn duplicate_import_remaps_history_and_preserves_originals() {
        let temp = tempfile::tempdir().unwrap();
        let mut lib = Library::open(temp.path().join("dest")).unwrap();
        let source = temp.path().join("old");
        fs::create_dir_all(source.join("converted")).unwrap();
        fs::write(lib.data.join("converted/piano.mid"), b"MThd old").unwrap();
        fs::write(source.join("converted/piano.mid"), b"MThd new").unwrap();
        fs::write(
            source.join("history.json"),
            br#"[{"midi_name":"piano.mid","timestamp":3,"type":"file"}]"#,
        )
        .unwrap();
        assert_eq!(lib.import_folder(&source).unwrap()["copied"], 1);
        assert_eq!(
            lib.import_folder(&source).unwrap(),
            json!({"copied":0,"midis":0,"skipped":1,"history":0})
        );
        let hist = lib.history(10).unwrap();
        assert!(hist[0]["midi_name"].as_str().unwrap().contains("_import_"));
        assert_eq!(
            lib.list().unwrap()["midi_files"].as_array().unwrap().len(),
            2
        );
        lib.delete(&json!({"timestamp":3})).unwrap();
        assert_eq!(
            fs::read(lib.data.join("converted/piano.mid")).unwrap(),
            b"MThd old"
        );
        assert_eq!(
            fs::read(source.join("converted/piano.mid")).unwrap(),
            b"MThd new"
        );
    }
    #[test]
    fn youtube_cookies_import_validation_and_clear() {
        let temp = tempfile::tempdir().unwrap();
        let lib = Library::open(temp.path().join("data")).unwrap();
        assert!(!lib.has_youtube_cookies());
        assert_eq!(
            lib.existing_cookies_path().unwrap_err(),
            "No saved cookies.txt file found."
        );
        assert_eq!(
            lib.clear_youtube_cookies().unwrap(),
            json!({"youtube_cookies": false})
        );

        let valid = temp.path().join("cookies.txt");
        fs::write(
            &valid,
            "# Netscape HTTP Cookie File\n\n.youtube.com\tTRUE\t/\tTRUE\t1893456000\tSID\tabc123\n",
        )
        .unwrap();
        assert_eq!(
            lib.import_youtube_cookies(&valid).unwrap(),
            json!({"youtube_cookies": true})
        );
        assert!(lib.has_youtube_cookies());
        assert_eq!(lib.existing_cookies_path().unwrap(), lib.cookies_path());
        assert_eq!(
            fs::read_to_string(lib.cookies_path()).unwrap(),
            fs::read_to_string(&valid).unwrap()
        );

        let http_only = temp.path().join("httponly.txt");
        fs::write(
            &http_only,
            "# Netscape HTTP Cookie File\n#HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t1893456000\tHSID\txyz789\n",
        )
        .unwrap();
        assert_eq!(
            lib.import_youtube_cookies(&http_only).unwrap(),
            json!({"youtube_cookies": true})
        );
        assert!(lib.has_youtube_cookies());

        assert_eq!(
            lib.clear_youtube_cookies().unwrap(),
            json!({"youtube_cookies": false})
        );
        assert!(!lib.has_youtube_cookies());
        assert_eq!(
            lib.existing_cookies_path().unwrap_err(),
            "No saved cookies.txt file found."
        );

        let wrong_ext = temp.path().join("cookies.json");
        fs::write(&wrong_ext, ".youtube.com\tTRUE\t/\tTRUE\t1\tSID\tval\n").unwrap();
        assert_eq!(
            lib.import_youtube_cookies(&wrong_ext).unwrap_err(),
            "Choose a cookies.txt file."
        );

        let invalid = temp.path().join("invalid.txt");
        fs::write(&invalid, "# Just a comment\nnot a valid cookie line\n").unwrap();
        assert_eq!(
            lib.import_youtube_cookies(&invalid).unwrap_err(),
            "Choose a valid Netscape cookies.txt file."
        );

        let empty = temp.path().join("empty.txt");
        fs::write(&empty, "").unwrap();
        assert_eq!(
            lib.import_youtube_cookies(&empty).unwrap_err(),
            "Choose a valid Netscape cookies.txt file."
        );
    }
    #[test]
    fn valid_settings_strips_legacy_youtube_cookies_browser() {
        for value in [json!("firefox"), json!(""), json!(123)] {
            let res =
                valid_settings(json!({"quantize": 50, "youtube_cookies_browser": value})).unwrap();
            assert!(res.get("youtube_cookies_browser").is_none());
            assert_eq!(res["quantize"], 50);
        }
    }
}

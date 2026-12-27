use super::library::{atomic_bytes, linked, msg, read_limited, store_json, valid_settings, Result};
use crate::commands::Error;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

const MAX_TEXT: u64 = 8 * 1024 * 1024;

fn path(data: &Path, key: &str, extension: &str) -> Result<PathBuf> {
    if key.len() != 64 || !key.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("Invalid manual transpose identity.".into());
    }
    fs::create_dir_all(data).map_err(msg)?;
    if linked(data)? {
        return Err("Linked converter storage directory.".into());
    }
    let dir = data.join("manual-transposes");
    fs::create_dir_all(&dir).map_err(msg)?;
    if linked(&dir)? {
        return Err("Linked converter storage directory.".into());
    }
    let path = dir.join(format!("{key}.{extension}"));
    if path.try_exists().map_err(msg)? && linked(&path)? {
        return Err("Linked manual transpose file.".into());
    }
    Ok(path)
}

fn key(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn record(settings: &Value) -> Result<Value> {
    let points = settings
        .get("manual_transpose_points")
        .ok_or("Missing manual transpose points.")?;
    let sequential = settings
        .get("sequential_quantizes")
        .cloned()
        .unwrap_or(false.into());
    if !sequential.is_boolean() {
        return Err("Invalid sequential grouping.".into());
    }
    valid_settings(json!({
        "manual_transpose_points": points,
        "quantize": settings.get("quantize").cloned().unwrap_or(35.into()),
        "sequential_quantizes": sequential,
    }))
}

fn token(song: &str, saved: &Value) -> String {
    format!("{song}:{}", key(saved.to_string().as_bytes()))
}

pub(super) fn midi(data: &Path, bytes: &[u8]) -> Result<Value> {
    let song = key(bytes);
    let path = path(data, &song, "json")?;
    let mut saved = json!({});
    if path.try_exists().map_err(msg)? {
        let raw = read_limited(&path, 1024 * 1024)?;
        let parsed = record(&serde_json::from_slice(&raw).map_err(msg)?)?;
        if parsed["manual_transpose_points"] != json!([]) {
            saved = parsed;
        }
    }
    Ok(json!({"token":token(&song,&saved),"settings":saved}))
}

#[tauri::command]
pub async fn manual_transposes(
    app: tauri::AppHandle,
    midi_filename: String,
) -> std::result::Result<Value, Error> {
    tauri::async_runtime::spawn_blocking(move || -> Result<_> {
        let service = super::native(&app)?;
        let (path, data) = {
            let library = service.library.lock().map_err(msg)?;
            (library.midi_path(&midi_filename)?, library.data.clone())
        };
        let bytes = read_limited(&path, 128 * 1024 * 1024)?;
        midi(&data, &bytes)
    })
    .await
    .map_err(msg)?
    .map_err(Error::from)
}

pub(super) fn apply(settings: &mut Value, saved: &Value, edit: Option<&str>) -> Result<()> {
    if let Some(expected) = edit {
        if saved["token"] != expected {
            return Err("MIDI or manual points changed. Reopen the song before editing.".into());
        }
        record(settings)?;
    } else {
        settings["manual_transpose_points"] = json!([]);
        settings.as_object_mut().ok_or("Invalid settings.")?.extend(
            saved["settings"]
                .as_object()
                .ok_or("Invalid manual transposes.")?
                .clone(),
        );
    }
    Ok(())
}

// Called under the sheet lock only after generation and the final revision check.
pub(crate) fn save_midi(data: &Path, source: &Value) -> Result<String> {
    let song = source["manual_token"]
        .as_str()
        .and_then(|t| t.split_once(':'))
        .map(|(song, _)| song)
        .ok_or("Missing manual transpose identity.")?;
    let points = record(&source["settings"])?;
    store_json(&path(data, song, "json")?, &points)?;
    Ok(if points["manual_transpose_points"] == json!([]) {
        token(song, &json!({}))
    } else {
        token(song, &points)
    })
}

pub(crate) fn load_text(data: &Path, original: &str) -> Result<String> {
    let file = path(data, &key(original.as_bytes()), "txt")?;
    if !file.try_exists().map_err(msg)? {
        return Ok(original.to_owned());
    }
    let text = String::from_utf8(read_limited(&file, MAX_TEXT)?).map_err(msg)?;
    if text.trim().is_empty() {
        return Err("Saved manual sheet is empty.".into());
    }
    Ok(text)
}

pub(crate) fn save_text(data: &Path, original: &str, text: &str) -> Result<()> {
    if text.len() as u64 > MAX_TEXT {
        return Err("Edited sheet exceeds 8 MiB.".into());
    }
    let file = path(data, &key(original.as_bytes()), "txt")?;
    if text == original {
        if file.try_exists().map_err(msg)? {
            fs::remove_file(file).map_err(msg)?;
        }
        Ok(())
    } else {
        atomic_bytes(&file, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn midi_restores_only_this_content_and_rejects_stale_and_invalid_edits() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        let first = midi(data, b"song A").unwrap();
        let settings = json!({"quantize":65,"sequential_quantizes":true,"manual_transpose_points":[{"chord":2,"value":-3}]});
        let mut source = json!({"manual_token":first["token"],"settings":settings});
        let saved = save_midi(data, &source).unwrap();
        let reopened = midi(data, b"song A").unwrap();
        assert_eq!(reopened["token"], saved);
        assert_eq!(reopened["settings"], settings);
        let mut loaded = json!({"quantize":35,"transpose_mode":"manual","manual_transpose_points":[{"chord":0,"value":5}]});
        assert!(apply(&mut loaded, &reopened, first["token"].as_str()).is_err());
        apply(&mut loaded, &reopened, None).unwrap();
        assert_eq!(record(&loaded).unwrap(), settings);
        let other = midi(data, b"song B").unwrap();
        assert!(apply(&mut loaded, &other, Some(&saved)).is_err());
        apply(&mut loaded, &other, None).unwrap();
        assert_eq!(loaded["manual_transpose_points"], json!([]));
        source["manual_token"] = saved.into();
        source["settings"]["manual_transpose_points"][0]["value"] = 51.into();
        assert!(save_midi(data, &source).is_err());
        assert_eq!(midi(data, b"song A").unwrap(), reopened);
        source["settings"]["manual_transpose_points"] = json!([]);
        save_midi(data, &source).unwrap();
        assert_eq!(midi(data, b"song A").unwrap(), first);
    }

    #[test]
    fn imported_sheet_edits_are_separate_from_original_and_reset_independently() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        let original = "1 [2@]\r\n";
        let other = "1 [2@]\n";
        let edited = lazymidi_core::qwerty_sheet::transpose_imported(original, 0, 1, 4)
            .unwrap()
            .0;
        save_text(data, original, &edited).unwrap();
        assert_eq!(load_text(data, original).unwrap(), edited);
        assert_eq!(load_text(data, other).unwrap(), other);
        save_text(data, other, &edited).unwrap();
        save_text(data, original, original).unwrap();
        assert_eq!(load_text(data, original).unwrap(), original);
        assert_eq!(load_text(data, other).unwrap(), edited);
    }
}

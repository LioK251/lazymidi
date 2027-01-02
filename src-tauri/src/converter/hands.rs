use super::library::{linked, msg, read_store, store_json, Library, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use lazymidi_core::piano_sheet::{analyze_with_source, split_midi, HandSettings};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, fs, path::PathBuf};

impl Library {
    fn hands_path(&self, hash: &str) -> Result<PathBuf> {
        let directory = self.data.join("piano-hands");
        fs::create_dir_all(&directory).map_err(msg)?;
        if linked(&directory)? {
            return Err("Linked hand storage directory.".into());
        }
        Ok(directory.join(format!("{hash}.json")))
    }
    pub(super) fn hand_settings(&self, bytes: &[u8]) -> Result<(String, HandSettings)> {
        let hash = format!("{:x}", Sha256::digest(bytes));
        let prefs = self.load_hands(&hash)?;
        Ok((hash, prefs))
    }
    fn load_hands(&self, hash: &str) -> Result<HandSettings> {
        let value = read_store(&self.hands_path(hash)?, json!({}))?;
        serde_json::from_value(value).map_err(msg)
    }
    // Only a score that passed the final sheet-generation check may change the shared split.
    pub(super) fn commit_score(&self, score: &mut Value) -> Result<()> {
        let hash = score["hands"]["hash"]
            .as_str()
            .ok_or("Missing score identity.")?;
        let mut prefs = self.load_hands(hash)?;
        if score["hands"]["revision"] != prefs.revision {
            return Err("Hand assignments changed. Refresh the score.".into());
        }
        let split = serde_json::from_value(score["split"].clone()).map_err(msg)?;
        if split != prefs.split {
            prefs.split = split;
            self.save_hands(hash, &mut prefs)?;
            score["hands"]["revision"] = prefs.revision.into();
        }
        Ok(())
    }
    fn save_hands(&self, hash: &str, prefs: &mut HandSettings) -> Result<()> {
        let path = self.hands_path(hash)?;
        let last = read_store(&path, json!({}))?;
        if last["revision"].as_u64().unwrap_or(0) != prefs.revision {
            return Err("Hand assignments changed. Reopen the MIDI to refresh.".into());
        }
        prefs.revision = prefs
            .revision
            .checked_add(1)
            .ok_or("Invalid hand revision.")?;
        store_json(&path, &json!(prefs))
    }
    pub(super) fn hand_map(&self, bytes: &[u8], body: &Value) -> Result<Value> {
        let (hash, mut prefs) = self.hand_settings(bytes)?;
        if body.get("hash").is_some_and(|h| h != &hash) {
            return Err("The MIDI file changed. Reopen it.".into());
        }
        if body["split_midi"] == true {
            if body.get("overrides").is_some() {
                return Err("Save hand corrections before exporting.".into());
            }
            let midi = split_midi(bytes, &prefs)?;
            return Ok(json!({"midi_base64": STANDARD.encode(midi)}));
        }
        if let Some(overrides) = body.get("overrides") {
            if body["hash"] != hash || body["revision"].as_u64() != Some(prefs.revision) {
                return Err("Hand assignments changed. Reopen the MIDI to refresh.".into());
            }
            prefs.overrides = serde_json::from_value(overrides.clone()).map_err(msg)?;
        }
        let (notes, source_hands) = analyze_with_source(bytes, &prefs)?;
        if body.get("overrides").is_some() {
            let ids: HashSet<_> = notes
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|n| n[0].as_str())
                .collect();
            if prefs.overrides.keys().any(|id| !ids.contains(id.as_str())) {
                return Err("Unknown piano note.".into());
            }
            self.save_hands(&hash, &mut prefs)?;
        }
        Ok(
            json!({"hash":hash,"revision":prefs.revision,"notes":notes,"source_hands":source_hands,"overrides":prefs.overrides}),
        )
    }
}

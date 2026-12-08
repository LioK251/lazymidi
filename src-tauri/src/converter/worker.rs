use super::{
    assets,
    library::{msg, name_for, now, read_limited, Artwork, Result},
    spawn_managed, ManagedProcess,
};
use reqwest::Url;
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{atomic::AtomicBool, mpsc},
    time::{Duration, Instant},
};

#[derive(Debug)]
pub(super) enum Input {
    File(PathBuf),
    Link(Url, &'static str),
}
impl Input {
    pub(super) fn setup_hint(&self) -> &'static str {
        match self {
            Self::File(_) => {
                "Choose “Set up audio conversion” in Convert to transcribe a local file."
            }
            Self::Link(..) => "Choose “Set up media links” in Convert to transcribe a media link.",
        }
    }
}
pub(super) fn link(raw: &str) -> Result<Input> {
    let raw = raw.trim();
    let url = Url::parse(raw)
        .or_else(|_| Url::parse(&format!("https://{raw}")))
        .map_err(msg)?;
    if !["https", "http"].contains(&url.scheme())
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return Err("Invalid media URL.".into());
    }
    let host = url.host_str().unwrap_or("");
    let source = match host {
        "youtube.com"
        | "www.youtube.com"
        | "m.youtube.com"
        | "music.youtube.com"
        | "youtu.be"
        | "www.youtube-nocookie.com"
            if url.path() != "/" =>
        {
            "youtube"
        }
        "tiktok.com" | "www.tiktok.com" | "m.tiktok.com" | "vt.tiktok.com" | "vm.tiktok.com"
            if url.path() != "/" =>
        {
            "tiktok"
        }
        "cdn.discordapp.com"
        | "media.discordapp.com"
        | "cdn.discordapp.net"
        | "media.discordapp.net"
            if url.path().starts_with("/attachments/") =>
        {
            "discord"
        }
        "musescore.com" | "www.musescore.com" | "s.musescore.com"
            if url
                .path_segments()
                .is_some_and(|mut it| it.any(|p| p == "scores" || p == "score")) =>
        {
            "musescore"
        }
        _ => return Err("Choose a YouTube, TikTok, Discord attachment or MuseScore URL.".into()),
    };
    Ok(Input::Link(url, source))
}
pub(super) fn thumbnail(value: &str) -> &str {
    let ok = Url::parse(value).ok().is_some_and(|u| {
        ["https", "http"].contains(&u.scheme())
            && u.username().is_empty()
            && u.password().is_none()
            && u.port().is_none()
            && u.host_str().is_some_and(|h| {
                [
                    "ytimg.com",
                    "youtube.com",
                    "tiktokcdn.com",
                    "tiktokcdn-us.com",
                    "tiktokcdn-live.com",
                    "musescore.com",
                ]
                .iter()
                .any(|d| h == *d || h.ends_with(&format!(".{d}")))
            })
    });
    if ok {
        value
    } else {
        ""
    }
}
fn artwork_host(source: &str, url: &Url) -> bool {
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return false;
    }
    let host = url.host_str().unwrap_or_default();
    match source {
        "tiktok" => [
            "tiktokcdn.com",
            "tiktokcdn-us.com",
            "tiktokcdn-eu.com",
            "tiktokcdn-live.com",
        ]
        .iter()
        .any(|domain| host == *domain || host.ends_with(&format!(".{domain}"))),
        "discord" => matches!(
            host,
            "cdn.discordapp.com"
                | "media.discordapp.com"
                | "cdn.discordapp.net"
                | "media.discordapp.net"
        ),
        _ => false,
    }
}
fn artwork_url(source: &str, info: &Value) -> Option<Url> {
    let alternatives = info["thumbnails"].as_array().into_iter().flatten().rev();
    info["thumbnail"]
        .as_str()
        .into_iter()
        .chain(alternatives.filter_map(|item| item["url"].as_str()))
        .filter_map(|value| Url::parse(value).ok())
        .find(|url| artwork_host(source, url))
}
fn download_artwork(source: &'static str, info: &Value, cancel: &AtomicBool) -> Option<Artwork> {
    let url = artwork_url(source, info)?;
    let mut headers = reqwest::header::HeaderMap::new();
    if source == "tiktok" {
        headers.insert(
            reqwest::header::REFERER,
            reqwest::header::HeaderValue::from_static("https://www.tiktok.com/"),
        );
    }
    let client = reqwest::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(8))
        .default_headers(headers)
        .user_agent(
            info["http_headers"]["User-Agent"]
                .as_str()
                .unwrap_or("Mozilla/5.0"),
        )
        .redirect(reqwest::redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() < 4 && artwork_host(source, attempt.url()) {
                attempt.follow()
            } else {
                attempt.error("Unsupported artwork redirect.")
            }
        }))
        .build()
        .ok()?;
    Artwork::from_bytes(assets::read_url(&client, url.as_str(), Artwork::MAX_BYTES, cancel).ok()?)
}
pub(super) struct Session {
    device: String,
    lib: PathBuf,
    model: PathBuf,
    process: ManagedProcess,
    replies: mpsc::Receiver<String>,
}
impl Session {
    fn start(
        base: &Path,
        lib: PathBuf,
        model: PathBuf,
        device: &str,
        cancel: &AtomicBool,
    ) -> Result<Self> {
        let mut cmd = assets::worker_command(base, "--transkun-worker", &lib, &model, device)?;
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut process = spawn_managed(&mut cmd)?;
        let stdout = process
            .child
            .stdout
            .take()
            .ok_or("No transcription output pipe.")?;
        let (tx, replies) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout)
                .lines()
                .map_while(std::result::Result::ok)
            {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let session = Self {
            device: device.into(),
            lib,
            model,
            process,
            replies,
        };
        session.reply(cancel, Duration::from_secs(180))?;
        Ok(session)
    }
    fn reply(&self, cancel: &AtomicBool, timeout: Duration) -> Result<()> {
        let deadline = Instant::now() + timeout;
        loop {
            assets::cancelled(cancel)?;
            match self.replies.recv_timeout(Duration::from_millis(30)) {
                Ok(line) => {
                    let value: Value = serde_json::from_str(&line).map_err(msg)?;
                    return if value["ok"] == true {
                        Ok(())
                    } else {
                        Err(value["error"]
                            .as_str()
                            .unwrap_or("Native transcription failed.")
                            .to_owned())
                    };
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err("Native transcription worker stopped unexpectedly.".into())
                }
                Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() > deadline => {
                    return Err("Transcription timed out.".into())
                }
                _ => {}
            }
        }
    }
}
pub(crate) fn child(args: Vec<std::ffi::OsString>, probe: bool) -> i32 {
    let result = (|| -> Result<()> {
        let [library, model, device] = args.as_slice() else {
            return Err("Expected library, model folder and compute device.".into());
        };
        let device = device.to_str().ok_or("Invalid compute device.")?;
        let device = if device == "mps" { "coreml" } else { device };
        let library = Path::new(library);
        if probe {
            return lazymidi_transkun::probe(library, Path::new(model), device);
        }
        let mut transcriber =
            lazymidi_transkun::Transcriber::new(library, Path::new(model), device)?;
        let mut stdout = std::io::stdout().lock();
        writeln!(stdout, "{}", json!({"ok":true})).map_err(msg)?;
        stdout.flush().map_err(msg)?;
        for line in std::io::stdin().lock().lines() {
            let [input, output]: [PathBuf; 2] =
                serde_json::from_str(&line.map_err(msg)?).map_err(msg)?;
            let result = transcriber
                .transcribe(&input, &AtomicBool::new(false))
                .and_then(|midi| fs::write(output, midi).map_err(msg));
            let response = match result {
                Ok(()) => json!({"ok":true}),
                Err(error) => json!({"error":error}),
            };
            writeln!(stdout, "{response}").map_err(msg)?;
            stdout.flush().map_err(msg)?;
        }
        Ok(())
    })();
    match result {
        Ok(()) => 0,
        Err(error) => {
            if probe {
                eprintln!("{error}");
            } else {
                println!("{}", json!({"error":error}));
            }
            1
        }
    }
}
pub(super) struct Conversion {
    pub midi: Vec<u8>,
    pub stem: String,
    pub record: Value,
    pub artwork: Option<Artwork>,
}
pub(super) fn convert(
    service: &super::Native,
    input: Input,
    device: &str,
    session: &mut Option<Session>,
    cancel: &AtomicBool,
    progress: impl Fn(&str),
) -> Result<Conversion> {
    let base = &service.base;
    let ffmpeg = &service.ffmpeg;
    let start = Instant::now();
    let temp = tempfile::tempdir_in(base).map_err(msg)?;
    let mut record = json!({"library":"transkun","thumbnail_url":""});
    let mut artwork = None;
    let setup_hint = input.setup_hint();
    let source_file = match input {
        Input::File(path) => {
            record["type"] = json!("file");
            record["video_title"] = json!(path.file_stem().unwrap_or_default().to_string_lossy());
            path
        }
        Input::Link(url, "musescore") => return super::score_download::fetch(&url, cancel),
        Input::Link(url, source) => {
            progress("Downloading media…");
            let (downloader, _) = assets::tool(base, "yt-dlp").ok_or(setup_hint)?;
            let mut cmd = Command::new(downloader);
            let formats = match source {
                "tiktok" => "bestaudio/best[format_id^=h264]/best",
                "youtube" => "bestaudio[ext!=mhtml]/best[ext!=mhtml]",
                _ => "bestaudio/best",
            };
            cmd.current_dir(temp.path())
                .args([
                    "--ignore-config",
                    "--no-playlist",
                    "--no-progress",
                    "--no-simulate",
                    "--write-info-json",
                    "--socket-timeout",
                    "30",
                    "-f",
                    formats,
                    "-o",
                    "source.%(ext)s",
                    "--print",
                    "after_move:filepath",
                    "--ffmpeg-location",
                ])
                .arg(ffmpeg);
            if let Some((kind, path)) = assets::js_runtime(base) {
                cmd.arg("--js-runtimes")
                    .arg(format!("{kind}:{}", path.display()));
            }
            let cookies = service
                .library
                .lock()
                .map_err(msg)?
                .data
                .join("cookies.txt");
            if source == "youtube" && cookies.is_file() && !super::library::linked(&cookies)? {
                cmd.arg("--cookies").arg(cookies);
            }
            cmd.arg("--").arg(url.as_str());
            let output = assets::run(&mut cmd, cancel, Duration::from_secs(3600)).map_err(|e| {
                format!("Media download failed. Check the link or update yt-dlp in Convert. {e}")
            })?;
            let path = PathBuf::from(
                output
                    .lines()
                    .last()
                    .ok_or("Downloader returned no media file.")?,
            );
            let path = if path.is_absolute() {
                path
            } else {
                temp.path().join(path)
            };
            let path = path.canonicalize().map_err(msg)?;
            if !path.starts_with(temp.path().canonicalize().map_err(msg)?) || !path.is_file() {
                return Err("Invalid downloaded media path.".into());
            }
            let info: Value = serde_json::from_slice(&read_limited(
                &temp.path().join("source.info.json"),
                16 * 1024 * 1024,
            )?)
            .map_err(msg)?;
            record["type"] = json!(source);
            record[format!("{source}_url")] = json!(url.as_str());
            record["video_title"] = json!(info["title"].as_str().unwrap_or("Audio"));
            record["video_id"] = info["id"].clone();
            if matches!(source, "tiktok" | "discord") {
                artwork = download_artwork(source, &info, cancel);
                assets::cancelled(cancel)?;
            } else {
                record["thumbnail_url"] =
                    json!(thumbnail(info["thumbnail"].as_str().unwrap_or("")));
            }
            path
        }
    };
    let (lib, model, _) = assets::engine(base, device).ok_or(setup_hint)?;
    progress("Decoding audio…");
    let wav = temp.path().join("audio.wav");
    assets::run(
        Command::new(ffmpeg)
            .args(["-v", "error", "-nostdin", "-i"])
            .arg(source_file)
            .args([
                "-map",
                "0:a:0",
                "-vn",
                "-ar",
                "44100",
                "-c:a",
                "pcm_f32le",
                "-rf64",
                "auto",
                "-y",
            ])
            .arg(&wav),
        cancel,
        Duration::from_secs(600),
    )?;
    progress("Transcribing piano…");
    if !session
        .as_ref()
        .is_some_and(|s| s.lib == lib && s.model == model && s.device == device)
    {
        *session = None;
        *session = Some(Session::start(base, lib, model, device, cancel)?);
    }
    let out = temp.path().join("result.mid");
    let active = session.as_mut().unwrap();
    let task = (|| -> Result<()> {
        let stdin = active
            .process
            .child
            .stdin
            .as_mut()
            .ok_or("Worker input closed.")?;
        writeln!(stdin, "{}", json!([wav, out])).map_err(msg)?;
        stdin.flush().map_err(msg)?;
        active.reply(cancel, Duration::from_secs(12 * 3600))
    })();
    if let Err(error) = task {
        *session = None;
        return Err(error);
    }
    let midi = read_limited(&out, 128 * 1024 * 1024)?;
    record["timestamp"] = json!(now());
    record["conversion_time"] = json!(start.elapsed().as_secs_f64());
    let stem = format!(
        "{}_lazymidi",
        name_for(record["video_title"].as_str().unwrap_or("Piano"), "Piano")
    );
    Ok(Conversion {
        midi,
        stem,
        record,
        artwork,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artwork_uses_the_downloaders_best_thumbnail_on_the_source_cdn() {
        let mut info = json!({
            "thumbnail":"https://p16.tiktokcdn-us.com/cover?t=1",
            "thumbnails":[
                {"url":"https://p1.tiktokcdn.com/small"},
                {"url":"https://p9.tiktokcdn-eu.com/large"}
            ]
        });
        assert_eq!(
            artwork_url("tiktok", &info).unwrap().as_str(),
            info["thumbnail"].as_str().unwrap()
        );
        info["thumbnail"] = json!("https://p16.tiktokcdn-us.com.other.example/cover");
        assert_eq!(
            artwork_url("tiktok", &info).unwrap().as_str(),
            "https://p9.tiktokcdn-eu.com/large"
        );
        assert!(artwork_url("discord", &info).is_none());
        for value in [
            "file:///tmp/cover",
            "http://cdn.discordapp.com/cover",
            "https://cdn.discordapp.com:8443/cover",
            "https://user@cdn.discordapp.com/cover",
            "https://cdn.discordapp.com.example/cover",
        ] {
            assert!(!artwork_host("discord", &Url::parse(value).unwrap()));
        }
        assert!(artwork_host(
            "discord",
            &Url::parse("https://media.discordapp.net/attachments/1/2/cover.png").unwrap()
        ));
        assert!(artwork_url("discord", &json!({})).is_none());
    }
}

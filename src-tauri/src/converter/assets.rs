use super::library::{msg, read_limited, Result};
use super::{safe_name, spawn_managed, Status};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

const MODEL_REV: &str = "b44598166715a50d863973a8ecbbdbbb392f08d6";
const MODEL: &[(&str, u64, &str)] = &[
    (
        "transkun.onnx",
        53391226,
        "6d6960ecbce5c3d51051ebc1ebdeec4d3018ea6cfd360fb1ae96359aa7a075a3",
    ),
    (
        "transkun-heads.onnx",
        3422740,
        "f609f53fbb4df0a2165f941aff1d5a1c1063ba40aaa699365448dca5d9f3544d",
    ),
    (
        "freq2mels.f32",
        1876884,
        "449f2a5269cde41f6705cfde7157240ce7c8930f20b50909d57e633395bbf0f4",
    ),
    (
        "windows.f32",
        98304,
        "b059ebf1e5550a8186b120ddf3f068dd9075e72338051bcd0349c1f436ddb14f",
    ),
    (
        "symbols.i32",
        360,
        "cd2920adac71c7495a8fbf9586d04c2737a9440d280fdc4a619f636837b98fee",
    ),
    (
        "params.json",
        237,
        "4d52da9e78782329be6119a68fe4f0a2f98561d2874782e2bb17426620aed065",
    ),
    (
        "LICENSE",
        1066,
        "7662b6b4acfb7090612b946c1f427d8c7b591cda7d7a16139aed4eb66d20b066",
    ),
];
struct RuntimeArchive {
    release: &'static str,
    name: &'static str,
    bytes: u64,
    hash: &'static str,
}
fn archive(device: &str) -> Result<RuntimeArchive> {
    let (release, name, bytes, hash) = match (std::env::consts::OS, std::env::consts::ARCH, device)
    {
        ("windows", "x86_64", "cpu") => (
            "1.27.0",
            "onnxruntime-win-x64-1.27.0.zip",
            77086915,
            "c5c81710938e68079ff1a192b04897faabe4b43830d48f39f27ecd4e16138bfc",
        ),
        ("windows", "x86_64", "cuda") => (
            "1.27.0",
            "onnxruntime-win-x64-gpu_cuda12-1.27.0.zip",
            320611114,
            "5174869c00f2f8c2ece31fe431821ac38773296f57962fec49dbb14ad5faca97",
        ),
        ("linux", "x86_64", "cpu") => (
            "1.27.0",
            "onnxruntime-linux-x64-1.27.0.tgz",
            8831605,
            "547e40a48f1fe73e3f812d7c88a948612c23f896b91e4e2ee1e232d7b468246f",
        ),
        ("linux", "x86_64", "cuda") => (
            "1.27.0",
            "onnxruntime-linux-x64-gpu_cuda12-1.27.0.tgz",
            239349446,
            "3fed2d2f45f01f8bc1c1597a31afe29efd692c7ea4648d58e1844a8a0d0a48cb",
        ),
        ("macos", "aarch64", "cpu" | "mps") => (
            "1.27.0",
            "onnxruntime-osx-arm64-1.27.0.tgz",
            32485368,
            "545e81c58152353acb0d1e8bd6ce4b62f830c0961f5b3acfedc790ffd76e477a",
        ),
        ("macos", "x86_64", "cpu") => (
            "1.23.2",
            "onnxruntime-osx-x86_64-1.23.2.tgz",
            11676322,
            "d10359e16347b57d9959f7e80a225a5b4a66ed7d7e007274a15cae86836485a6",
        ),
        _ => return Err("This compute device is unavailable on this platform.".into()),
    };
    Ok(RuntimeArchive {
        release,
        name,
        bytes,
        hash,
    })
}
pub(super) fn variants() -> Vec<&'static str> {
    ["cpu", "cuda", "mps"]
        .into_iter()
        .filter(|d| archive(d).is_ok())
        .collect()
}
pub(super) fn cancelled(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err("Cancelled.".into())
    } else {
        Ok(())
    }
}
pub(super) fn client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(900))
        .user_agent("lazymidi native converter")
        .build()
        .map_err(msg)
}
fn wait_download<T>(
    cancel: &AtomicBool,
    request: impl std::future::Future<Output = Result<T>>,
) -> Result<T> {
    cancelled(cancel)?;
    tauri::async_runtime::block_on(async {
        tokio::select! {
            result=request=>result,
            _=async{while !cancel.load(Ordering::Acquire){tokio::time::sleep(Duration::from_millis(50)).await;}}=>Err("Cancelled.".into()),
        }
    })
}
pub(super) fn read_url(
    client: &reqwest::Client,
    url: &str,
    limit: usize,
    cancel: &AtomicBool,
) -> Result<Vec<u8>> {
    wait_download(cancel, async {
        let mut resp = client
            .get(url)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(msg)?;
        let mut data = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(msg)? {
            if chunk.len() > limit - data.len() {
                return Err("Download exceeds the size limit.".into());
            }
            data.extend_from_slice(&chunk);
        }
        Ok(data)
    })
}
pub(super) fn fetch(
    client: &reqwest::Client,
    url: &str,
    path: &Path,
    hash: &str,
    size: std::ops::RangeInclusive<u64>,
    cancel: &AtomicBool,
    status: &Mutex<Status>,
) -> Result<()> {
    if hash.len() != 64 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("Missing release checksum.".into());
    }
    wait_download(cancel, async {
        let mut resp = client
            .get(url)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(msg)?;
        let mut out =
            std::io::BufWriter::with_capacity(256 * 1024, fs::File::create(path).map_err(msg)?);
        let mut checksum = Sha256::new();
        let mut bytes = 0;
        let total = if size.start() == size.end() {
            *size.end()
        } else {
            resp.content_length().unwrap_or(0)
        };
        {
            let mut s = status.lock().unwrap_or_else(|e| e.into_inner());
            s.total = total;
            s.received = 0;
            s.phase = Some("downloading".into());
        }
        while let Some(chunk) = resp.chunk().await.map_err(msg)? {
            cancelled(cancel)?;
            bytes += chunk.len() as u64;
            if bytes > *size.end() {
                return Err("Download exceeds expected size.".into());
            }
            checksum.update(&chunk);
            out.write_all(&chunk).map_err(msg)?;
            status.lock().unwrap_or_else(|e| e.into_inner()).received = bytes;
        }
        if !size.contains(&bytes)
            || format!("{:x}", checksum.finalize()) != hash.to_ascii_lowercase()
        {
            return Err("Download checksum or size mismatch. Retry setup.".into());
        }
        out.flush().map_err(msg)?;
        out.get_ref().sync_all().map_err(msg)
    })
}
pub(super) fn run(command: &mut Command, cancel: &AtomicBool, timeout: Duration) -> Result<String> {
    cancelled(cancel)?;
    let stdout = tempfile::NamedTempFile::new().map_err(msg)?;
    let stderr = tempfile::NamedTempFile::new().map_err(msg)?;
    command
        .stdin(Stdio::null())
        .stdout(stdout.reopen().map_err(msg)?)
        .stderr(stderr.reopen().map_err(msg)?);
    let mut proc = spawn_managed(command)?;
    let start = Instant::now();
    loop {
        cancelled(cancel)?;
        if let Some(status) = proc.child.try_wait().map_err(msg)? {
            if status.success() {
                return tool_output(stdout.path());
            }
            let mut f = std::fs::File::open(stderr.path()).map_err(msg)?;
            use std::io::{Seek, SeekFrom};
            let len = f.metadata().map_err(msg)?.len();
            f.seek(SeekFrom::Start(len.saturating_sub(4096)))
                .map_err(msg)?;
            let mut bytes = Vec::new();
            f.read_to_end(&mut bytes).map_err(msg)?;
            let text = String::from_utf8_lossy(&bytes);
            return Err(if text.trim().is_empty() {
                format!("Tool exited with {status}")
            } else {
                text.trim().to_owned()
            });
        }
        if start.elapsed() > timeout {
            let name = Path::new(command.get_program())
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Converter tool");
            let step = match command.get_args().next().and_then(|a| a.to_str()) {
                Some("--transkun-probe") => "ONNX Runtime model check",
                Some("-tf") => "ONNX Runtime archive check",
                Some("--version") => "version check",
                _ => "conversion",
            };
            return Err(format!(
                "{name} {step} timed out after {} seconds. Retry this step.",
                timeout.as_secs()
            ));
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}
fn tool_output(path: &Path) -> Result<String> {
    Ok(String::from_utf8_lossy(&read_limited(path, 4 * 1024 * 1024)?).into_owned())
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Engine {
    pub folder: String,
    pub lib: String,
    pub model: String,
    pub version: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Tool {
    pub folder: String,
    pub file: String,
    pub version: String,
    pub channel: String,
}
fn receipt<T: DeserializeOwned>(base: &Path, name: &str) -> Option<T> {
    let path = base.join(format!("{name}.json"));
    if super::library::linked(&path).ok()? {
        return None;
    }
    serde_json::from_slice(&read_limited(&path, 64 * 1024).ok()?).ok()
}
fn select<T: Serialize>(base: &Path, key: &str, value: &T) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(base).map_err(msg)?;
    serde_json::to_writer(&mut tmp, value).map_err(msg)?;
    tmp.as_file().sync_all().map_err(msg)?;
    tmp.persist(base.join(format!("{key}.json"))).map_err(msg)?;
    Ok(())
}
fn publish_folder(staged: &Path, destination: &Path) -> Result<()> {
    if !destination.try_exists().map_err(msg)? {
        return fs::rename(staged, destination).map_err(msg);
    }
    if super::library::linked(destination)? || !destination.is_dir() {
        return Err("Invalid component directory.".into());
    }
    let backup = tempfile::tempdir_in(destination.parent().ok_or("Missing component directory.")?)
        .map_err(msg)?;
    let original = backup.path().join("previous");
    fs::rename(destination, &original).map_err(msg)?;
    if let Err(error) = fs::rename(staged, destination) {
        if let Err(restore) = fs::rename(&original, destination) {
            return Err(format!("Could not activate component ({error}) or restore its previous files ({restore}). Recovery folder: {}",backup.keep().display()));
        }
        return Err(msg(error));
    }
    Ok(())
}
pub(super) fn engine(base: &Path, device: &str) -> Option<(PathBuf, PathBuf, Engine)> {
    if !["cpu", "cuda", "mps"].contains(&device) {
        return None;
    }
    let r: Engine = receipt(base, &format!("engine-{device}"))?;
    if !safe_name(&r.folder) || !safe_name(&r.lib) || !safe_name(&r.model) {
        return None;
    }
    let dir = base.join(&r.folder);
    let lib = dir.join(&r.lib);
    let model = base.join(&r.model);
    (!super::library::linked(&dir).ok()?
        && !super::library::linked(&model).ok()?
        && !super::library::linked(&lib).ok()?
        && lib.is_file()
        && MODEL
            .iter()
            .take(6)
            .all(|(n, _, _)| model.join(n).is_file()))
    .then_some((lib, model, r))
}
pub(super) fn tool(base: &Path, key: &str) -> Option<(PathBuf, Tool)> {
    let r: Tool = receipt(base, key)?;
    if !safe_name(&r.folder) || !safe_name(&r.file) {
        return None;
    }
    let dir = base.join(&r.folder);
    let path = dir.join(&r.file);
    (!super::library::linked(&dir).ok()? && !super::library::linked(&path).ok()? && path.is_file())
        .then_some((path, r))
}
pub(super) fn js_runtime(base: &Path) -> Option<(String, PathBuf)> {
    tool(base, "deno")
        .map(|(path, _)| ("deno".into(), path))
        .or_else(system_js_runtime)
}
fn system_js_runtime() -> Option<(String, PathBuf)> {
    let system = std::env::var_os("PATH")?;
    for name in ["deno", "node", "quickjs", "bun"] {
        let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        if let Some(path) = std::env::split_paths(&system)
            .filter(|p| p.is_absolute())
            .map(|p| p.join(&file))
            .find(|p| p.is_file())
        {
            return Some((name.into(), path));
        }
    }
    None
}
pub(super) fn inventory(base: &Path) -> Value {
    let devices: Vec<_> = variants()
        .into_iter()
        .filter(|d| engine(base, d).is_some())
        .collect();
    let downloader =
        tool(base, "yt-dlp").map(|(_, t)| json!({"version":t.version,"channel":t.channel}));
    json!({"devices":devices,"downloader":downloader,"javascript":js_runtime(base).map(|(n,_)|n)})
}

#[derive(Debug, PartialEq, Eq)]
enum SetupStep<'a> {
    Model(&'a str),
    Downloader(&'static str),
    Deno,
}

enum Javascript {
    Missing,
    External,
    Managed,
}

fn link_setup_steps<'a>(
    device: &'a str,
    update_tools: bool,
    has_model: bool,
    channel: Option<&str>,
    javascript: Javascript,
) -> Vec<SetupStep<'a>> {
    let mut steps = Vec::new();
    if !update_tools && !has_model {
        steps.push(SetupStep::Model(device));
    }
    if update_tools || channel.is_none() {
        steps.push(SetupStep::Downloader(match channel {
            Some("nightly") => "nightly",
            _ => "stable",
        }));
    }
    if matches!(javascript, Javascript::Missing)
        || update_tools && matches!(javascript, Javascript::Managed)
    {
        steps.push(SetupStep::Deno);
    }
    steps
}

pub(super) fn install_components(
    base: &Path,
    variant: &str,
    device: Option<&str>,
    custom: Option<&Path>,
    cancel: &AtomicBool,
    status: &Mutex<Status>,
) -> Result<()> {
    cancelled(cancel)?;
    let steps = match variant {
        "cpu" | "cuda" | "mps" => vec![SetupStep::Model(variant)],
        "downloader-stable" => vec![SetupStep::Downloader("stable")],
        "downloader-nightly" => vec![SetupStep::Downloader("nightly")],
        "deno" => vec![SetupStep::Deno],
        "media-links" | "update-link-tools" => {
            let update_tools = variant == "update-link-tools";
            let has_model = !update_tools && variants().iter().any(|d| engine(base, d).is_some());
            let downloader = tool(base, "yt-dlp");
            let javascript = if tool(base, "deno").is_some() {
                Javascript::Managed
            } else if system_js_runtime().is_some() {
                Javascript::External
            } else {
                Javascript::Missing
            };
            link_setup_steps(
                device.unwrap_or("cpu"),
                update_tools,
                has_model,
                downloader.as_ref().map(|(_, tool)| tool.channel.as_str()),
                javascript,
            )
        }
        _ => return Err("Unknown converter component.".into()),
    };
    for step in steps {
        {
            let mut progress = status.lock().map_err(msg)?;
            cancelled(cancel)?;
            progress.component = Some(match step {
                SetupStep::Model(_) => "model",
                SetupStep::Downloader(_) => "downloader",
                SetupStep::Deno => "deno",
            });
            progress.phase = Some("preparing".into());
            progress.received = 0;
            progress.total = 0;
        }
        match step {
            SetupStep::Model(device) => install_engine(base, device, custom, cancel, status)?,
            SetupStep::Downloader(channel) => {
                install_tool(base, "yt-dlp", channel, cancel, status)?
            }
            SetupStep::Deno => install_tool(base, "deno", "stable", cancel, status)?,
        }
    }
    cancelled(cancel)
}

fn executable(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).map_err(msg)?;
    }
    let _ = path;
    Ok(())
}
pub(super) fn tar() -> PathBuf {
    if cfg!(windows) {
        return PathBuf::from(
            std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()),
        )
        .join("System32/tar.exe");
    }
    PathBuf::from("/usr/bin/tar")
}
pub(super) fn extract_member(
    archive: &Path,
    member: &str,
    dest: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    let stderr = tempfile::NamedTempFile::new().map_err(msg)?;
    let mut command =
        if cfg!(target_os = "linux") && archive.extension().is_some_and(|ext| ext == "zip") {
            let mut unzip = Command::new("/usr/bin/unzip");
            unzip.arg("-p").arg(archive).arg(member);
            unzip
        } else {
            let mut tar = Command::new(tar());
            tar.arg("-xOf").arg(archive).arg("--").arg(member);
            tar
        };
    command
        .stdin(Stdio::null())
        .stdout(fs::File::create(dest).map_err(msg)?)
        .stderr(stderr.reopen().map_err(msg)?);
    let mut proc = spawn_managed(&mut command)?;
    let deadline = Instant::now() + Duration::from_secs(180);
    loop {
        cancelled(cancel)?;
        if let Some(status) = proc.child.try_wait().map_err(msg)? {
            if status.success() {
                return Ok(());
            }
            return Err(format!(
                "Archive extraction failed: {}",
                tool_output(stderr.path())?
            ));
        }
        if Instant::now() > deadline {
            return Err("Archive extraction timed out.".into());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}
fn known_model(
    base: &Path,
    client: &reqwest::Client,
    cancel: &AtomicBool,
    status: &Mutex<Status>,
) -> Result<String> {
    let name = format!("transkun-{MODEL_REV}");
    let dest = base.join(&name);
    let valid = |file: &str, bytes: u64, hash: &str| -> Result<bool> {
        cancelled(cancel)?;
        let path = dest.join(file);
        if !path.is_file()
            || super::library::linked(&path)?
            || path.metadata().map_err(msg)?.len() != bytes
        {
            return Ok(false);
        }
        let mut digest = Sha256::new();
        std::io::copy(&mut fs::File::open(path).map_err(msg)?, &mut digest).map_err(msg)?;
        Ok(format!("{:x}", digest.finalize()) == hash)
    };
    if dest.is_dir() && !super::library::linked(&dest)? {
        let mut complete = true;
        for &(file, bytes, hash) in MODEL {
            if !valid(file, bytes, hash)? {
                complete = false;
                break;
            }
        }
        if complete {
            return Ok(name);
        }
    }
    let stage = tempfile::tempdir_in(base).map_err(msg)?;
    for &(file, bytes, hash) in MODEL {
        let url =
            format!("https://huggingface.co/TuesdayCrowd/transkun-onnx/resolve/{MODEL_REV}/{file}");
        fetch(
            client,
            &url,
            &stage.path().join(file),
            hash,
            bytes..=bytes,
            cancel,
            status,
        )?;
    }
    cancelled(cancel)?;
    publish_folder(stage.path(), &dest)?;
    Ok(name)
}
fn model_from_folder(base: &Path, folder: &Path, cancel: &AtomicBool) -> Result<tempfile::TempDir> {
    let stage = tempfile::Builder::new()
        .prefix("custom-")
        .tempdir_in(base)
        .map_err(msg)?;
    for &(name, _, _) in MODEL.iter().take(6) {
        cancelled(cancel)?;
        let src = folder.join(name);
        if !src.is_file()
            || super::library::linked(&src)?
            || src.metadata().map_err(msg)?.len() > 512 * 1024 * 1024
        {
            return Err(format!("Invalid model asset {name}."));
        }
        fs::copy(src, stage.path().join(name)).map_err(msg)?;
    }
    let license = folder.join("LICENSE");
    if license.is_file() && !super::library::linked(&license)? {
        fs::write(
            stage.path().join("LICENSE"),
            read_limited(&license, 1024 * 1024)?,
        )
        .map_err(msg)?;
    }
    Ok(stage)
}
pub(super) fn worker_command(
    base: &Path,
    flag: &str,
    lib: &Path,
    model: &Path,
    device: &str,
) -> Result<Command> {
    let executable = std::env::current_exe().map_err(msg)?;
    #[cfg(target_os = "macos")]
    let executable = if executable.ends_with("Contents/MacOS/lazymidi") {
        executable
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("Helpers/lazymidi-transcriber")
    } else {
        executable
    };
    let mut cmd = Command::new(executable);
    cmd.arg(flag).arg(lib).arg(model).arg(device);
    let variable = if cfg!(windows) {
        "PATH"
    } else if cfg!(target_os = "linux") {
        "LD_LIBRARY_PATH"
    } else {
        return Ok(cmd);
    };
    let mut dirs = vec![lib.parent().ok_or("Missing runtime directory.")?.to_owned()];
    if device == "cuda" {
        if let Some(cuda) = super::cuda::installed(base) {
            dirs.push(cuda);
        }
    }
    if let Some(existing) = std::env::var_os(variable) {
        dirs.extend(std::env::split_paths(&existing).filter(|p| p.is_absolute()));
    }
    cmd.env(variable, std::env::join_paths(dirs).map_err(msg)?);
    Ok(cmd)
}
fn probe(base: &Path, e: &Engine, device: &str, cancel: &AtomicBool) -> Result<()> {
    let mut cmd = worker_command(
        base,
        "--transkun-probe",
        &base.join(&e.folder).join(&e.lib),
        &base.join(&e.model),
        device,
    )?;
    run(&mut cmd, cancel, Duration::from_secs(360))?;
    Ok(())
}
pub(super) fn install_engine(
    base: &Path,
    device: &str,
    custom: Option<&Path>,
    cancel: &AtomicBool,
    status: &Mutex<Status>,
) -> Result<()> {
    let pack = archive(device)?;
    let client = client()?;
    let stage = tempfile::tempdir_in(base).map_err(msg)?;
    let folder = pack.name.trim_end_matches(".tgz").trim_end_matches(".zip");
    let lib = match std::env::consts::OS {
        "windows" => "onnxruntime.dll".into(),
        "macos" => format!("libonnxruntime.{}.dylib", pack.release),
        _ => format!("libonnxruntime.so.{}", pack.release),
    };
    let native_dir = base.join(folder);
    if !native_dir
        .join(&lib)
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() > 0)
        || !native_dir.join("LICENSE").is_file()
    {
        let url = format!(
            "https://github.com/microsoft/onnxruntime/releases/download/v{}/{}",
            pack.release, pack.name
        );
        let input = stage.path().join(pack.name);
        fetch(
            &client,
            &url,
            &input,
            pack.hash,
            pack.bytes..=pack.bytes,
            cancel,
            status,
        )?;
        let args = run(
            Command::new(tar()).arg("-tf").arg(&input),
            cancel,
            Duration::from_secs(60),
        )?;
        let dest = stage.path().join("runtime");
        fs::create_dir(&dest).map_err(msg)?;
        for item in args.lines() {
            let Some((dir, name)) = item.rsplit_once('/') else {
                continue;
            };
            if !safe_name(name) {
                continue;
            }
            let l = name.to_ascii_lowercase();
            let library = dir.ends_with("/lib")
                && (l.ends_with(".dll")
                    || l == lib
                    || l.starts_with("libonnxruntime_providers_") && l.ends_with(".so"));
            let notice = dir.trim_start_matches("./") == folder
                && ["license", "thirdpartynotices.txt", "privacystatement.md"]
                    .contains(&l.as_str());
            if library || notice {
                extract_member(&input, item, &dest.join(name), cancel)?;
            }
        }
        if !dest.join(&lib).is_file() {
            return Err("Native runtime archive contained no matching library.".into());
        }
        publish_folder(&dest, &native_dir)?;
    }
    let staged = custom
        .map(|path| model_from_folder(base, path, cancel))
        .transpose()?;
    let model = match &staged {
        Some(dir) => dir
            .path()
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("Invalid private model directory.")?
            .to_owned(),
        None => known_model(base, &client, cancel, status)?,
    };
    let selected = Engine {
        folder: folder.into(),
        lib,
        model,
        version: pack.release.into(),
    };
    let qualify = || {
        status.lock().unwrap_or_else(|e| e.into_inner()).phase = Some("checking".into());
        probe(base, &selected, device, cancel)
    };
    let mut result = qualify();
    if result.is_err()
        && device == "cuda"
        && super::cuda::installed(base).is_none()
        && !cancel.load(Ordering::Acquire)
    {
        result = super::cuda::ensure(base, cancel, status).and_then(|_| qualify());
    }
    result?;
    cancelled(cancel)?;
    let key = format!("engine-{device}");
    let old = receipt::<Engine>(base, &key);
    select(base, &key, &selected)?;
    if let Some(stage) = staged {
        let _ = stage.keep();
    }
    if let Some(old) = old.filter(|old| {
        old.model.starts_with("custom-") && safe_name(&old.model) && old.model != selected.model
    }) {
        let in_use = variants().iter().any(|d| {
            receipt::<Engine>(base, &format!("engine-{d}")).is_some_and(|r| r.model == old.model)
        });
        let folder = base.join(old.model);
        if !in_use && super::library::linked(&folder) == Ok(false) {
            // Only remove the assets copied by this installer.
            for &(file, _, _) in MODEL {
                let _ = fs::remove_file(folder.join(file));
            }
            let _ = fs::remove_dir(folder);
        }
    }
    Ok(())
}
fn release_hash<'a>(text: &'a str, asset: &str) -> Result<&'a str> {
    let matches =
        |path: &str| path.trim_start_matches('*').rsplit(['/', '\\']).next() == Some(asset);
    let valid = |digest: &&str| digest.len() == 64 && digest.bytes().all(|c| c.is_ascii_hexdigit());
    for line in text.lines() {
        let mut fields = line.split_whitespace();
        if let (Some(hash), Some(file)) = (fields.next(), fields.next()) {
            if matches(file) && valid(&hash) {
                return Ok(hash);
            }
        }
    }
    // Deno's Windows release uses the formatted output of PowerShell Get-FileHash.
    let property = |key: &str| {
        text.lines()
            .filter_map(|line| line.split_once(':'))
            .find_map(|(k, v)| (k.trim() == key).then(|| v.trim()))
    };
    if property("Algorithm") == Some("SHA256") && property("Path").is_some_and(matches) {
        if let Some(hash) = property("Hash").filter(valid) {
            return Ok(hash);
        }
    }
    Err("Official release checksum missing.".into())
}
pub(super) fn install_tool(
    base: &Path,
    key: &str,
    channel: &str,
    cancel: &AtomicBool,
    status: &Mutex<Status>,
) -> Result<()> {
    let (repo, asset, check, filename) = match key {
        "yt-dlp" => {
            let asset = match std::env::consts::OS {
                "windows" => "yt-dlp.exe",
                "linux" => "yt-dlp_linux",
                "macos" => "yt-dlp_macos",
                _ => return Err("Unsupported operating system.".into()),
            };
            let repo = match channel {
                "stable" => "yt-dlp/yt-dlp",
                "nightly" => "yt-dlp/yt-dlp-nightly-builds",
                _ => return Err("Invalid downloader channel.".into()),
            };
            (
                repo,
                asset.to_owned(),
                "SHA2-256SUMS".to_owned(),
                format!("yt-dlp{}", std::env::consts::EXE_SUFFIX),
            )
        }
        "deno" => {
            let arch = match (std::env::consts::OS, std::env::consts::ARCH) {
                ("windows", "x86_64") => "x86_64-pc-windows-msvc",
                ("linux", "x86_64") => "x86_64-unknown-linux-gnu",
                ("macos", "aarch64") => "aarch64-apple-darwin",
                ("macos", "x86_64") => "x86_64-apple-darwin",
                _ => return Err("Unsupported JavaScript runtime platform.".into()),
            };
            let file = format!("deno-{arch}.zip");
            (
                "denoland/deno",
                file.clone(),
                format!("{file}.sha256sum"),
                format!("deno{}", std::env::consts::EXE_SUFFIX),
            )
        }
        _ => return Err("Unknown converter component.".into()),
    };
    let client = client()?;
    let prefix = format!("https://github.com/{repo}/releases/latest/download");
    let hashes = String::from_utf8(read_url(
        &client,
        &format!("{prefix}/{check}"),
        512 * 1024,
        cancel,
    )?)
    .map_err(msg)?;
    let hash = release_hash(&hashes, &asset)?;
    let folder = format!(
        "{key}-{}",
        hash.get(..16).ok_or("Invalid release checksum.")?
    );
    if !safe_name(&folder) {
        return Err("Invalid component folder.".into());
    }
    let stage = tempfile::tempdir_in(base).map_err(msg)?;
    let destination = base.join(&folder);
    let previous = receipt::<Tool>(base, key);
    if !destination.join(&filename).is_file() {
        let output = stage.path().join(&filename);
        if key == "deno" {
            let zip = stage.path().join(&asset);
            fetch(
                &client,
                &format!("{prefix}/{asset}"),
                &zip,
                hash,
                1..=256 * 1024 * 1024,
                cancel,
                status,
            )?;
            extract_member(&zip, &filename, &output, cancel)?;
            fs::remove_file(zip).map_err(msg)?;
        } else {
            fetch(
                &client,
                &format!("{prefix}/{asset}"),
                &output,
                hash,
                1..=256 * 1024 * 1024,
                cancel,
                status,
            )?;
        }
        executable(&output)?;
    }
    let existing = destination.join(&filename);
    let executable = if existing.is_file() {
        existing.clone()
    } else {
        stage.path().join(&filename)
    };
    let version = run(
        Command::new(&executable).arg("--version"),
        cancel,
        Duration::from_secs(30),
    )?;
    let version = version
        .lines()
        .next()
        .filter(|v| !v.is_empty() && v.len() < 120)
        .ok_or("Invalid component version.")?
        .to_owned();
    cancelled(cancel)?;
    if !existing.is_file() {
        fs::create_dir_all(&destination).map_err(msg)?;
        fs::rename(stage.path().join(&filename), &existing).map_err(msg)?;
    }
    let new = Tool {
        folder,
        file: filename,
        version,
        channel: channel.into(),
    };
    select(base, key, &new)?;
    if let Some(old) = previous.filter(|old| {
        old.folder != new.folder
            && old.file == new.file
            && old
                .folder
                .strip_prefix(&format!("{key}-"))
                .is_some_and(|h| h.len() == 16 && h.bytes().all(|c| c.is_ascii_hexdigit()))
    }) {
        let dir = base.join(old.folder);
        if super::library::linked(&dir) == Ok(false) {
            let _ = fs::remove_file(dir.join(old.file));
            let _ = fs::remove_dir(dir);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn media_link_setup_reuses_components_and_updates_only_the_active_tools() {
        use Javascript::{External, Managed, Missing};
        use SetupStep::{Deno, Downloader, Model};

        assert_eq!(
            link_setup_steps("cuda", false, false, None, Missing),
            [Model("cuda"), Downloader("stable"), Deno]
        );
        // Any installed model, including a custom model on another device, is reusable.
        assert!(link_setup_steps("cpu", false, true, Some("nightly"), Managed).is_empty());
        assert_eq!(
            link_setup_steps("mps", false, true, None, External),
            [Downloader("stable")]
        );
        assert_eq!(
            link_setup_steps("cpu", false, true, Some("stable"), Missing),
            [Deno]
        );
        assert_eq!(
            link_setup_steps("cuda", true, false, Some("nightly"), Managed),
            [Downloader("nightly"), Deno]
        );
        assert_eq!(
            link_setup_steps("cpu", true, false, None, Missing),
            [Downloader("stable"), Deno]
        );
        assert_eq!(
            link_setup_steps("mps", true, true, Some("stable"), External),
            [Downloader("stable")]
        );
    }
    #[test]
    fn cancelling_a_stalled_transfer_releases_setup() {
        let cancel = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(10));
                cancel.store(true, Ordering::Release);
            });
            let result = wait_download(&cancel, async {
                tokio::time::sleep(Duration::from_secs(3)).await;
                Ok(())
            });
            assert_eq!(result.unwrap_err(), "Cancelled.");
        });
    }
    #[test]
    fn failed_cache_replacement_restores_previous_files() {
        let temp = tempfile::tempdir().unwrap();
        let old = temp.path().join("runtime");
        fs::create_dir(&old).unwrap();
        fs::write(old.join("LICENSE"), "previous").unwrap();
        assert!(publish_folder(&temp.path().join("missing"), &old).is_err());
        assert_eq!(fs::read_to_string(old.join("LICENSE")).unwrap(), "previous");
    }
    #[test]
    fn reads_official_checksum_formats_and_requires_the_named_asset() {
        let h = "a".repeat(64);
        let win = format!("Algorithm : SHA256\nHash : {h}\nPath : C:\\build\\deno.zip\n");
        let sums = format!("{h}  *dir/deno.zip\n");
        for file in [win, sums] {
            assert_eq!(release_hash(&file, "deno.zip").unwrap(), h);
            assert!(release_hash(&file, "other.zip").is_err());
        }
        assert!(release_hash("short  deno.zip", "deno.zip").is_err());
    }
    #[test]
    #[ignore = "Downloads and runs the current official tools in isolated storage"]
    fn install_and_update_official_tools() {
        let root = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(false);
        let status = Mutex::default();
        for (key, channel) in [
            ("yt-dlp", "stable"),
            ("yt-dlp", "nightly"),
            ("deno", "stable"),
        ] {
            install_tool(root.path(), key, channel, &cancel, &status).unwrap();
            let (_, installed) = tool(root.path(), key).unwrap();
            assert_eq!(installed.channel, channel);
            eprintln!("{key} {channel}: {}", installed.version);
        }
        assert_eq!(js_runtime(root.path()).unwrap().0, "deno");
    }
}

//! Private NVIDIA user-mode libraries for the CUDA 12 ONNX Runtime build.

use super::assets::{cancelled, client, fetch, run, tar};
use super::library::{linked, msg, Result};
use super::Status;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{atomic::AtomicBool, Mutex};
use std::time::Duration;

const FOLDER: &str = "nvidia-cuda-12.9.1-cudnn-9.10.2.21";

struct Package {
    component: &'static str,
    version: &'static str,
    bytes: u64,
    sha256: &'static str,
    libs: &'static [&'static str],
}

// Exact bytes and SHA-256 from NVIDIA's cuda/redist/redistrib_12.9.1.json and
// cudnn/redist/redistrib_9.10.2.json. cuDNN dynamically opens its component libraries.
const WINDOWS: &[Package] = &[
    Package {
        component: "cuda_cudart",
        version: "12.9.79",
        bytes: 3521238,
        sha256: "179e9c43b0735ffe67207b3da556eb5a0c50f3047961882b7657d3b822d34ef8",
        libs: &["cudart64_12.dll"],
    },
    Package {
        component: "libcublas",
        version: "12.9.1.4",
        bytes: 549755186,
        sha256: "d534d98b0b453a98914dbf3adf47d7e84b55037abf02f87466439e1dcef581ed",
        libs: &["cublas64_12.dll", "cublasLt64_12.dll"],
    },
    Package {
        component: "libcufft",
        version: "11.4.1.4",
        bytes: 198361265,
        sha256: "f26f80bb9abff3269c548e1559e8c2b4ba58ccb8acc6095bbc6404fc962d4b80",
        libs: &["cufft64_11.dll"],
    },
    Package {
        component: "cuda_nvrtc",
        version: "12.9.86",
        bytes: 314608748,
        sha256: "1aa0644fa53c8ca34cdc73db17bcc73530557bdd3f582c7bfdbd7916c8b48f65",
        libs: &["nvrtc64_120_0.dll", "nvrtc-builtins64_129.dll"],
    },
    Package {
        component: "libnvjitlink",
        version: "12.9.86",
        bytes: 265666466,
        sha256: "ee7175da9628d47ccc92dce6d28d57ca77633e79079a2aee90e2a645edcd1384",
        libs: &["nvJitLink_120_0.dll"],
    },
    Package {
        component: "cudnn",
        version: "9.10.2.21_cuda12",
        bytes: 683336095,
        sha256: "c1a4567d822ebda7373fa1f19255dff4942302de741f830160b6c7d1fb31af23",
        libs: &[
            "cudnn64_9.dll",
            "cudnn_graph64_9.dll",
            "cudnn_ops64_9.dll",
            "cudnn_cnn64_9.dll",
            "cudnn_adv64_9.dll",
            "cudnn_heuristic64_9.dll",
            "cudnn_engines_precompiled64_9.dll",
            "cudnn_engines_runtime_compiled64_9.dll",
        ],
    },
];

const LINUX: &[Package] = &[
    Package {
        component: "cuda_cudart",
        version: "12.9.79",
        bytes: 1514676,
        sha256: "1f6ad42d4f530b24bfa35894ccf6b7209d2354f59101fd62ec4a6192a184ce99",
        libs: &["libcudart.so.12"],
    },
    Package {
        component: "libcublas",
        version: "12.9.1.4",
        bytes: 933611504,
        sha256: "546addc4a9d82b8f23aa9ba9274b6bc0429a63008a31c759884ac24880796057",
        libs: &["libcublas.so.12", "libcublasLt.so.12"],
    },
    Package {
        component: "libcufft",
        version: "11.4.1.4",
        bytes: 470942192,
        sha256: "b0e65af59b0c2f6c8ed9f5552a9b375890855b7926ae2c0404d15dcf2565bda4",
        libs: &["libcufft.so.11"],
    },
    Package {
        component: "cuda_nvrtc",
        version: "12.9.86",
        bytes: 114231976,
        sha256: "82913658363892dbc0f2638b070476234476e06e084fed60db861cb7e161a6af",
        libs: &["libnvrtc.so.12", "libnvrtc-builtins.so.12.9"],
    },
    Package {
        component: "libnvjitlink",
        version: "12.9.86",
        bytes: 54021940,
        sha256: "392cac3144b52ba14900bc7259ea6405ae6da88a8c704eab9bbbcc9ba4824b07",
        libs: &["libnvJitLink.so.12"],
    },
    Package {
        component: "libcurand",
        version: "10.3.10.19",
        bytes: 89582256,
        sha256: "48281b4caadb1cf790d44ac76b23c77d06f474c0b1799814f314aafec9258ad6",
        libs: &["libcurand.so.10"],
    },
    Package {
        component: "cudnn",
        version: "9.10.2.21_cuda12",
        bytes: 1003149584,
        sha256: "d0defcbc4c6dad711ff4cb66d254036a300c9071b07c7b64199aacab534313c1",
        libs: &[
            "libcudnn.so.9",
            "libcudnn_graph.so.9",
            "libcudnn_ops.so.9",
            "libcudnn_cnn.so.9",
            "libcudnn_adv.so.9",
            "libcudnn_heuristic.so.9",
            "libcudnn_engines_precompiled.so.9",
            "libcudnn_engines_runtime_compiled.so.9",
        ],
    },
];

fn packages() -> Result<(&'static str, &'static [Package])> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Ok(("windows-x86_64", WINDOWS)),
        ("linux", "x86_64") => Ok(("linux-x86_64", LINUX)),
        _ => Err("NVIDIA setup requires 64-bit Windows or Linux.".into()),
    }
}

impl Package {
    fn stem(&self, platform: &str) -> String {
        format!("{}-{platform}-{}-archive", self.component, self.version)
    }
    fn url(&self, platform: &str) -> String {
        let group = if self.component == "cudnn" {
            "cudnn"
        } else {
            "cuda"
        };
        let ext = if platform == "windows-x86_64" {
            "zip"
        } else {
            "tar.xz"
        };
        format!(
            "https://developer.download.nvidia.com/compute/{group}/redist/{}/{platform}/{}.{ext}",
            self.component,
            self.stem(platform)
        )
    }
}

fn complete(folder: &Path, packages: &[Package]) -> bool {
    let Ok(root) = folder.canonicalize() else {
        return false;
    };
    if linked(folder).unwrap_or(true) {
        return false;
    }
    packages.iter().all(|p| {
        let license = root.join("licenses").join(format!("{}.txt", p.component));
        license.is_file()
            && p.libs.iter().all(|lib| {
                root.join(lib).canonicalize().is_ok_and(|path| {
                    path.parent() == Some(root.as_path())
                        && path.metadata().is_ok_and(|m| m.is_file() && m.len() > 0)
                })
            })
    })
}

pub(super) fn installed(base: &Path) -> Option<PathBuf> {
    let (_, packages) = packages().ok()?;
    let dest = base.join(FOLDER);
    complete(&dest, packages).then_some(dest)
}

fn extract(
    input: &Path,
    dest: &Path,
    pack: &Package,
    platform: &str,
    cancel: &AtomicBool,
) -> Result<()> {
    let stage = input.parent().ok_or("Missing NVIDIA staging directory.")?;
    let stem = pack.stem(platform);
    let windows = platform == "windows-x86_64";
    let libs = if windows { "bin" } else { "lib" };
    let mut cmd = Command::new(tar());
    cmd.arg("-xf").arg(input).arg("-C").arg(stage);
    if !windows {
        cmd.arg("--wildcards");
    }
    cmd.arg("--").arg(format!("{stem}/LICENSE"));
    for &lib in pack.libs {
        let name = if windows {
            lib.to_owned()
        } else {
            // Extract all of this SONAME's versioned aliases and their real library in one tar pass.
            let (base, _) = lib
                .split_once(".so")
                .ok_or("Invalid NVIDIA library name.")?;
            format!("{base}.so*")
        };
        cmd.arg(format!("{stem}/{libs}/{name}"));
    }
    run(&mut cmd, cancel, Duration::from_secs(600))?;
    let unpacked = stage.join(stem);
    fs::rename(
        unpacked.join("LICENSE"),
        dest.join("licenses")
            .join(format!("{}.txt", pack.component)),
    )
    .map_err(msg)?;
    let extracted = unpacked.join(libs).canonicalize().map_err(msg)?;
    // Linux SONAME aliases point to siblings. Moving the whole group keeps them valid.
    let entries: Vec<_> = fs::read_dir(&extracted)
        .map_err(msg)?
        .collect::<std::io::Result<_>>()
        .map_err(msg)?;
    for entry in &entries {
        let path = entry.path().canonicalize().map_err(msg)?;
        if path.parent() != Some(extracted.as_path()) || !path.is_file() {
            return Err("Invalid NVIDIA library in archive.".into());
        }
    }
    for entry in entries {
        fs::rename(entry.path(), dest.join(entry.file_name())).map_err(msg)?;
    }
    Ok(())
}

pub(super) fn ensure(base: &Path, cancel: &AtomicBool, status: &Mutex<Status>) -> Result<PathBuf> {
    cancelled(cancel)?;
    let (platform, packages) = packages()?;
    if let Some(folder) = installed(base) {
        return Ok(folder);
    }
    let client = client()?;
    let stage = tempfile::tempdir_in(base).map_err(msg)?;
    let payload = stage.path().join("libraries");
    fs::create_dir_all(payload.join("licenses")).map_err(msg)?;
    for pack in packages {
        let work = tempfile::tempdir_in(stage.path()).map_err(msg)?;
        let archive = work.path().join("archive");
        fetch(
            &client,
            &pack.url(platform),
            &archive,
            pack.sha256,
            pack.bytes..=pack.bytes,
            cancel,
            status,
        )?;
        status.lock().unwrap_or_else(|e| e.into_inner()).phase = Some("extracting".into());
        extract(&archive, &payload, pack, platform, cancel)?;
    }
    if !complete(&payload, packages) {
        return Err("NVIDIA runtime archive is incomplete.".into());
    }
    cancelled(cancel)?;
    let dest = base.join(FOLDER);
    if dest.exists() {
        if complete(&dest, packages) {
            return Ok(dest);
        }
        if linked(&dest)? {
            return Err("Invalid NVIDIA runtime directory.".into());
        }
        let previous = stage.path().join("previous");
        fs::rename(&dest, &previous).map_err(msg)?;
        if let Err(e) = fs::rename(&payload, &dest) {
            if let Err(restore) = fs::rename(&previous, &dest) {
                let recovery = stage.keep();
                return Err(format!("Could not activate NVIDIA runtime: {e}. Could not restore previous runtime: {restore}. Recovery files: {}", recovery.display()));
            }
            return Err(msg(e));
        }
    } else if let Err(e) = fs::rename(&payload, &dest) {
        if !complete(&dest, packages) {
            return Err(msg(e));
        }
    }
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_does_not_touch_an_existing_directory() {
        let base = tempfile::tempdir().unwrap();
        let previous = base.path().join("previous");
        fs::write(&previous, b"selected").unwrap();
        assert!(ensure(
            base.path(),
            &AtomicBool::new(true),
            &Mutex::new(Status::default())
        )
        .is_err());
        assert_eq!(fs::read(previous).unwrap(), b"selected");
        assert_eq!(base.path().read_dir().unwrap().count(), 1);
    }

    #[test]
    #[cfg(any(target_os = "linux", windows))]
    fn tar_extracts_the_required_libraries_and_licenses_only() {
        let (platform, packages) = packages().unwrap();
        let pack = &packages[0];
        let temp = tempfile::tempdir().unwrap();
        let prefix = pack.stem(platform);
        let source = temp.path().join("source");
        let members = source.join(&prefix);
        let binaries = members.join(if cfg!(windows) { "bin" } else { "lib" });
        fs::create_dir_all(&binaries).unwrap();
        fs::write(members.join("LICENSE"), "NVIDIA test license").unwrap();
        fs::write(binaries.join("unrelated.py"), b"unused").unwrap();
        let lib = pack.libs[0];
        #[cfg(windows)]
        fs::write(binaries.join(lib), b"test library").unwrap();
        #[cfg(target_os = "linux")]
        {
            let real = format!("{lib}.9.79");
            fs::write(binaries.join(&real), b"test library").unwrap();
            std::os::unix::fs::symlink(&real, binaries.join(lib)).unwrap();
        }
        let archive = temp.path().join("archive.tar");
        assert!(Command::new(tar())
            .arg("-cf")
            .arg(&archive)
            .arg("-C")
            .arg(source)
            .arg(&prefix)
            .status()
            .unwrap()
            .success());
        let destination = temp.path().join("libraries");
        fs::create_dir_all(destination.join("licenses")).unwrap();
        extract(
            &archive,
            &destination,
            pack,
            platform,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(complete(&destination, std::slice::from_ref(pack)));
        assert_eq!(fs::read(destination.join(lib)).unwrap(), b"test library");
        assert!(!destination.join("unrelated.py").exists());
    }

    #[test]
    fn pinned_archives_and_complete_cache() {
        for (platform, packages) in [("windows-x86_64", WINDOWS), ("linux-x86_64", LINUX)] {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path();
            fs::create_dir(root.join("licenses")).unwrap();
            for package in packages {
                assert_eq!(package.sha256.len(), 64);
                assert!(package.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
                assert!(
                    package.bytes > 0 && package.url(platform).contains(&package.stem(platform))
                );
                for lib in package.libs {
                    fs::write(root.join(lib), [1]).unwrap();
                }
                fs::write(
                    root.join("licenses")
                        .join(format!("{}.txt", package.component)),
                    "license",
                )
                .unwrap();
            }
            assert!(complete(root, packages));
            fs::remove_file(root.join(packages[0].libs[0])).unwrap();
            assert!(!complete(root, packages));
        }
    }
}

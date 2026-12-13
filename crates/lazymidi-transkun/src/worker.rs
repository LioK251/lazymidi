use serde_json::json;
use std::{
    fs,
    io::{BufRead, Write},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

pub fn child(args: Vec<std::ffi::OsString>, probe: bool) -> i32 {
    let result = (|| -> std::result::Result<(), String> {
        let [library, model, device] = args.as_slice() else {
            return Err("Expected library, model folder and compute device.".into());
        };
        let device = device.to_str().ok_or("Invalid compute device.")?;
        let device = if device == "mps" { "coreml" } else { device };
        let library = Path::new(library);
        if probe {
            return crate::probe(library, Path::new(model), device);
        }
        let mut transcriber = crate::Transcriber::new(library, Path::new(model), device)?;
        let mut stdout = std::io::stdout().lock();
        writeln!(stdout, "{}", json!({"ok":true})).map_err(|e| e.to_string())?;
        stdout.flush().map_err(|e| e.to_string())?;
        for line in std::io::stdin().lock().lines() {
            let [input, output]: [PathBuf; 2] =
                serde_json::from_str(&line.map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
            let result = transcriber
                .transcribe(&input, &AtomicBool::new(false))
                .and_then(|midi| fs::write(output, midi).map_err(|e| e.to_string()));
            let response = match result {
                Ok(()) => json!({"ok":true}),
                Err(error) => json!({"error":error}),
            };
            writeln!(stdout, "{response}").map_err(|e| e.to_string())?;
            stdout.flush().map_err(|e| e.to_string())?;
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

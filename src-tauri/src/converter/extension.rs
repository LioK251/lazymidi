use super::{
    library::{msg, Result},
    service::Native,
    worker,
};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    body::{Bytes, Incoming},
    header, Method, Request, Response, StatusCode,
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    convert::Infallible,
    net::TcpListener,
    sync::{atomic::Ordering, Arc, Weak},
    time::Duration,
};
use subtle::ConstantTimeEq;

type Reply = Response<Full<Bytes>>;
fn reply(code: u16, value: Value, origin: Option<&str>) -> Reply {
    let mut out = Response::builder()
        .status(code)
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(origin) = origin {
        out = out
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin)
            .header(header::VARY, "Origin")
            .header(
                header::ACCESS_CONTROL_ALLOW_HEADERS,
                "Content-Type, X-Lazymidi-Token, X-Lazymidi-Extension",
            )
            .header(header::ACCESS_CONTROL_ALLOW_METHODS, "GET, POST, OPTIONS");
    }
    out.body(Full::new(if code == 204 {
        Bytes::new()
    } else {
        Bytes::from(value.to_string())
    }))
    .unwrap()
}
fn ext_origin(origin: &str) -> bool {
    reqwest::Url::parse(origin).is_ok_and(|u| {
        matches!(u.scheme(), "chrome-extension" | "moz-extension")
            && u.host_str().is_some()
            && u.username().is_empty()
            && u.password().is_none()
            && u.port().is_none()
            && matches!(u.path(), "" | "/")
            && u.query().is_none()
            && u.fragment().is_none()
    })
}
pub(super) fn listen(
    service: Weak<Native>,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
    isolated: bool,
) -> Result<u16> {
    let ports = if isolated {
        vec![0]
    } else {
        (27653..=27660).chain([0]).collect()
    };
    let listener = ports
        .into_iter()
        .find_map(|p| TcpListener::bind(("127.0.0.1", p)).ok())
        .ok_or("Cannot start local extension listener.")?;
    let port = listener.local_addr().map_err(msg)?.port();
    listener.set_nonblocking(true).map_err(msg)?;
    let token = Arc::new(format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    ));
    tauri::async_runtime::spawn(async move {
        let Ok(socket) = tokio::net::TcpListener::from_std(listener) else {
            return;
        };
        let permits = Arc::new(tokio::sync::Semaphore::new(16));
        loop {
            tokio::select! {
                _=shutdown.changed()=>break,
                incoming=socket.accept()=>{
                    let Ok((stream,_))=incoming else{break};
                    let Ok(permit)=permits.clone().try_acquire_owned() else{continue};
                    let weak=service.clone();
                    let token=token.clone();
                    let mut close=shutdown.clone();
                    tauri::async_runtime::spawn(async move{
                        let _permit=permit;
                        let http=hyper::server::conn::http1::Builder::new();
                        let connection=http.serve_connection(hyper_util::rt::TokioIo::new(stream),hyper::service::service_fn(
                            move|req|handle(req,weak.clone(),token.clone(),port)));
                        tokio::select!{_=close.changed()=>{},_=tokio::time::timeout(Duration::from_secs(90),connection)=>{}}
                    });
                }
            }
        }
    });
    Ok(port)
}
async fn handle(
    request: Request<Incoming>,
    service: Weak<Native>,
    secret: Arc<String>,
    port: u16,
) -> std::result::Result<Reply, Infallible> {
    let bad =
        |code, error: &str, origin: Option<&str>| Ok(reply(code, json!({"error":error}), origin));
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    if host != format!("127.0.0.1:{port}") {
        return bad(403, "Invalid local host.", None);
    }
    let origin = match request.headers().get(header::ORIGIN) {
        Some(v) => match v.to_str() {
            Ok(s) if ext_origin(s) => Some(s.to_owned()),
            _ => return bad(401, "Untrusted origin.", None),
        },
        None => None,
    };
    let origin = origin.as_deref();
    let Some(service) = service
        .upgrade()
        .filter(|s| !s.closed.load(Ordering::Acquire))
    else {
        return bad(503, "Converter is stopped.", origin);
    };
    let method = request.method().clone();
    let path = request.uri().path().to_owned();
    if method == Method::OPTIONS && origin.is_some() {
        return Ok(reply(204, Value::Null, origin));
    }
    if path == "/api/extension-connect" {
        if method != Method::GET {
            return bad(405, "Method not allowed.", origin);
        }
        if request
            .headers()
            .get("X-Lazymidi-Extension")
            .is_none_or(|s| s != "1")
        {
            return bad(401, "Extension header required.", origin);
        }
        return Ok(reply(
            200,
            json!({"application":"lazymidi-converter","protocol":1,"token":&*secret}),
            origin,
        ));
    }
    if !request
        .headers()
        .get("X-Lazymidi-Token")
        .is_some_and(|v| bool::from(v.as_bytes().ct_eq(secret.as_bytes())))
    {
        return bad(401, "Invalid extension token.", origin);
    }
    if method == Method::GET && path == "/api/extension-health" {
        return Ok(reply(200, json!({"status":"ok"}), origin));
    }
    let status_id = path
        .strip_prefix("/api/status/")
        .filter(|_| method == Method::GET);
    let stop_id = path
        .strip_prefix("/api/stop/")
        .filter(|_| method == Method::POST);
    if let Some(id) = status_id.or(stop_id) {
        return match service.job(id, stop_id.is_some(), true) {
            Ok(v) => Ok(reply(200, v, origin)),
            Err(e) => bad(403, &e, origin),
        };
    }
    if method != Method::POST || !["/api/convert", "/api/import-midi"].contains(&path.as_str()) {
        return bad(403, "Extension operation not allowed.", origin);
    }
    let importing = path == "/api/import-midi";
    let max = if importing {
        20 * 1024 * 1024 + 64 * 1024
    } else {
        16 * 1024
    };
    let mime = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let Ok(body) = Limited::new(request.into_body(), max).collect().await else {
        return bad(413, "Request too large.", origin);
    };
    let data = body.to_bytes();
    let result = tauri::async_runtime::spawn_blocking(move || {
        if importing {
            let form = multipart(&data, &mime)?;
            service.extension_midi(form.bytes, &form.filename, &form.fields)
        } else {
            if mime.split(';').next() != Some("application/json") {
                return Err("Expected JSON.".into());
            }
            let v: Value = serde_json::from_slice(&data).map_err(msg)?;
            service.submit(
                worker::link(v["media_url"].as_str().ok_or("Missing media URL.")?)?,
                None,
                true,
            )
        }
    })
    .await
    .map_err(msg)
    .and_then(|r| r);
    match result {
        Ok(v) => Ok(reply(if importing { 200 } else { 202 }, v, origin)),
        Err(e) => bad(
            if e.contains("queue is full") {
                429
            } else if e.contains("setup is in progress") {
                409
            } else {
                StatusCode::BAD_REQUEST.as_u16()
            },
            &e,
            origin,
        ),
    }
}
struct Form<'a> {
    bytes: &'a [u8],
    filename: String,
    fields: HashMap<String, String>,
}
fn param<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    line.split(';')
        .skip(1)
        .filter_map(|s| s.trim().split_once('='))
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.trim().trim_matches('"'))
}
fn multipart<'a>(body: &'a [u8], content_type: &str) -> Result<Form<'a>> {
    if !content_type
        .split(';')
        .next()
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("multipart/form-data"))
    {
        return Err("Expected multipart upload.".into());
    }
    let boundary = param(content_type, "boundary")
        .filter(|s| !s.is_empty() && s.len() <= 70 && s.bytes().all(|b| (33..=126).contains(&b)))
        .ok_or("Invalid multipart boundary.")?;
    let delimiter = format!("\r\n--{boundary}");
    let mut buffer = body
        .strip_prefix(format!("--{boundary}").as_bytes())
        .ok_or("Invalid multipart upload.")?;
    let mut fields = HashMap::new();
    let mut file = None;
    for _ in 0..12 {
        if buffer
            .strip_prefix(b"--")
            .is_some_and(|end| end.is_empty() || end == b"\r\n")
        {
            let (bytes, filename) = file.ok_or("No MIDI file provided.")?;
            return Ok(Form {
                bytes,
                filename,
                fields,
            });
        }
        buffer = buffer
            .strip_prefix(b"\r\n")
            .ok_or("Malformed multipart delimiter.")?;
        let header_end = memchr::memmem::find(&buffer[..buffer.len().min(8192)], b"\r\n\r\n")
            .ok_or("Invalid form headers.")?;
        let headers = std::str::from_utf8(&buffer[..header_end]).map_err(msg)?;
        let disposition = headers
            .lines()
            .filter_map(|s| s.split_once(':'))
            .find(|(h, _)| h.eq_ignore_ascii_case("content-disposition"))
            .map(|(_, v)| v.trim())
            .ok_or("Missing form disposition.")?;
        if !disposition
            .split(';')
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case("form-data"))
        {
            return Err("Invalid form disposition.".into());
        }
        let key = param(disposition, "name").ok_or("Missing form field name.")?;
        buffer = &buffer[header_end + 4..];
        let finder = memchr::memmem::Finder::new(delimiter.as_bytes());
        let end = finder
            .find_iter(buffer)
            .find(|index| {
                let suffix = &buffer[index + delimiter.len()..];
                suffix.starts_with(b"--") || suffix.starts_with(b"\r\n")
            })
            .ok_or("Unterminated form field.")?;
        let content = &buffer[..end];
        if key == "file" {
            if file.is_some() || content.len() > 20 * 1024 * 1024 {
                return Err("Expected one MIDI file under 20 MiB.".into());
            }
            file = Some((
                content,
                param(disposition, "filename")
                    .unwrap_or("score.mid")
                    .to_owned(),
            ));
        } else {
            if content.len() > 8192 {
                return Err("Form field is too large.".into());
            }
            fields.insert(
                key.to_owned(),
                std::str::from_utf8(content).map_err(msg)?.to_owned(),
            );
        }
        buffer = &buffer[end + delimiter.len()..];
    }
    Err("Too many form fields.".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browser_form_preserves_binary_bytes_and_rejects_partial_uploads() {
        let data=b"--sample\r\nContent-Disposition: form-data; name=\"file\"; filename=\"music.mid\"\r\nContent-Type: audio/midi\r\n\r\nMThd\0\xff\r\n--sampleX\r\n--sample\r\nContent-Disposition: form-data; name=\"title\"\r\n\r\nPiano\r\n--sample--\r\n";
        let form = multipart(data, "multipart/form-data; boundary=\"sample\"").unwrap();
        assert_eq!(form.bytes, b"MThd\0\xff\r\n--sampleX");
        assert_eq!(form.fields["title"], "Piano");
        assert!(multipart(
            &data[..data.len() - 7],
            "multipart/form-data; boundary=sample"
        )
        .is_err());
        assert!(ext_origin("chrome-extension://test"));
        assert!(!ext_origin("https://example.org"));
    }
}

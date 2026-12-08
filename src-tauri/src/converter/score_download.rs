use super::{
    assets,
    library::{msg, now, Result},
    worker::Conversion,
};
use reqwest::Url;
use serde_json::json;
use std::{
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

fn allowed(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.host_str().is_some_and(|host| {
            host == "musescore.com"
                || host.ends_with(".musescore.com")
                || host == "musescore-public.s3.amazonaws.com"
                || host == "s3.ultimate-guitar.com" && url.path().starts_with("/musescore/")
        })
}
fn get(client: &reqwest::Client, url: &Url, limit: usize, cancel: &AtomicBool) -> Result<Vec<u8>> {
    if !allowed(url) {
        return Err("Unsupported score download host.".into());
    }
    assets::read_url(client, url.as_str(), limit, cancel)
}
fn midi_link(page: &str, base: &Url) -> Result<(Url, String)> {
    let doc = dom_query::Document::from(page);
    let title = doc
        .select("meta[property='og:title']")
        .attr("content")
        .map(|t| t.to_string())
        .unwrap_or_else(|| doc.select("title").text().to_string());
    for link in doc
        .select("a[href], link[href], audio[src], source[src]")
        .iter()
    {
        let Some(href) = link.attr("href").or_else(|| link.attr("src")) else {
            continue;
        };
        let Ok(url) = base.join(&href) else { continue };
        let midi_name = |s: &str| {
            [".mid", ".midi"]
                .iter()
                .any(|ext| s.to_ascii_lowercase().ends_with(ext))
        };
        let midi = link.attr("type").is_some_and(|v| {
            v.eq_ignore_ascii_case("audio/midi") || v.eq_ignore_ascii_case("audio/x-midi")
        }) || link.attr("download").is_some_and(|v| midi_name(&v))
            || midi_name(url.path());
        if midi && allowed(&url) {
            return Ok((url, title));
        }
    }
    Err("This score has no public MIDI download on the page. Open the score in your browser and use the LazyMIDI extension to import its MIDI.".into())
}
pub(super) fn fetch(url: &Url, cancel: &AtomicBool) -> Result<Conversion> {
    let start = Instant::now();
    let client = reqwest::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() < 4 && allowed(attempt.url()) {
                attempt.follow()
            } else {
                attempt.error("Unsupported score redirect.")
            }
        }))
        .build()
        .map_err(msg)?;
    let mut page_url = url.clone();
    if page_url.scheme() == "http" {
        page_url
            .set_scheme("https")
            .map_err(|_| "Invalid score URL.")?;
    }
    let page = get(&client, &page_url, 4 * 1024 * 1024, cancel).map_err(|e|
        format!("Could not open this score page. Open it in your browser to import a downloadable MIDI with the LazyMIDI extension. {e}"))?;
    let (source, title) = midi_link(&String::from_utf8_lossy(&page), &page_url)?;
    let midi = get(&client, &source, 20 * 1024 * 1024, cancel)?;
    lazymidi_core::smf::Smf::parse(&midi)?;
    let stem = if title.trim().is_empty() {
        "MuseScore".into()
    } else {
        title
    };
    Ok(Conversion {
        record: json!({"musescore_url":url.as_str(),"library":"MuseScore","type":"musescore",
        "video_title":stem,"thumbnail_url":"","timestamp":now(),"conversion_time":start.elapsed().as_secs_f64()}),
        midi,
        stem,
        artwork: None,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_published_midi_links_on_score_hosts_are_used() {
        let base = Url::parse("https://musescore.com/user/123/scores/456").unwrap();
        let html="<title>Piano &amp; flute</title><a href='https://outside.invalid/song.mid'>bad</a><a href='/exports/song.mid?a=1&amp;b=2'>MIDI</a>";
        let (url, title) = midi_link(html, &base).unwrap();
        assert_eq!(title, "Piano & flute");
        assert_eq!(
            url.as_str(),
            "https://musescore.com/exports/song.mid?a=1&b=2"
        );
        assert_eq!(
            midi_link(
                "<a href='/export/123' download='piano.mid'>Score</a>",
                &base
            )
            .unwrap()
            .0
            .path(),
            "/export/123"
        );
    }
}

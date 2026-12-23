use serde::Serialize;

use crate::constants::{SEARCH_RESULTS_LIMIT, YOUTUBE_ACCEPT_LANGUAGE, YOUTUBE_USER_AGENT};

pub(crate) fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

pub(crate) fn slug_encode(s: &str) -> String {
    let cleaned: String = s
        .trim()
        .trim_start_matches('@')
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(|c| c.to_lowercase())
        .collect();
    url_encode(&cleaned)
}

pub(crate) fn build_search_url(tpl: &str, query: &str) -> String {
    tpl.replace("{q}", &url_encode(query))
        .replace("{slug}", &slug_encode(query))
}

#[derive(Serialize)]
pub(crate) struct SearchResultItem {
    pub(crate) title: String,
    pub(crate) channel: String,
    pub(crate) duration: String,
    pub(crate) thumbnail: String,
    pub(crate) url: String,
}

pub(crate) async fn fetch_youtube_results(
    client: &reqwest::Client,
    query: &str,
) -> Result<Vec<SearchResultItem>, String> {
    let url = format!(
        "https://www.youtube.com/results?search_query={}&sp=CAI%3D&hl=es&gl=ES",
        url_encode(query)
    );
    let html = client
        .get(&url)
        .header(reqwest::header::USER_AGENT, YOUTUBE_USER_AGENT)
        .header(reqwest::header::ACCEPT_LANGUAGE, YOUTUBE_ACCEPT_LANGUAGE)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;

    let marker = "var ytInitialData = ";
    let start = html
        .find(marker)
        .map(|i| i + marker.len())
        .or_else(|| {
            html.find("ytInitialData = ")
                .map(|i| i + "ytInitialData = ".len())
        })
        .ok_or_else(|| "No se pudo leer la respuesta de YouTube.".to_string())?;
    let rest = &html[start..];
    let end = rest
        .find(";</script>")
        .ok_or_else(|| "Formato inesperado en YouTube.".to_string())?;
    let data: serde_json::Value = serde_json::from_str(&rest[..end]).map_err(|e| e.to_string())?;

    let mut results = Vec::new();
    let sections = data
        .pointer(
            "/contents/twoColumnSearchResultsRenderer/primaryContents/sectionListRenderer/contents",
        )
        .and_then(|v| v.as_array());
    let Some(sections) = sections else {
        return Ok(results);
    };

    for section in sections {
        let Some(items) = section
            .pointer("/itemSectionRenderer/contents")
            .and_then(|v| v.as_array())
        else {
            continue;
        };
        for item in items {
            let Some(vr) = item.get("videoRenderer") else {
                continue;
            };
            let Some(vid) = vr.get("videoId").and_then(|v| v.as_str()) else {
                continue;
            };
            let title = vr
                .pointer("/title/runs/0/text")
                .and_then(|v| v.as_str())
                .unwrap_or("Sin título")
                .to_string();
            let channel = vr
                .pointer("/ownerText/runs/0/text")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let duration = vr
                .pointer("/lengthText/simpleText")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let thumbnail = vr
                .pointer("/thumbnail/thumbnails")
                .and_then(|v| v.as_array())
                .and_then(|arr| arr.last())
                .and_then(|t| t.get("url"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            // Never let an http:// thumbnail poison an HTTPS page (mixed content).
            let thumbnail = thumbnail
                .strip_prefix("http://")
                .map(|rest| format!("https://{rest}"))
                .or_else(|| thumbnail.strip_prefix("//").map(|rest| format!("https://{rest}")))
                .unwrap_or(thumbnail);
            results.push(SearchResultItem {
                title,
                channel,
                duration,
                thumbnail,
                url: format!("https://www.youtube.com/watch?v={vid}"),
            });
            if results.len() >= SEARCH_RESULTS_LIMIT {
                return Ok(results);
            }
        }
    }
    Ok(results)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_encode_escapes_reserved_and_keeps_unreserved() {
        assert_eq!(url_encode("hola mundo"), "hola+mundo");
        assert_eq!(url_encode("a-b_c.d~e09"), "a-b_c.d~e09");
        assert_eq!(url_encode("a&b=c"), "a%26b%3Dc");
        assert_eq!(url_encode("á"), "%C3%A1");
    }

    #[test]
    fn slug_encode_strips_at_sign_spaces_and_lowercases() {
        assert_eq!(slug_encode(" @Mi Canal "), "micanal");
        assert_eq!(slug_encode("MrBeast"), "mrbeast");
    }

    #[test]
    fn build_search_url_replaces_q_and_slug() {
        assert_eq!(
            build_search_url("https://example.com/s?q={q}", "hola mundo"),
            "https://example.com/s?q=hola+mundo"
        );
        assert_eq!(
            build_search_url("https://example.com/@{slug}", "@Mr Beast"),
            "https://example.com/@mrbeast"
        );
    }
}

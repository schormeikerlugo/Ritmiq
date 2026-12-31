//! YouTube Music catalogue metadata only. This client never receives Ritmiq credentials.
use super::{search_index::clean, store::Result, sync::valid_video};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{io::Read, time::Duration};

const SONGS: &str = "EgWKAQIIAWoKEAkQBRAKEAMQBA%3D%3D";
const FAILED: &str = "No se pudo consultar el catálogo de YouTube Music.";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Release {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub year: String,
    pub single: bool,
    #[serde(default)]
    pub cover: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct Artist {
    pub id: String,
    pub name: String,
    pub albums: Vec<Release>,
    #[serde(default)]
    pub portrait: Option<String>,
    #[serde(default)]
    pub top: Vec<String>,
}

#[derive(Default)]
pub(super) struct Page {
    pub items: Vec<Value>,
    pub next: Option<String>,
}

fn text(v: &Value) -> String {
    v["simpleText"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| {
            v["runs"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|r| r["text"].as_str())
                .collect()
        })
}
fn time(s: &str) -> Option<u64> {
    let fields = s.trim().split(':').collect::<Vec<_>>();
    if !(2..=3).contains(&fields.len()) {
        return None;
    }
    let mut total = 0;
    for (i, p) in fields.iter().enumerate() {
        if p.is_empty() || p.len() > 3 || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let n = p.parse::<u64>().ok()?;
        if i > 0 && (p.len() != 2 || n >= 60) {
            return None;
        }
        total = total * 60 + n;
    }
    (1..=86400).contains(&total).then_some(total)
}
fn browse_id(id: &str) -> bool {
    (10..=160).contains(&id.len())
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}
fn song(v: &Value, default_artist: &str, release: Option<&Release>) -> Option<Value> {
    let cols = v["flexColumns"].as_array()?;
    let first = &cols.first()?["musicResponsiveListItemFlexColumnRenderer"]["text"];
    let watch = &first["runs"][0]["navigationEndpoint"]["watchEndpoint"];
    let id = v["playlistItemData"]["videoId"]
        .as_str()
        .or_else(|| watch["videoId"].as_str())?;
    let kind =
        watch["watchEndpointMusicSupportedConfigs"]["watchEndpointMusicConfig"]["musicVideoType"]
            .as_str();
    let album_video = release.is_some() && kind == Some("MUSIC_VIDEO_TYPE_OMV");
    if !valid_video(id) || !album_video && kind.is_some_and(|s| s != "MUSIC_VIDEO_TYPE_ATV") {
        return None;
    }
    let title = text(first);
    if title.is_empty() {
        return None;
    }
    let mut artist = String::new();
    let mut artist_id = None;
    let mut album = release.map(|r| r.title.clone()).unwrap_or_default();
    let mut album_id = release.map(|r| r.id.as_str());
    let mut duration = None;
    for col in cols.iter().skip(1) {
        let c = &col["musicResponsiveListItemFlexColumnRenderer"]["text"];
        for r in c["runs"].as_array().into_iter().flatten() {
            let Some(name) = r["text"].as_str() else {
                continue;
            };
            duration = duration.or_else(|| time(name));
            let Some(browse) = r["navigationEndpoint"]["browseEndpoint"]["browseId"]
                .as_str()
                .filter(|s| browse_id(s))
            else {
                continue;
            };
            if browse.starts_with("UC") && artist.is_empty() {
                artist = name.into();
                artist_id = Some(browse);
            }
            if browse.starts_with("MPRE") && release.is_none() {
                album = name.into();
                album_id = Some(browse);
            }
        }
    }
    if artist.is_empty() {
        artist = if default_artist.is_empty() {
            cols.get(1)?["musicResponsiveListItemFlexColumnRenderer"]["text"]["runs"][0]["text"]
                .as_str()?
                .trim()
                .into()
        } else {
            default_artist.into()
        };
    }
    for col in v["fixedColumns"].as_array().into_iter().flatten() {
        duration = duration.or_else(|| {
            time(&text(
                &col["musicResponsiveListItemFixedColumnRenderer"]["text"],
            ))
        });
    }
    if artist.trim().is_empty() {
        return None;
    }
    Some(
        json!({"id":id,"title":title,"uploader":artist,"duration":duration,"musicTrack":!album_video,
        "rawTitle":if album_video{"Official Music Video"}else{""},"artistId":artist_id,"album":album,"albumId":album_id,
        "albumCover":release.and_then(|a|a.cover.clone()).or_else(||thumbnail(&v["thumbnail"]))}),
    )
}
fn shelf(v: &Value, artist: &str, release: Option<&Release>) -> Page {
    let rows = v["contents"].as_array().into_iter().flatten();
    let items = rows
        .clone()
        .filter_map(|it| song(&it["musicResponsiveListItemRenderer"], artist, release))
        .take(200)
        .collect();
    let next = v["continuations"][0]["nextContinuationData"]["continuation"]
        .as_str()
        .or_else(|| {
            rows.filter_map(|it| {
                it.pointer(
                    "/continuationItemRenderer/continuationEndpoint/continuationCommand/token",
                )?
                .as_str()
            })
            .next()
        })
        .filter(|s| !s.is_empty() && s.len() <= 8192)
        .map(str::to_owned);
    Page { items, next }
}

fn request(
    client: &Client,
    path: &'static str,
    mut data: Value,
    token: Option<&str>,
) -> Result<Value> {
    let url = format!("https://music.youtube.com/youtubei/v1/{path}");
    data["context"] = json!({"client":{"clientName":"WEB_REMIX","clientVersion":"1.20240101.00.00","hl":"en","gl":"US"}});
    let mut req = client.post(url);
    if let Some(t) = token {
        if t.is_empty() || t.len() > 8192 {
            return Err(FAILED.into());
        }
        req = req.query(&[("ctoken", t), ("continuation", t)]);
    }
    let r = req
        .query(&[("prettyPrint", "false")])
        .header("Accept-Encoding", "gzip")
        .json(&data)
        .timeout(Duration::from_secs(6))
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| {
            if e.is_timeout() {
                "Tiempo de espera agotado al consultar YouTube Music."
            } else {
                FAILED
            }
        })?;
    let gzip = r
        .headers()
        .get("content-encoding")
        .is_some_and(|v| v == "gzip");
    let mut buffer = Vec::new();
    const LIMIT: u64 = 4 * 1024 * 1024;
    let body = std::io::BufReader::new(r.take(LIMIT + 1));
    if gzip {
        flate2::read::GzDecoder::new(body)
            .take(LIMIT + 1)
            .read_to_end(&mut buffer)
    } else {
        body.take(LIMIT + 1).read_to_end(&mut buffer)
    }
    .map_err(|_| "No se pudo leer la respuesta de YouTube Music.")?;
    if buffer.len() > LIMIT as usize {
        return Err(FAILED.into());
    }
    serde_json::from_slice(&buffer).map_err(|_| "Formato de catálogo no reconocido.".into())
}

pub fn search(client: &Client, query: &str, next: Option<&str>) -> Result<Page> {
    let data = request(
        client,
        "search",
        json!({"query":query,"params":SONGS}),
        next,
    )?;
    let view=if next.is_some(){
        data.pointer("/continuationContents/musicShelfContinuation")
    }else{
        data.pointer("/contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
            .and_then(Value::as_array).and_then(|rows|rows.iter().find_map(|r|r.get("musicShelfRenderer")))
    }.ok_or(FAILED)?;
    Ok(shelf(view, "", None))
}

pub fn exact_artist(query: &str, items: &[Value]) -> Option<(String, String)> {
    let q = clean(query);
    let mut matches = std::collections::BTreeMap::new();
    for song in items {
        let Some(id) = song["artistId"]
            .as_str()
            .filter(|s| s.starts_with("UC") && browse_id(s))
        else {
            continue;
        };
        let Some(artist) = song["uploader"].as_str().filter(|s| clean(s) == q) else {
            continue;
        };
        *matches.entry((id, artist)).or_insert(0usize) += 1;
    }
    matches
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .map(|((id, name), _)| (id.into(), name.into()))
}

fn thumbnail(v: &Value) -> Option<String> {
    v.pointer("/musicThumbnailRenderer/thumbnail/thumbnails")?
        .as_array()?
        .iter()
        .rev()
        .filter_map(|i| i["url"].as_str())
        .find(|s| valid_art(s))
        .map(str::to_owned)
}
pub fn valid_art(raw: &str) -> bool {
    reqwest::Url::parse(raw).is_ok_and(|url| {
        url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.port().is_none()
            && url.fragment().is_none()
            && matches!(
                url.host_str(),
                Some(
                    "yt3.googleusercontent.com"
                        | "lh3.googleusercontent.com"
                        | "yt3.ggpht.com"
                        | "i.ytimg.com"
                )
            )
    })
}

fn browse(client: &Client, id: &str) -> Result<Value> {
    if !browse_id(id) {
        return Err(FAILED.into());
    }
    request(client, "browse", json!({"browseId":id}), None)
}

fn tracklist(data: &Value, artist: &str, release: Option<&Release>) -> Vec<Value> {
    let rows=data.pointer("/contents/twoColumnBrowseResultsRenderer/secondaryContents/sectionListRenderer/contents")
        .or_else(||data.pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents"));
    rows.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|section| {
            section
                .get("musicShelfRenderer")
                .or_else(|| section.get("musicPlaylistShelfRenderer"))
        })
        .flat_map(|v| shelf(v, artist, release).items)
        .take(200)
        .collect()
}

pub fn discography(client: &Client, mut artist: Artist) -> Result<(Artist, Vec<Value>)> {
    if !artist.id.starts_with("UC") {
        return Err(FAILED.into());
    }
    let data = browse(client, &artist.id)?;
    let header = &data["header"]["musicImmersiveHeaderRenderer"];
    let name = text(&header["title"]);
    if !name.is_empty() && clean(&name) != clean(&artist.name) {
        return Err(FAILED.into());
    }
    artist.portrait = thumbnail(&header["thumbnail"]);
    let sections=data.pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")
        .and_then(Value::as_array).ok_or(FAILED)?;
    let mut tracks = vec![];
    for section in sections {
        if let Some(top) = section.get("musicShelfRenderer")
            && text(&top["title"]) == "Top songs"
        {
            tracks = shelf(top, &artist.name, None).items;
            if let Some(id) = top
                .pointer("/bottomEndpoint/browseEndpoint/browseId")
                .and_then(Value::as_str)
                && id.starts_with("VL")
                && let Ok(all) = browse(client, id)
            {
                let full = tracklist(&all, &artist.name, None);
                if !full.is_empty() {
                    tracks = full;
                }
            }
        }
        let Some(carousel) = section.get("musicCarouselShelfRenderer") else {
            continue;
        };
        let label = text(&carousel["header"]["musicCarouselShelfBasicHeaderRenderer"]["title"]);
        let single = match label.as_str() {
            "Albums" => false,
            "Singles & EPs" | "Singles" => true,
            _ => continue,
        };
        for item in carousel["contents"].as_array().into_iter().flatten() {
            let card = &item["musicTwoRowItemRenderer"];
            let Some(id) = card
                .pointer("/navigationEndpoint/browseEndpoint/browseId")
                .and_then(Value::as_str)
                .filter(|s| s.starts_with("MPRE") && browse_id(s))
            else {
                continue;
            };
            let title = text(&card["title"]);
            if title.is_empty() || artist.albums.iter().any(|a| a.id == id) {
                continue;
            }
            artist.albums.push(Release {
                id: id.to_owned(),
                title,
                artist: artist.name.clone(),
                year: text(&card["subtitle"]),
                single,
                cover: thumbnail(&card["thumbnailRenderer"]),
            });
        }
    }
    artist.top = tracks
        .iter()
        .filter_map(|v| v["id"].as_str().map(str::to_owned))
        .collect();
    Ok((artist, tracks))
}

pub fn tracks(client: &Client, release: &Release) -> Result<Vec<Value>> {
    if !release.id.starts_with("MPRE") {
        return Err(FAILED.into());
    }
    let data = browse(client, &release.id)?;
    let tracks = tracklist(&data, &release.artist, Some(release));
    if tracks.is_empty() {
        return Err("No se pudo obtener el listado de canciones de este álbum.".into());
    }
    Ok(tracks)
}

impl super::remote::Session {
    pub(super) fn artist_catalogue(&self, mut artist: Artist) -> Result<(Artist, Vec<Value>)> {
        let Ok(data) = self.cortex::<Value>("music", json!({"id":artist.id})) else {
            return discography(&self.api.http, artist);
        };
        let name = data["name"].as_str().unwrap_or_default();
        if !name.is_empty() && clean(name) != clean(&artist.name) {
            return Err(FAILED.into());
        }
        let mut albums =
            serde_json::from_value::<Vec<Release>>(data["albums"].clone()).unwrap_or_default();
        if albums.is_empty() {
            return discography(&self.api.http, artist);
        }
        for album in &mut albums {
            album.artist = artist.name.clone();
        }
        artist.albums = albums;
        artist.portrait = data["portrait"]
            .as_str()
            .filter(|s| valid_art(s))
            .map(str::to_owned);
        let mut rows = data["music"].as_array().cloned().unwrap_or_default();
        if let Some(id) = data["topId"]
            .as_str()
            .filter(|id| id.starts_with("VL") && browse_id(id))
            && let Ok(all) = self.cortex::<Value>("music", json!({"id":id}))
            && let Some(songs) = all["music"].as_array().filter(|s| !s.is_empty())
        {
            rows = songs.clone();
        }
        for row in &mut rows {
            if row["uploader"].as_str().is_none_or(str::is_empty) {
                row["uploader"] = json!(artist.name)
            }
        }
        artist.top = rows
            .iter()
            .filter_map(|s| s["id"].as_str().map(str::to_owned))
            .collect();
        Ok((artist, rows))
    }
    pub(super) fn release_tracks(&self, release: &Release) -> Result<Vec<Value>> {
        if let Ok(data) = self.cortex::<Value>("music", json!({"id":release.id}))
            && let Some(rows) = data["music"].as_array().filter(|s| !s.is_empty())
        {
            let mut rows = rows.clone();
            for row in &mut rows {
                if row["uploader"].as_str().is_none_or(str::is_empty) {
                    row["uploader"] = json!(release.artist)
                }
                row["album"] = json!(release.title);
                row["albumId"] = json!(release.id);
                row["albumCover"] = json!(release.cover);
            }
            return Ok(rows);
        }
        tracks(&self.api.http, release)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn durations_and_artist_identity() {
        assert_eq!(time("4:51"), Some(291));
        assert_eq!(time("1:05:44"), Some(3944));
        assert_eq!(time("3:92"), None);
        assert_eq!(time("234M plays"), None);
        let rows = [
            json!({"uploader":"KURO","title":"Cigarettes After Sex","artistId":"UC123456789"}),
            json!({"uploader":"Cigarettes After Sex","title":"Cry","artistId":"UC123456782"}),
        ];
        assert_eq!(
            exact_artist("cigarettes after sex", &rows).unwrap().0,
            "UC123456782"
        );
        assert!(exact_artist("Cigarettes After Sex Cry", &rows).is_none());
    }

    #[test]
    #[ignore = "Public YouTube Music metadata, no audio or account"]
    fn live_catalogue() {
        let client = super::super::remote::client().unwrap();
        let query = "Cigarettes After Sex";
        let page = search(&client, query, None).unwrap();
        let artist = exact_artist(query, &page.items).unwrap();
        assert!(page.items.iter().any(|t| t["title"] == "Apocalypse"
            && t["duration"].as_u64().is_some_and(|n| n.abs_diff(291) <= 3)));
        println!(
            "{} resultados de canciones, artista: {}",
            page.items.len(),
            artist.1
        );
        let (artist, top) = discography(
            &client,
            Artist {
                id: artist.0,
                name: artist.1,
                ..Default::default()
            },
        )
        .unwrap();
        let albums = artist
            .albums
            .iter()
            .filter(|a| !a.single)
            .collect::<Vec<_>>();
        assert!(albums.len() >= 3 && !top.is_empty());
        println!(
            "{} canciones populares, {} álbumes y {} sencillos/EP",
            top.len(),
            albums.len(),
            artist.albums.len() - albums.len()
        );
        for album in albums.iter().take(3) {
            let rows = tracks(&client, album).unwrap();
            println!("{}: {} pistas", album.title, rows.len());
            assert!(
                rows.len() > 1
                    && rows
                        .iter()
                        .all(|t| t["duration"].as_u64().is_some_and(|d| d < 900))
            );
        }
        if let Some(token) = page.next {
            let more = search(&client, query, Some(&token)).unwrap();
            assert!(
                more.items
                    .iter()
                    .any(|i| !page.items.iter().any(|t| i["id"] == t["id"]))
            );
            println!("Segunda página: {} canciones", more.items.len());
        }
    }
}

//! Timed captions from the personal library or a user-supplied LRC sidecar.
use super::*;
use gtk::gio;
use serde::Deserialize;
use std::io::Read;

const LIMIT: usize = 256 * 1024;
const MAX_LINES: usize = 1200;

fn timestamp(value: &str) -> Option<u64> {
    let (minutes, seconds) = value.split_once(':')?;
    let (seconds, fraction) = seconds.split_once('.').unwrap_or((seconds, ""));
    if seconds.len() != 2
        || fraction.len() > 3
        || minutes.len() > 4
        || !minutes
            .bytes()
            .chain(seconds.bytes())
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let seconds = seconds.parse::<u64>().ok()?;
    if seconds >= 60 {
        return None;
    }
    let ms = if fraction.is_empty() {
        0
    } else {
        fraction.parse::<u64>().ok()? * 10u64.pow(3 - fraction.len() as u32)
    };
    Some(minutes.parse::<u64>().ok()? * 60000 + seconds * 1000 + ms)
}

fn parse(text: &str) -> Vec<(u64, String)> {
    if text.len() > LIMIT {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut offset = 0;
    for line in text.trim_start_matches('\u{feff}').lines() {
        let mut line = line.trim();
        let mut times = Vec::new();
        while let Some((tag, tail)) = line.strip_prefix('[').and_then(|l| l.split_once(']')) {
            if let Some(t) = timestamp(tag) {
                times.push(t);
            } else if let Some(n) = tag.strip_prefix("offset:") {
                offset = n.parse::<i64>().unwrap_or_default().clamp(-60000, 60000);
            } else {
                break;
            }
            line = tail.trim_start();
        }
        if line.is_empty() {
            continue;
        }
        for t in times {
            if out.len() >= MAX_LINES {
                return Vec::new();
            }
            out.push((
                t,
                line.chars()
                    .filter(|c| !c.is_control())
                    .take(512)
                    .collect::<String>(),
            ));
        }
    }
    for (time, _) in &mut out {
        *time = time.saturating_add_signed(-offset);
    }
    out.sort_by_key(|(t, _)| *t);
    out
}

fn sidecar(path: &std::path::Path) -> Option<String> {
    let path = path.with_extension("lrc");
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > LIMIT as u64 {
        return None;
    }
    let mut text = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(LIMIT as u64 + 1)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}
#[derive(Deserialize)]
struct Caption {
    status: String,
    synced: Option<String>,
}
impl Shell {
    pub(super) fn highlight_lyric(&self, ms: u64) {
        let next = self
            .lyric_times
            .borrow()
            .partition_point(|t| *t <= ms)
            .checked_sub(1);
        let old = self.lyric_active.replace(next);
        if old == next {
            return;
        }
        let lines = self.lyrics.borrow();
        if let Some(item) = old.and_then(|i| lines.get(i)) {
            item.remove_css_class("active-line");
        }
        if let Some(item) = next.and_then(|i| lines.get(i)) {
            item.add_css_class("active-line");
            self.center_line(item);
        }
    }
    pub(super) fn load_lyrics(self: &Rc<Self>, id: usize, list: &gtk::Box) {
        let c = self.catalog.borrow();
        let file = c.media[id].path.clone();
        let video = c
            .cloud
            .tracks
            .get(&id)
            .and_then(|v| v.yt.clone())
            .filter(|v| sync::valid_video(v));
        let api = self.cloud.session.borrow().clone();
        let epoch = self.cloud.epoch.get();
        let revision = self.player.borrow().revision;
        let weak = Rc::downgrade(self);
        let target = list.downgrade();
        list.append(&label("Buscando letra…", "secondary"));
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || {
                if let Some(text) = file.as_deref().and_then(sidecar) {
                    let lines = parse(&text);
                    if !lines.is_empty() {
                        return Ok(lines);
                    }
                }
                if let (Some(api), Some(yt)) = (api, video) {
                    let rows: Vec<Caption> = api.get(
                        "rest/v1/track_lyrics",
                        &[
                            ("yt_id", format!("eq.{yt}")),
                            ("select", "status,synced".into()),
                            ("limit", "1".into()),
                        ],
                    )?;
                    if let Some(text) = rows
                        .first()
                        .filter(|r| r.status == "found")
                        .and_then(|r| r.synced.as_deref())
                    {
                        return Ok(parse(text));
                    }
                }
                Ok::<_, String>(Vec::new())
            })
            .await;
            let (Some(s), Some(list)) = (weak.upgrade(), target.upgrade()) else {
                return;
            };
            if s.cloud.epoch.get() != epoch
                || s.player.borrow().revision != revision
                || s.position().0 != Some(id)
                || s.layout.get().detail != Some(Panel::Lyrics)
                || !list.is_ancestor(&s.detail)
            {
                return;
            }
            clear(&list);
            let lines = match result {
                Ok(Ok(lines)) if !lines.is_empty() => lines,
                other => {
                    list.append(&Icon::Music2.image(30));
                    community::note(
                        &list,
                        if matches!(other, Ok(Ok(_))) {
                            "No hay letra sincronizada. Puedes colocar un archivo .lrc con el mismo nombre junto al audio."
                        } else {
                            "No se pudo consultar la letra. Comprueba tu conexión."
                        },
                    );
                    let retry = community::button("Volver a buscar", Icon::RefreshCw);
                    s.click(&retry, |s| s.draw_panels());
                    list.append(&retry);
                    return;
                }
            };
            for (ms, caption) in lines {
                let l = label(&caption, "lyric");
                l.set_wrap(true);
                l.set_wrap_mode(pango::WrapMode::WordChar);
                l.set_max_width_chars(28);
                let b = gtk::Button::builder()
                    .child(&l)
                    .css_classes(["lyric-line"])
                    .build();
                b.set_tooltip_text(Some(&model::time(ms / 1000)));
                s.click(&b, move |s| s.seek_ms(ms));
                s.lyric_times.borrow_mut().push(ms);
                s.lyrics.borrow_mut().push(b.clone());
                list.append(&b);
            }
            s.highlight_lyric(s.player.borrow().queue.position_ms);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fractions_offsets_and_repeat_tags() {
        let rows = parse(
            "\u{feff}[ar:Prueba]\n[00:02.30][01:03.456]B\n[00:00.1]A\n[00:62]Bad\n[offset:+120]",
        );
        assert_eq!(
            rows,
            [(0, "A".into()), (2180, "B".into()), (63336, "B".into())]
        );
        assert!(parse(&"[00:01]a\n".repeat(MAX_LINES + 1)).is_empty());
        assert_eq!(timestamp("0:00"), Some(0));
        assert_eq!(timestamp("1:01.2"), Some(61200));
        assert!(timestamp("18446744073709551615:00").is_none());
    }
}

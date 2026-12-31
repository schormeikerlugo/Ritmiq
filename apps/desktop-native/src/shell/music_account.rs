use super::{
    remote::{Session, keyring},
    store::Result,
    *,
};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
};

const KEY: &str = "org.ritmiq.Native.YouTube";
const INVALID: &str = "Selecciona un archivo Netscape de YouTube de hasta 48 kB.";
fn validate(text: &str) -> bool {
    let mut n = 0;
    if text.len() > 48000 || text.contains('\0') {
        return false;
    }
    for line in text.lines() {
        let line = line.strip_prefix("#HttpOnly_").unwrap_or(line);
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<_> = line.split('\t').collect();
        if fields.len() != 7
            || !matches!(
                fields[0].trim_start_matches('.'),
                "youtube.com" | "www.youtube.com" | "music.youtube.com"
            )
            || fields[4].parse::<u64>().is_err()
            || fields[5].is_empty()
            || fields[6].is_empty()
        {
            return false;
        }
        n += 1;
    }
    n > 0
}

impl Session {
    pub(super) fn personal_metadata(&self, id: &str) -> Result<Option<Value>> {
        if !sync::valid_video(id) || self.realtime_url().is_err() {
            return Ok(None);
        }
        if let Ok(bytes) = keyring(KEY, "lookup", self.owner, None) {
            let err = "No se pudo consultar la sesión local. Revisa yt-dlp y vuelve a vincular tu cuenta.";
            let mut file = tempfile::NamedTempFile::new_in("/dev/shm").map_err(|_| err)?;
            file.write_all(&bytes).map_err(|_| err)?;
            let binary = std::env::var_os("RITMIQ_YTDLP_PATH")
                .filter(|p| std::path::Path::new(p).is_absolute())
                .unwrap_or_else(|| "yt-dlp".into());
            let out = Command::new("timeout")
                .arg("15")
                .arg(binary)
                .args([
                    "--ignore-config",
                    "--skip-download",
                    "--no-playlist",
                    "--no-mark-watched",
                    "--no-cache-dir",
                    "--cookies",
                ])
                .arg(file.path())
                .args([
                    "--print",
                    "%(.{id,title,uploader,duration})j",
                    "--",
                    &format!("https://www.youtube.com/watch?v={id}"),
                ])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .map_err(|_| err)?;
            let data: Value = serde_json::from_slice(&out.stdout).map_err(|_| err)?;
            if !out.status.success() || data["id"] != id {
                return Err(err.into());
            }
            return Ok(Some(data));
        }
        let response = self.cortex::<Value>("account", json!({"action":"metadata","video":id}));
        Ok(response.ok().and_then(|v| v.get("metadata").cloned()))
    }
}
impl Shell {
    pub(super) fn music_account(self: &Rc<Self>) {
        let Some((win, body)) = self.form_window("Cuenta de YouTube") else {
            return;
        };
        community::note(
            &body,
            "Al registrar un enlace, consulta sus metadatos con tu sesión. El archivo debe incluir solo cookies de YouTube. La sesión local tiene prioridad y requiere yt-dlp en el sistema.",
        );
        let epoch = self.cloud.epoch.get();
        for local in [true, false] {
            let label = if local {
                "Guardar en el llavero local"
            } else {
                "Enviar cifrada a Cortex por HTTPS"
            };
            let b = community::button(label, Icon::User);
            body.append(&b);
            self.click(
                &b,
                glib::clone!(
                    #[weak]
                    win,
                    move |s| {
                        let weak = Rc::downgrade(s);
                        gtk::FileDialog::builder().title(label).build().open(
                            Some(&win),
                            gtk::gio::Cancellable::NONE,
                            move |r| {
                                let Some(s) =
                                    weak.upgrade().filter(|s| s.cloud.epoch.get() == epoch)
                                else {
                                    return;
                                };
                                let Some(path) = r.ok().and_then(|f| f.path()) else {
                                    return;
                                };
                                s.social_task(
                                    move |api| {
                                        let mut text = String::new();
                                        let input =
                                            std::fs::File::open(path).map_err(|_| INVALID)?;
                                        if !input.metadata().is_ok_and(|m| m.is_file()) {
                                            return Err(INVALID.into());
                                        }
                                        input
                                            .take(48001)
                                            .read_to_string(&mut text)
                                            .map_err(|_| INVALID)?;
                                        if !validate(&text) {
                                            return Err(INVALID.into());
                                        }
                                        if local {
                                            keyring(
                                                KEY,
                                                "store",
                                                api.owner,
                                                Some(text.as_bytes()),
                                            )?;
                                        } else if api.cortex::<Value>(
                                            "account",
                                            json!({"action":"link","session":text}),
                                        )?["linked"]
                                            != true
                                        {
                                            return Err(
                                                "Cortex no pudo guardar la vinculación.".into()
                                            );
                                        }
                                        Ok(())
                                    },
                                    |s, _| s.notify("Sesión guardada para registrar enlaces."),
                                );
                            },
                        );
                    }
                ),
            );
        }
        for (caption, action) in [
            ("Consultar estado", "status"),
            ("Desvincular este equipo", "local"),
            ("Desvincular Cortex", "unlink"),
        ] {
            let b = community::button(caption, Icon::RefreshCw);
            body.append(&b);
            self.click(&b, move |s| {
                if s.cloud.epoch.get() != epoch {
                    return;
                }
                s.social_task(
                    move |api| {
                        if action == "local" {
                            keyring(KEY, "clear", api.owner, None)?;
                            return Ok("Sesión local eliminada.".to_owned());
                        }
                        let local = keyring(KEY, "lookup", api.owner, None).is_ok();
                        let state = api.cortex::<Value>("account", json!({"action":action}));
                        if action == "unlink" && state.is_err() {
                            return Err("No se pudo desvincular Cortex.".into());
                        }
                        let remote = match state {
                            Ok(v) if v["linked"] == true => "vinculada",
                            Ok(_) => "sin vincular",
                            Err(_) => "sin respuesta",
                        };
                        Ok(format!(
                            "Local: {} · Cortex: {remote}",
                            if local { "vinculada" } else { "sin vincular" }
                        ))
                    },
                    |s, message| s.notify(&message),
                );
            });
        }
        win.present();
    }
}
#[test]
fn session_file_is_youtube_only() {
    let row = ".youtube.com\tTRUE\t/\tTRUE\t0\tTEST\tfixture";
    assert!(validate(row));
    assert!(!validate(&row.replace("youtube", "foreign")));
    assert!(!validate(" "));
}

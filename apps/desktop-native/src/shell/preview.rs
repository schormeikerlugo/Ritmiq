//! Listen before saving using the connected library's existing playback route.
//! No catalogue insertion, download request, registration of rights or disk copy.
use super::{social::Shared, *};
use crate::audio::{Engine, Event};
use gtk::gio;

impl remote::Session {
    fn preview_url(&self, video: &str) -> store::Result<reqwest::Url> {
        if !sync::valid_video(video) {
            return Err("Vídeo no válido.".into());
        }
        let base = self.route.direct(&self.api.http).unwrap_or(remote::CORTEX);
        if (base == cortex::HOME || base == remote::CORTEX)
            && let Some(url) = self.ticket(format!("yt:{video}"), video, base)
        {
            return Ok(url);
        }
        let error = "La escucha temporal no está disponible en este servidor.";
        let reply = self
            .api
            .http
            .get(format!("{base}/shared-cache/check"))
            .query(&[("yt", video)])
            .timeout(std::time::Duration::from_secs(5))
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(|_| error)?;
        let data: serde_json::Value =
            serde_json::from_reader(std::io::Read::take(reply, 65536)).map_err(|_| error)?;
        if !data["cached"]
            .as_array()
            .is_some_and(|ids| ids.iter().any(|id| id == video))
        {
            return Err(
                "Esta versión aún no está disponible para escuchar desde la biblioteca conectada."
                    .into(),
            );
        }
        reqwest::Url::parse(&format!("{base}/stream/yt:{video}")).map_err(|_| error.into())
    }
}

impl Shell {
    pub(super) fn listen_result(self: &Rc<Self>, track: &Shared) {
        if self.on_tv() {
            self.tv_track(Some(track.clone()));
            return;
        }
        let local = self.catalog.borrow().by_video(&track.yt_id);
        if let Some(id) = local {
            self.play(vec![id], 0);
            return;
        }
        if self.in_jam() {
            self.notify("Sal de la Jam para escuchar otra versión.");
            return;
        }
        let Some(api) = self.cloud.session.borrow().clone() else {
            return;
        };
        let Some((win, body)) = self.form_window("Escucha temporal") else {
            return;
        };
        body.append(&self.search_picture(track, 132));
        body.append(&text(&track.title, "section-title"));
        body.append(&text(
            track.artist.as_deref().unwrap_or("YouTube"),
            "secondary",
        ));
        let status = label("Comprobando disponibilidad…", "secondary");
        status.set_wrap(true);
        status.set_max_width_chars(46);
        body.append(&status);
        let controls = row(8);
        let pause = ui::icon_button(Icon::Pause, "Pausar o reanudar escucha temporal");
        pause.set_sensitive(false);
        controls.append(&pause);
        let time = text("", "time");
        controls.append(&time);
        let save = community::button("Guardar en biblioteca", Icon::Plus);
        let copy = track.clone();
        self.click(
            &save,
            glib::clone!(
                #[weak]
                win,
                move |s| {
                    win.close();
                    s.confirm_import(None, vec![copy.clone()], None, false);
                }
            ),
        );
        controls.append(&save);
        body.append(&controls);
        let active = Rc::new(RefCell::new(None::<Engine>));
        let playing = Rc::new(Cell::new(false));
        let state = active.clone();
        let run = playing.clone();
        pause.connect_clicked(move |b| {
            if let Some(engine) = state.borrow().as_ref()
                && engine.set_playing(!run.get()).is_ok()
            {
                run.set(!run.get());
                b.set_child(Some(
                    &if run.get() { Icon::Pause } else { Icon::Play }.filled(18),
                ));
            }
        });
        let state = active.clone();
        win.connect_hide(move |_| {
            state.take();
        });
        win.present();
        let epoch = self.cloud.epoch.get();
        let weak = Rc::downgrade(self);
        let id = track.yt_id.clone();
        let dialog = win.downgrade();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || api.preview_url(&id)).await;
            let Some(s) = weak.upgrade().filter(|s| s.cloud.epoch.get() == epoch) else {
                return;
            };
            let Some(win) = dialog.upgrade().filter(|w| w.is_visible()) else {
                return;
            };
            let url = match result {
                Ok(Ok(url)) => url,
                Ok(Err(e)) => {
                    status.set_label(&e);
                    return;
                }
                Err(_) => {
                    status.set_label("Sin conexión.");
                    return;
                }
            };
            if s.in_jam() {
                win.close();
                return;
            }
            let state = Rc::downgrade(&active);
            let message = status.clone();
            let button = pause.clone();
            let engine = Engine::stream(&url, move |event| {
                let note = match event {
                    Event::Ready => return,
                    Event::End => "Escucha finalizada.",
                    Event::Failed(_) => "Se interrumpió la escucha temporal.",
                };
                message.set_label(note);
                button.set_sensitive(false);
                let state = state.clone();
                glib::idle_add_local_once(move || {
                    if let Some(engine) = state.upgrade() {
                        engine.take();
                    }
                });
            });
            let Ok(engine) = engine else {
                status.set_label("No se pudo abrir la pista.");
                return;
            };
            if s.position().2 {
                s.toggle_play();
            }
            engine.volume(s.volume.get() as f64 / 100.);
            if engine.set_playing(true).is_err() {
                status.set_label("No se pudo iniciar el audio.");
                return;
            }
            active.replace(Some(engine));
            playing.set(true);
            pause.set_sensitive(true);
            status.set_label("Escuchando sin guardar en tu biblioteca.");
            glib::timeout_add_local(std::time::Duration::from_millis(500), move || {
                let Some(s) = weak
                    .upgrade()
                    .filter(|s| s.cloud.epoch.get() == epoch && !s.position().2 && !s.in_jam())
                else {
                    if let Some(win) = dialog.upgrade() {
                        win.close();
                    }
                    return glib::ControlFlow::Break;
                };
                let state = active.borrow();
                let Some(engine) = state.as_ref() else {
                    return glib::ControlFlow::Break;
                };
                engine.volume(s.volume.get() as f64 / 100.);
                time.set_label(&model::time(engine.position().unwrap_or_default() / 1000));
                glib::ControlFlow::Continue
            });
        });
    }
}

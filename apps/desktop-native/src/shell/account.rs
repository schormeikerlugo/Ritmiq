use super::*;
use super::{
    remote::{Api, Session},
    store::{LOCAL, Result, Store},
    sync::Change,
};
use gtk::gio;
use std::path::PathBuf;
use ui::{Size, Variant};
use uuid::Uuid;

#[derive(Default)]
pub(super) struct Cloud {
    pub art: RefCell<Rc<art::Artwork>>,
    pub store: RefCell<Option<Store>>,
    pub session: RefCell<Option<Session>>,
    pub epoch: Cell<u64>,
    pub busy: Cell<bool>,
    pub status: RefCell<String>,
    pub access: access::Access,
    pub transfers: transfers::Transfers,
}

impl Shell {
    pub(super) fn display_name(&self) -> String {
        if self.demo {
            return "Alex Ríos".into();
        }
        if let Some(person) = self.social.profile.borrow().as_ref() {
            return person.name().to_owned();
        }
        self.cloud
            .session
            .borrow()
            .as_ref()
            .and_then(|s| s.email.split('@').next())
            .unwrap_or_default()
            .into()
    }

    pub(super) fn stored_picture(
        &self,
        url: &str,
        bucket: &'static str,
        size: i32,
    ) -> Option<gtk::Image> {
        let session = self.cloud.session.borrow().clone()?;
        let url = art::public_picture(env!("VITE_SUPABASE_URL"), url, bucket)?;
        let image = if bucket == "avatars" {
            Icon::User
        } else {
            Icon::Music
        }
        .image(size / 2);
        image.set_size_request(size, size);
        image.set_halign(Align::Center);
        image.set_valign(Align::Center);
        image.set_overflow(gtk::Overflow::Hidden);
        image.add_css_class("cover");
        let art = Rc::downgrade(&self.cloud.art.borrow());
        let http = session.api.http.clone();
        image.connect_map(move |img| {
            if let Some(art) = art.upgrade() {
                art.bind_storage(&http, &url, img)
            }
        });
        image.connect_paintable_notify(move |img| img.set_pixel_size(size));
        Some(image)
    }

    pub(super) fn avatar(&self, size: i32) -> gtk::Widget {
        let image = if self.demo {
            Some(self.cover(21, size))
        } else {
            let key = format!("avatar-picture:{}", self.owner());
            let url = if let Some(person) = self.social.profile.borrow().as_ref() {
                let value = person
                    .avatar_url
                    .as_deref()
                    .and_then(|raw| art::public_picture(env!("VITE_SUPABASE_URL"), raw, "avatars"))
                    .unwrap_or_default();
                if self.option_value(&key).as_deref() != Some(&value) {
                    self.save_option(&key, &value);
                }
                Some(value)
            } else {
                self.option_value(&key)
            };
            url.and_then(|url| self.stored_picture(&url, "avatars", size))
        };
        if let Some(img) = image {
            img.add_css_class("avatar");
            return img.upcast();
        }
        let initial = self
            .display_name()
            .chars()
            .next()
            .unwrap_or('R')
            .to_uppercase()
            .to_string();
        let letter = label(&initial, "initial");
        letter.set_xalign(0.5);
        letter.set_valign(Align::Center);
        letter.set_size_request(size, size);
        letter.upcast()
    }

    fn load_identity(self: &Rc<Self>) {
        let Some(api) = self.cloud.session.borrow().clone() else {
            return;
        };
        let weak = Rc::downgrade(self);
        let epoch = self.cloud.epoch.get();
        glib::spawn_future_local(async move {
            let Ok(Ok(person)) = gio::spawn_blocking(move || api.profile()).await else {
                return;
            };
            if let Some(s) = weak.upgrade()
                && s.cloud.epoch.get() == epoch
                && s.social.profile.borrow().is_none()
            {
                s.social.profile.replace(Some(person));
                s.account();
                if matches!(*s.view.borrow(), View::Home) {
                    s.page(false);
                }
            }
        });
    }
    pub(super) fn save_appearance(&self) {
        let theme = match self.theme.get() {
            Theme::Light => "light",
            Theme::Dark => "dark",
            Theme::System => "system",
        };
        if let Some(db) = self.cloud.store.borrow().as_ref()
            && let Err(e) = db.save_appearance(
                theme,
                self.reduced.get(),
                self.volume.get(),
                self.unmuted.get(),
            )
        {
            eprintln!("{e}");
        }
    }
    pub(super) fn connected(&self) -> bool {
        self.cloud.session.borrow().is_some()
    }
    pub(super) fn cloud_cover(&self, id: usize, size: i32) -> gtk::Image {
        let image = Icon::Music.image(size / 2);
        image.set_size_request(size, size);
        image.set_halign(Align::Center);
        image.set_valign(Align::Center);
        image.set_overflow(gtk::Overflow::Hidden);
        image.add_css_class("cover");
        image.add_css_class("remote-art");
        image.add_css_class(&format!("tint-{}", id % 5));
        if let Some(session) = self.cloud.session.borrow().as_ref()
            && (!cfg!(test) || session.realtime_url().is_ok())
            && let Some(request) = art::Request::track(&self.catalog.borrow(), id)
        {
            let art = Rc::downgrade(&self.cloud.art.borrow());
            let session = session.clone();
            image.connect_map(move |image| {
                if let Some(art) = art.upgrade() {
                    art.bind(&session, &request, image)
                }
            });
            image.connect_paintable_notify(move |image| {
                if image.paintable().is_some_and(|p| p.is::<gdk::Texture>()) {
                    image.set_pixel_size(size);
                }
            });
        }
        image
    }
    pub(super) fn owner(&self) -> String {
        self.cloud
            .session
            .borrow()
            .as_ref()
            .map(|s| s.owner.to_string())
            .unwrap_or_else(|| LOCAL.into())
    }

    pub(super) fn checkpoint(&self, receipt: Option<(Uuid, Uuid)>) -> Result<()> {
        let mut db = self.cloud.store.borrow_mut();
        let Some(db) = db.as_mut() else { return Ok(()) };
        db.save(&self.owner(), &self.catalog.borrow(), receipt)
    }
    pub(super) fn persist(self: &Rc<Self>) {
        if let Err(e) = self.checkpoint(None) {
            self.notify(&e);
        }
    }
    pub fn close_profile(&self) {
        self.tunnel.take();
        self.social.live.take();
        self.save_appearance();
        self.cloud.epoch.set(self.cloud.epoch.get() + 1);
        self.stop_jam();
        self.shutdown();
        self.cancel_transfers();
        if let Err(e) = self.checkpoint(None) {
            eprintln!("{e}");
        }
    }

    pub fn start_profile(self: &Rc<Self>, paths: Vec<PathBuf>) {
        if self.demo {
            return;
        }
        let init = || -> Result<_> {
            let mut store = Store::open(glib::user_data_dir().join("ritmiq-native"))?;
            let guest = store.load(LOCAL)?;
            if let Some((mode, reduced, volume, unmuted)) = store.appearance() {
                let theme = match mode.as_str() {
                    "light" => Theme::Light,
                    "system" => Theme::System,
                    _ => Theme::Dark,
                };
                self.theme.set(theme);
                self.reduced.set(reduced);
                theme::set(&self.root, theme);
                theme::reduce_motion(&self.root, reduced);
                self.unmuted.set(unmuted.clamp(1, 100));
                self.set_volume(volume);
            }
            let owner = store.remembered();
            self.catalog.replace(guest);
            self.cloud.store.replace(Some(store));
            self.load_listening_options();
            Ok(owner)
        };
        match init() {
            Err(e) => {
                self.notify(&e);
                self.open_initial(paths);
            }
            Ok(None) => self.open_initial(paths),
            Ok(Some(owner)) => {
                self.cloud.busy.set(true);
                self.cloud.status.replace("Restaurando sesión…".into());
                self.view.replace(View::Account);
                self.show_page();
                let weak = Rc::downgrade(self);
                glib::spawn_future_local(async move {
                    let result =
                        gio::spawn_blocking(move || Api::configured()?.resume(owner)).await;
                    let Some(s) = weak.upgrade() else { return };
                    s.cloud.busy.set(false);
                    match result {
                        Ok(Ok(session)) => s.enter(session, paths),
                        _ => {
                            s.cloud
                                .status
                                .replace("Desbloquea el llavero o inicia sesión de nuevo.".into());
                            s.open_initial(paths);
                        }
                    }
                });
            }
        }
    }
    fn open_initial(self: &Rc<Self>, paths: Vec<PathBuf>) {
        if !self.catalog.borrow().library.is_empty() {
            gio::spawn_blocking(crate::audio::init);
        }
        self.view.replace(
            if paths.is_empty() && self.catalog.borrow().library.is_empty() {
                View::Account
            } else {
                View::Home
            },
        );
        self.show_page();
        if !paths.is_empty() {
            self.open_files(paths);
        }
    }
    fn switch(self: &Rc<Self>, session: Option<Session>) -> Result<()> {
        let remembered = session.as_ref().filter(|s| s.remembered()).map(|s| s.owner);
        let owner = session
            .as_ref()
            .map_or_else(|| LOCAL.into(), |s| s.owner.to_string());
        let catalog = {
            let mut store = self.cloud.store.borrow_mut();
            let db = store.as_mut().ok_or("SQLite no está disponible.")?;
            db.remember(remembered)?;
            db.load(&owner)?
        };
        self.stop_jam();
        self.shutdown();
        self.cancel_transfers();
        self.cloud.epoch.set(self.cloud.epoch.get() + 1);
        self.reporting.reset();
        self.tunnel.take();
        self.online.reset();
        self.quick.clear();
        self.suggestions.reset();
        self.social.reset();
        self.cloud.access.reset();
        self.stats.reset();
        if let Some(toast) = self.daily.upgrade()
            && toast.parent().is_some()
        {
            self.root.remove_overlay(&toast);
        }
        self.cloud
            .art
            .replace(Rc::new(art::Artwork::profile(&owner)));
        self.cloud.session.replace(session);
        if let Some(api) = self.cloud.session.borrow().as_ref() {
            api.route.set(
                self.option_value("audio-server")
                    .as_deref()
                    .unwrap_or("auto"),
            );
        }
        self.search.set_placeholder_text(Some(if self.connected() {
            "Busca música o pega un enlace de YouTube o Spotify…"
        } else {
            "Busca canciones, artistas o álbumes…"
        }));
        self.load_listening_options();
        self.account();
        self.catalog.replace(catalog);
        self.history.borrow_mut().clear();
        self.browser.take();
        self.player.take();
        self.panels.take();
        self.view.replace(if self.connected() {
            View::Home
        } else {
            View::Account
        });
        let (w, h) = self.dimensions.get();
        self.reflow(w, h, true);
        self.show_page();
        Ok(())
    }
    fn enter(self: &Rc<Self>, session: Session, paths: Vec<PathBuf>) {
        if let Err(e) = self.switch(Some(session)) {
            self.notify(&e);
            return;
        }
        gio::spawn_blocking(crate::audio::init);
        self.load_identity();
        self.flush_plays();
        self.start_auto_sync();
        if !paths.is_empty() {
            self.open_files(paths);
        }
        self.synchronize(None, false);
        self.load_stats(0);
    }
    fn leave(self: &Rc<Self>) {
        if self.cloud.busy.get() {
            self.notify("Espera a que termine la sincronización.");
            return;
        }
        let previous = self.cloud.session.borrow().clone();
        self.cloud.status.take();
        if let Err(e) = self.switch(None) {
            self.notify(&e);
            return;
        }
        if let Some(session) = previous {
            gio::spawn_blocking(move || session.logout());
        }
    }
    pub(super) fn login(self: &Rc<Self>, email: String, password: String, remember: bool) {
        if self.cloud.busy.replace(true) {
            return;
        }
        self.cloud.status.replace("Verificando la cuenta…".into());
        self.page(true);
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result =
                gio::spawn_blocking(move || Api::configured()?.login(&email, &password, remember))
                    .await;
            let Some(s) = weak.upgrade() else { return };
            s.cloud.busy.set(false);
            match result {
                Ok(Ok(session)) => {
                    if remember && !session.remembered() {
                        s.notify("Llavero no disponible. La sesión solo durará hasta cerrar.");
                    }
                    s.enter(session, vec![]);
                    if s.connected() && s.option_value("welcome-v1").is_none() {
                        s.navigate(View::Welcome(0));
                    }
                }
                error => {
                    s.cloud.status.replace(
                        error
                            .ok()
                            .and_then(|r| r.err())
                            .unwrap_or_else(|| "Error de conexión.".into()),
                    );
                    if *s.view.borrow() == View::Account {
                        s.page(true);
                    }
                }
            }
        });
    }
    fn start_auto_sync(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let epoch = self.cloud.epoch.get();
        glib::timeout_add_seconds_local(300, move || {
            let Some(s) = weak.upgrade().filter(|s| s.cloud.epoch.get() == epoch) else {
                return glib::ControlFlow::Break;
            };
            if s.option_value("auto-refresh").as_deref() != Some("off")
                && !s.social.busy.get()
                && matches!(
                    *s.view.borrow(),
                    View::Home | View::Library | View::Downloads | View::Playlist(_) | View::Stats
                )
                && s.browser.borrow().selected.is_none()
                && s.browser.borrow().query.is_empty()
            {
                s.sync_catalogue(None, false, true);
            }
            glib::ControlFlow::Continue
        });
    }
    pub(super) fn synchronize(self: &Rc<Self>, publish: Option<Vec<Change>>, discard: bool) {
        self.sync_catalogue(publish, discard, false);
    }
    fn sync_catalogue(
        self: &Rc<Self>,
        publish: Option<Vec<Change>>,
        discard: bool,
        background: bool,
    ) {
        let Some(session) = self.cloud.session.borrow().clone() else {
            return;
        };
        if self.cloud.busy.replace(true) {
            return;
        }
        let epoch = self.cloud.epoch.get();
        let weak = Rc::downgrade(self);
        let electron = glib::user_config_dir().join("@ritmiq/desktop");
        self.cloud
            .status
            .replace("Sincronizando biblioteca…".into());
        if !background && matches!(*self.view.borrow(), View::Account | View::Home) {
            self.page(false);
        }
        let before = self.catalog.borrow().changes(session.owner);
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || {
                let mut snapshot = session.fetch(&electron)?;
                if let Some(changes) = &publish {
                    session.publish(changes, &snapshot)?;
                    snapshot = session.fetch(&electron)?;
                }
                Ok::<_, String>((snapshot, publish))
            })
            .await;
            let Some(s) = weak.upgrade() else { return };
            if s.cloud.epoch.get() != epoch {
                return;
            }
            s.cloud.busy.set(false);
            let apply = || -> Result<String> {
                let (snapshot, sent) =
                    result.map_err(|_| "No se pudo actualizar la biblioteca.")??;
                let mut c = s.catalog.borrow().clone();
                if let Some(changes) = sent {
                    c.acknowledge(&changes, &snapshot)?;
                }
                if discard && c.changes(snapshot.owner) != before {
                    return Err(
                        "Las playlists cambiaron durante la recuperación. Vuelve a revisarlas."
                            .into(),
                    );
                }
                let conflicts = c.merge(snapshot, discard)?;
                let message = if conflicts > 0 {
                    format!(
                        "{conflicts} playlists cambiaron en ambos equipos. Conservamos tu versión local."
                    )
                } else {
                    format!(
                        "Sincronización completada · {} canciones · {} playlists",
                        c.library.len(),
                        c.lists.len()
                    )
                };
                s.catalog.replace(c);
                s.checkpoint(None)?;
                s.pin_art();
                s.retry_receipts();
                s.flush_plays();
                Ok(message)
            };
            let result = apply();
            if result.as_ref().is_err_and(|e| e == remote::LOGIN) {
                s.leave();
                s.notify(remote::LOGIN);
                return;
            }
            let msg = result.unwrap_or_else(|e| e);
            s.cloud.status.replace(msg.clone());
            if background {
                if msg.starts_with("Sincronización completada") {
                    if matches!(
                        *s.view.borrow(),
                        View::Home
                            | View::Library
                            | View::Downloads
                            | View::Playlist(_)
                            | View::Stats
                    ) && s.browser.borrow().selected.is_none()
                        && s.browser.borrow().query.is_empty()
                    {
                        if matches!(*s.view.borrow(),View::Playlist(i) if !s.catalog.borrow().lists.contains_key(&i))
                        {
                            s.show_page();
                        } else {
                            s.navigation();
                            s.page(false);
                        }
                    }
                    s.refresh_activity();
                } else if msg.contains("playlists cambiaron") {
                    s.notify(&msg);
                }
                return;
            }
            if !matches!(*s.view.borrow(), View::Home)
                || !msg.starts_with("Sincronización completada")
            {
                s.notify(&msg);
            }
            if !matches!(
                *s.view.borrow(),
                View::EditList(..)
                    | View::AddSongs(_)
                    | View::Profile
                    | View::Friends
                    | View::Jam
                    | View::Welcome(_)
                    | View::History
                    | View::Award { .. }
                    | View::ShareTrack(_)
                    | View::ShareList(_)
            ) {
                s.show_page();
            }
        });
    }

    pub(super) fn account_page(self: &Rc<Self>, page: &gtk::Box) {
        let busy = self.cloud.busy.get();
        let form = column(12);
        form.add_css_class("account-form");
        form.set_width_request(350);
        form.set_halign(Align::Center);
        form.set_valign(Align::Center);
        form.set_vexpand(true);
        let status = self.cloud.status.borrow().clone();
        let message = label(&status, "secondary");
        message.set_wrap(true);
        message.set_max_width_chars(40);
        message.set_visible(!status.is_empty());
        if let Some(session) = self.cloud.session.borrow().as_ref() {
            form.append(&heading("Tu cuenta", 2));
            form.append(&text(&session.email, "track-title"));
            form.append(&message);
            let sync = ui::button(
                "Actualizar desde la nube",
                Some(Icon::RefreshCw),
                Variant::Primary,
                Size::Medium,
            );
            self.click(&sync, |s| s.synchronize(None, false));
            sync.set_sensitive(!busy);
            form.append(&sync);
            let changes = self.catalog.borrow().changes(session.owner);
            let publish = ui::button(
                &format!("Publicar cambios ({})", changes.len()),
                Some(Icon::Upload),
                Variant::Subtle,
                Size::Medium,
            );
            publish.set_sensitive(!busy && !changes.is_empty());
            let owner = session.owner;
            self.click(&publish,move|s|{
                let changes=s.catalog.borrow().changes(owner);
                let deletes=changes.iter().filter(|c|c.after.is_none()).count();
                let weak=Rc::downgrade(s);
                ui::confirm(&s.root,"Publicar playlists",&format!("Se enviarán {} cambios, incluidas {deletes} eliminaciones de playlists. Solo se envían referencias a canciones de la cuenta. No se suben archivos locales.",changes.len()),"Publicar",move||{
                    if let Some(s)=weak.upgrade(){
                        let current=s.catalog.borrow().changes(owner);
                        if s.owner()!=owner.to_string() || current!=changes {
                            s.notify("Las playlists cambiaron. Revisa los cambios antes de publicar.");
                            return;
                        }
                        s.synchronize(Some(current),false);
                    }
                });
            });
            form.append(&publish);
            if !changes.is_empty() {
                let reset = ui::button(
                    "Recuperar playlists de la nube",
                    None,
                    Variant::Ghost,
                    Size::Small,
                );
                reset.set_sensitive(!busy);
                self.click(&reset,|s|{
                    let weak=Rc::downgrade(s);
                    ui::confirm(&s.root,"Recuperar playlists","Se descartarán cambios locales de playlists vinculadas. No se borrarán los archivos.","Recuperar",move||{
                        if let Some(s)=weak.upgrade(){s.synchronize(None,true);}
                    });
                });
                form.append(&reset);
            }
            let logout = ui::button(
                "Cerrar sesión",
                Some(Icon::LogOut),
                Variant::Ghost,
                Size::Medium,
            );
            logout.set_sensitive(!busy);
            self.click(&logout, |s| s.leave());
            form.append(&logout);
        } else {
            self.login_page(page, busy, &status);
            return;
        }
        page.append(&form);
    }

    pub(super) fn cloud_home(self: &Rc<Self>, page: &gtk::Box, ids: Vec<usize>) {
        self.greeting(page);
        self.tiles(page, true);
        self.account_metrics(page);
        if ids.is_empty() {
            let status = self.cloud.status.borrow();
            community::note(
                page,
                if self.cloud.busy.get() {
                    "Sincronizando biblioteca…"
                } else if status.is_empty() || status.starts_with("Sincronización completada") {
                    "Tu biblioteca está vacía. Abre archivos con Ctrl+O o actualiza tu cuenta."
                } else {
                    &status
                },
            );
            return;
        }
        let (resume, top) = self.home_history();
        let saved = ids
            .iter()
            .copied()
            .filter(|id| self.catalog.borrow().downloaded.contains(id))
            .take(12)
            .collect();
        self.shelf(
            page,
            "Continúa escuchando",
            "Retoma donde lo dejaste",
            resume,
        );
        let seed = top.first().copied();
        self.shelf(page, "Tus más escuchados", "Últimos 30 días", top);
        self.home_mixes(page, seed);
        self.shelf(
            page,
            "Últimas canciones",
            "Añadidas a tu biblioteca",
            ids.into_iter().take(12).collect(),
        );
        self.shelf(page, "Descargados", "Disponibles sin conexión", saved);
        if self.cloud.busy.get() {
            page.append(&label("Sincronizando biblioteca…", "secondary"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::sync::{List, Snapshot, Song};
    use std::{collections::HashMap, io::Write};

    #[test]
    #[ignore = "Requiere la pantalla GTK privada de scripts/headless.py"]
    fn isolated_account() {
        assert_eq!(std::env::var("GDK_BACKEND").as_deref(), Ok("broadway"));
        gtk::init().unwrap();
        crate::audio::init().unwrap();
        let _fonts = assets::Fonts::load().unwrap();
        theme::install().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let s = Shell::local();
        s.cloud
            .store
            .replace(Some(Store::open(root.into()).unwrap()));
        let owner = Uuid::new_v4();
        s.switch(Some(Session::fixture(owner))).unwrap();
        let mut files = HashMap::new();
        let songs = (0..1065)
            .map(|i| {
                let yt = format!("demo{i:07}");
                if i < 534 {
                    let path = root.join(format!("{i}.opus"));
                    std::fs::write(&path, b"test").unwrap();
                    files.insert(
                        yt.clone(),
                        store::Existing {
                            path,
                            title: format!("Canción {i}"),
                            artist: "Artista".into(),
                            album: String::new(),
                            seconds: 60,
                        },
                    );
                }
                Song {
                    cover_url: None,
                    metadata_edited: false,
                    id: Uuid::new_v4(),
                    user_id: owner,
                    yt_id: Some(yt),
                    title: format!("Canción {i}"),
                    artist: Some("Artista".into()),
                    album: None,
                    duration_seconds: Some(60.),
                }
            })
            .collect::<Vec<_>>();
        let lists = (0..39)
            .map(|i| List {
                cover_url: None,
                id: Uuid::new_v4(),
                user_id: owner,
                is_favorites: i == 0,
                name: format!("Lista {i}"),
                sort_key: 100 - i,
                tracks: songs.iter().take(50).map(|t| t.id).collect(),
            })
            .collect();
        let target = songs[600].id;
        s.catalog
            .borrow_mut()
            .merge(
                Snapshot {
                    owner,
                    songs,
                    lists,
                    files,
                },
                false,
            )
            .unwrap();
        s.show_page();
        s.navigate(View::Downloads);
        assert_eq!(s.visible_songs().len(), 534);
        assert_eq!(s.song_rows.borrow().len(), 80);
        s.selection_mode(true);
        s.select_all();
        assert_eq!(s.browser.borrow().selected.as_ref().unwrap().len(), 534);
        s.selection_mode(false);
        let mut file = tempfile::NamedTempFile::new_in(root).unwrap();
        file.write_all(b"synthetic").unwrap();
        let receipt = Uuid::new_v4();
        let path = cortex::destination(root, owner, "demo0000600").unwrap();
        store::private_dir(path.parent().unwrap()).unwrap();
        s.publish_download(
            600,
            target,
            path.clone(),
            cortex::Transfer {
                file,
                receipt: Some(receipt),
            },
        )
        .unwrap();
        assert_eq!(
            s.cloud
                .store
                .borrow()
                .as_ref()
                .unwrap()
                .receipts(&owner.to_string())
                .unwrap(),
            [(target, receipt)]
        );
        s.switch(None).unwrap();
        assert!(s.catalog.borrow().library.is_empty());
        s.switch(Some(Session::fixture(owner))).unwrap();
        let c = s.catalog.borrow();
        assert_eq!(c.library.len(), 1065);
        assert_eq!(c.lists.len(), 39);
        assert_eq!(c.downloaded.len(), 535);
        assert_eq!(c.media[600].path.as_ref(), Some(&path));
        drop(c);
        s.exercise_social_views(owner);
        s.exercise_large_lists();
        s.switch(None).unwrap();
        assert!(s.social.profile.borrow().is_none());
        assert!(s.social.data.borrow().is_none());
        assert!(s.social.query.borrow().is_empty());
        s.close_profile();
    }
}

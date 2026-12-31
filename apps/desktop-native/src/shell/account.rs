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
    busy: Cell<bool>,
    status: RefCell<String>,
    pub transfers: transfers::Transfers,
}

impl Shell {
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
        if let Some(session) = self.cloud.session.borrow().as_ref()
            && (!cfg!(test) || session.realtime_url().is_ok())
            && let Some(yt) = self
                .catalog
                .borrow()
                .cloud
                .tracks
                .get(&id)
                .and_then(|t| t.yt.clone())
        {
            let art = Rc::downgrade(&self.cloud.art.borrow());
            let http = session.api.http.clone();
            image.connect_map(move |image| {
                if let Some(art) = art.upgrade() {
                    art.bind(&http, &yt, image)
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
        self.social.reset();
        self.stats.reset();
        self.cloud.art.take();
        self.cloud.session.replace(session);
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
    fn login(self: &Rc<Self>, email: String, password: String, remember: bool) {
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
    fn synchronize(self: &Rc<Self>, publish: Option<Vec<Change>>, discard: bool) {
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
        if matches!(*self.view.borrow(), View::Account | View::Home) {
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
                s.cloud.art.take();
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
                s.retry_receipts();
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
            s.notify(&msg);
            if !matches!(
                *s.view.borrow(),
                View::EditList(..)
                    | View::AddSongs(_)
                    | View::Profile
                    | View::Friends
                    | View::Jam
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
            form.append(&heading("Bienvenido de vuelta", 2));
            let subtitle = label(
                "Conecta tu cuenta para sincronizar tu biblioteca y reutilizar las descargas de este equipo.",
                "secondary",
            );
            subtitle.set_wrap(true);
            subtitle.set_max_width_chars(40);
            form.append(&subtitle);
            form.append(&message);
            let email = gtk::Entry::builder()
                .placeholder_text("Correo electrónico")
                .input_purpose(gtk::InputPurpose::Email)
                .build();
            let pass = gtk::PasswordEntry::builder()
                .placeholder_text("Contraseña")
                .show_peek_icon(true)
                .build();
            email.update_property(&[Property::Label("Correo electrónico")]);
            pass.update_property(&[Property::Label("Contraseña")]);
            let remember = gtk::CheckButton::with_label("Recordarme en el llavero de Linux");
            let enter = ui::button(
                "Iniciar sesión",
                Some(Icon::LogIn),
                Variant::Primary,
                Size::Large,
            );
            enter.set_sensitive(!busy && self.cloud.store.borrow().is_some());
            for entry in [
                email.upcast_ref::<gtk::Widget>(),
                pass.upcast_ref(),
                remember.upcast_ref(),
            ] {
                entry.set_sensitive(!busy);
                form.append(entry);
            }
            email.connect_activate(glib::clone!(
                #[weak]
                pass,
                move |_| {
                    pass.grab_focus();
                }
            ));
            pass.connect_activate(glib::clone!(
                #[weak]
                enter,
                move |_| if enter.is_sensitive() {
                    enter.emit_clicked()
                }
            ));
            self.click(&enter, move |s| {
                let user = email.text().trim().to_string();
                if !user.contains('@') || pass.text().is_empty() {
                    s.notify("Escribe tu correo y contraseña.");
                    return;
                }
                let password = pass.text().to_string();
                pass.set_text("");
                s.login(user, password, remember.is_active());
            });
            form.append(&enter);
            let guest = ui::button(
                "Usar archivos locales",
                Some(Icon::FolderPlus),
                Variant::Subtle,
                Size::Medium,
            );
            guest.set_sensitive(!busy);
            self.link(&guest, View::Home);
            form.append(&guest);
        }
        page.append(&form);
    }

    pub(super) fn cloud_home(self: &Rc<Self>, page: &gtk::Box, ids: Vec<usize>) {
        page.append(&heading("Tu música", 1));
        let cat = self.catalog.borrow();
        page.append(&label(
            &format!(
                "{} canciones · {} playlists · {} descargadas",
                ids.len(),
                cat.lists.len(),
                cat.downloaded.len()
            ),
            "secondary",
        ));
        let status = text(&self.cloud.status.borrow(), "secondary");
        page.append(&status);
        self.account_metrics(page);
        self.tiles(page, true);
        if !ids.is_empty() {
            page.append(&heading("Últimas canciones", 2));
            self.songs(page, ids.into_iter().take(12).collect());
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

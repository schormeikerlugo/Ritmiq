use super::{
    remote::Session,
    social::{Action, Community, Person, Shared},
    store::Result,
    *,
};
use gtk::gio;
use ui::{Size, Variant};
use uuid::Uuid;

pub(super) fn detail(icon: Icon, title: &str, subtitle: &str) -> gtk::Box {
    let line = row(12);
    line.add_css_class("person-row");
    let badge = icon.image(19);
    badge.add_css_class("person-icon");
    badge.set_valign(Align::Center);
    line.append(&badge);
    let labels = column(3);
    labels.set_valign(Align::Center);
    labels.append(&text(title, "track-title"));
    if !subtitle.is_empty() {
        labels.append(&text(subtitle, "secondary"));
    }
    line.append(&labels);
    line
}
pub(super) fn button(title: &str, icon: Icon) -> gtk::Button {
    ui::button(title, Some(icon), Variant::Subtle, Size::Small)
}
pub(super) fn note(parent: &gtk::Box, message: &str) {
    let l = label(message, "secondary");
    l.set_wrap(true);
    l.set_wrap_mode(pango::WrapMode::WordChar);
    l.set_max_width_chars(44);
    parent.append(&l);
}
pub(super) fn field(parent: &gtk::Box, title: &str, value: &str, limit: i32) -> gtk::Entry {
    let entry = gtk::Entry::builder()
        .placeholder_text(title)
        .text(value)
        .max_length(limit)
        .hexpand(true)
        .css_classes(["social-field"])
        .build();
    entry.update_property(&[Property::Label(title)]);
    parent.append(&entry);
    entry
}
impl Shell {
    pub(super) fn watch_people(self: &Rc<Self>) {
        if *self.view.borrow() != View::Friends || self.demo {
            self.social.live.take();
            return;
        }
        let Some(api) = self.cloud.session.borrow().clone() else {
            return;
        };
        if self.social.live.borrow().is_some() || api.realtime_url().is_err() {
            return;
        }
        self.social.live.replace(Some(live::Link::open(api, None)));
        let epoch = self.cloud.epoch.get();
        let weak = Rc::downgrade(self);
        let mut pending = false;
        let mut last = std::time::Instant::now();
        let watch = self.social.watch.get().wrapping_add(1);
        self.social.watch.set(watch);
        glib::timeout_add_local(std::time::Duration::from_secs(1), move || {
            let Some(s) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if s.social.watch.get() != watch
                || s.cloud.epoch.get() != epoch
                || *s.view.borrow() != View::Friends
            {
                return glib::ControlFlow::Break;
            }
            let disconnected = {
                let state = s.social.live.borrow();
                let Some(link) = state.as_ref() else {
                    return glib::ControlFlow::Break;
                };
                loop {
                    match link.events.try_recv() {
                        Ok(live::Event::Refresh) => pending = true,
                        Ok(_) => {}
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => break true,
                        Err(std::sync::mpsc::TryRecvError::Empty) => break false,
                    }
                }
            };
            if disconnected {
                s.social.live.take();
                let retry = Rc::downgrade(&s);
                glib::timeout_add_seconds_local_once(10, move || {
                    if let Some(s) = retry.upgrade()
                        && s.social.watch.get() == watch
                        && s.cloud.epoch.get() == epoch
                        && *s.view.borrow() == View::Friends
                    {
                        s.watch_people();
                        if !s.social.busy.get() && s.social.tab.get() != 2 {
                            s.refresh_people();
                        }
                    }
                });
                return glib::ControlFlow::Break;
            }
            if (pending || last.elapsed().as_secs() >= 60)
                && !s.social.busy.get()
                && s.social.tab.get() != 2
            {
                pending = false;
                last = std::time::Instant::now();
                s.refresh_people();
            }
            glib::ControlFlow::Continue
        });
    }
    // A reply belongs to a window and an account generation, even for the
    // same UUID after signing out and signing in again.
    pub(super) fn social_task<T: Send + 'static>(
        self: &Rc<Self>,
        work: impl FnOnce(Session) -> Result<T> + Send + 'static,
        apply: impl FnOnce(&Rc<Self>, T) + 'static,
    ) {
        let Some(session) = self.cloud.session.borrow().clone() else {
            return;
        };
        if self.social.busy.replace(true) {
            self.notify("Espera a que termine la operación.");
            return;
        }
        self.social.error.take();
        let epoch = self.cloud.epoch.get();
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || work(session)).await;
            let Some(s) = weak.upgrade() else { return };
            if epoch != s.cloud.epoch.get() {
                return;
            }
            s.social.busy.set(false);
            match result.unwrap_or_else(|_| Err("No se pudo completar la operación.".into())) {
                Ok(value) => apply(&s, value),
                Err(e) => {
                    s.notify(&e);
                    s.social.error.replace(e);
                    if *s.view.borrow() == View::Profile && s.social.profile.borrow().is_some() {
                        return;
                    }
                }
            }
            if matches!(
                *s.view.borrow(),
                View::Friends
                    | View::ShareList(_)
                    | View::ShareTrack(_)
                    | View::Jam
                    | View::Profile
            ) {
                s.page(false);
            }
        });
    }

    fn refresh_people(self: &Rc<Self>) {
        self.social_task(
            |api| api.community(),
            |s, data| {
                s.social.data.replace(Some(data));
            },
        );
    }
    fn refresh_profile(self: &Rc<Self>) {
        self.social_task(
            |api| api.profile(),
            |s, p| {
                if p.show_activity != Some(true) {
                    s.hide_presence();
                }
                s.social.profile.replace(Some(p));
                s.account();
            },
        );
    }
    fn act(self: &Rc<Self>, action: Action) {
        let shared = matches!(action, Action::Share(..));
        self.social_task(
            move |api| api.send_action(action),
            move |s, ()| {
                s.notify(if shared {
                    "Música enviada."
                } else {
                    "Cambio confirmado."
                });
                s.social.data.take();
                s.social.results.borrow_mut().clear();
                if shared && matches!(*s.view.borrow(), View::ShareList(_) | View::ShareTrack(_)) {
                    s.back();
                }
                if matches!(*s.view.borrow(), View::Friends) {
                    s.refresh_people();
                }
            },
        );
    }
    fn action(self: &Rc<Self>, parent: &gtk::Box, icon: Icon, title: &str, action: Action) {
        let b = ui::icon_button(icon, title);
        self.click(&b, move |s| s.act(action.clone()));
        parent.append(&b);
    }
    pub(super) fn social_page(self: &Rc<Self>, page: &gtk::Box, view: &View) {
        let Some(owner) = self.cloud.session.borrow().as_ref().map(|s| s.owner) else {
            self.account_page(page);
            return;
        };
        page.set_spacing(12);
        let profile = *view == View::Profile;
        let sharing = matches!(view, View::ShareTrack(_) | View::ShareList(_));
        if !sharing {
            page.add_css_class(if profile { "profile-page" } else { "friends" });
            let inset = ((self.layout.get().center - if profile { 750 } else { 1120 }) / 2).max(0);
            page.set_margin_start(inset);
            page.set_margin_end(inset);
        }
        let top = row(8);
        let title = heading(
            if profile {
                "Mi perfil"
            } else if sharing {
                "Compartir con amigo"
            } else {
                "Amigos"
            },
            2,
        );
        title.set_hexpand(true);
        top.append(&title);
        if !profile && !sharing {
            let me = ui::icon_button(Icon::User, "Mi perfil");
            self.link(&me, View::Profile);
            top.append(&me);
        }
        let refresh = ui::icon_button(Icon::RefreshCw, "Actualizar");
        self.click(&refresh, move |s| {
            if profile {
                s.refresh_profile()
            } else {
                s.refresh_people()
            }
            s.page(false);
        });
        if !sharing {
            top.append(&refresh);
        }
        page.append(&top);
        if !profile && !sharing {
            let banner = detail(
                Icon::Radio,
                "Escuchen juntos",
                "Sincroniza la música con tus amigos",
            );
            banner.add_css_class("jam-banner");
            let jam = ui::button(
                if self.in_jam() {
                    "Ver Jam"
                } else {
                    "Iniciar Jam"
                },
                None,
                Variant::Primary,
                Size::Small,
            );
            jam.add_css_class("pill");
            self.link(&jam, View::Jam);
            banner.append(&jam);
            page.append(&banner);
        }
        let missing = if profile {
            self.social.profile.borrow().is_none()
        } else {
            self.social.data.borrow().is_none()
        };
        if missing && self.social.error.borrow().is_empty() && !self.social.busy.get() {
            if profile {
                self.refresh_profile()
            } else {
                self.refresh_people()
            }
        }
        refresh.set_sensitive(!self.social.busy.get());
        if self.social.busy.get() {
            note(page, "Actualizando…");
        }
        if !self.social.error.borrow().is_empty() {
            note(page, &self.social.error.borrow());
        }
        if profile {
            if let Some(person) = self.social.profile.borrow().as_ref() {
                self.profile_form(page, person);
            }
            return;
        }
        let data = self.social.data.borrow();
        let Some(data) = data.as_ref() else { return };
        if sharing {
            self.share_form(page, view, data);
            return;
        }
        let tab = self.social.tab.get();
        let weak = Rc::downgrade(self);
        let compact = self.layout.get().center < 620;
        const ORDER: [usize; 5] = [0, 4, 1, 2, 3];
        let unread = data.notices.iter().filter(|n| n.read_at.is_none()).count();
        let feed = if unread > 0 {
            format!("Actividad · {unread}")
        } else {
            "Actividad".into()
        };
        let tabs = ui::segments(
            &[
                ("Amigos", Icon::Users),
                (&feed, Icon::Bell),
                (
                    if compact { "Peticiones" } else { "Solicitudes" },
                    Icon::UserPlus,
                ),
                ("Buscar", Icon::Search),
                (if compact { "Bandeja" } else { "Compartido" }, Icon::Inbox),
            ],
            ORDER.iter().position(|&i| i == tab).unwrap_or_default(),
            move |i| {
                if let Some(s) = weak.upgrade() {
                    s.social.tab.set(ORDER[i]);
                    s.page(true);
                }
            },
        );
        tabs.add_css_class("social-tabs");
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Automatic)
            .vscrollbar_policy(PolicyType::Never)
            .child(&tabs)
            .build();
        page.append(&scroll);
        match tab {
            1 => self.requests_page(page, data, owner),
            2 => self.find_page(page),
            3 => self.inbox_page(page, data),
            4 => {
                if data.notices.is_empty() && data.listening.is_empty() {
                    note(page, "Ningún amigo está escuchando música ahora.");
                }
                for n in &data.notices {
                    let who = n.actor_id.as_ref().map_or("Ritmiq", |id| data.name(id));
                    let title = if n.kind == "playlist_pulled" {
                        let list = n.data["playlistName"].as_str().unwrap_or("tu playlist");
                        format!("{who} guardó {list}")
                    } else {
                        format!("Actividad de {who}")
                    };
                    let date = glib::DateTime::from_iso8601(&n.created_at, None)
                        .and_then(|d| d.to_local())
                        .and_then(|d| d.format("%d/%m/%Y · %H:%M"))
                        .map_or_else(|_| String::new(), Into::into);
                    let line = detail(Icon::Bell, &title, &date);
                    line.set_tooltip_text(Some(&title));
                    if let Some(key) = n.data["playlistId"]
                        .as_str()
                        .and_then(|id| Uuid::parse_str(id).ok())
                        && let Some((&index, _)) = self
                            .catalog
                            .borrow()
                            .lists
                            .iter()
                            .find(|(_, l)| l.key == key)
                    {
                        let open = ui::icon_button(Icon::ListMusic, "Abrir playlist");
                        self.link(&open, View::Playlist(index));
                        line.append(&open);
                    }
                    if n.read_at.is_none() {
                        line.add_css_class("unread");
                        self.action(
                            &line,
                            Icon::Check,
                            "Marcar aviso como leído",
                            Action::ReadNotice(n.id),
                        );
                    }
                    page.append(&line);
                }
                if !data.listening.is_empty() {
                    page.append(&heading("Escuchando ahora", 2));
                }
                for p in &data.friends {
                    if let Some(active) = data.listening.get(&p.user_id) {
                        page.append(&self.person_line(p, active, true));
                    }
                }
            }
            _ => {
                let unread = data.items.iter().filter(|i| i.read_at.is_none()).count();
                let count = data.friends.len();
                let pending = data
                    .requests
                    .iter()
                    .filter(|r| r.addressee == owner)
                    .count()
                    + data.invites.len();
                let people = if count == 1 { "amigo" } else { "amigos" };
                let requests = if pending == 1 {
                    "solicitud"
                } else {
                    "solicitudes"
                };
                note(
                    page,
                    &format!("{count} {people} · {pending} {requests} · {unread} sin leer"),
                );
                if data.friends.is_empty() {
                    note(
                        page,
                        "Busca a alguien por su @usuario o correo para enviarle una solicitud.",
                    );
                }
                for person in &data.friends {
                    let id = person.user_id;
                    let active = data.listening.get(&id);
                    let caption = active
                        .map_or_else(|| person.handle(), |t| format!("Escuchando ahora · {t}"));
                    let line = self.person_line(person, &caption, active.is_some());
                    let lists = ui::icon_button(Icon::ListMusic, "Ver playlists compartidas");
                    let owner_name = person.name().to_owned();
                    self.click(&lists, move |s| s.friend_lists(id, owner_name.clone()));
                    line.append(&lists);
                    if let Some(room) = self.hosted_room() {
                        self.action(
                            &line,
                            Icon::Radio,
                            "Invitar a la Jam",
                            Action::Invite(id, room),
                        );
                    }
                    let remove = ui::icon_button(Icon::UserMinus, "Eliminar amistad");
                    let title = format!("¿Eliminar a {} de tus amigos?", person.name());
                    self.click(&remove, move |s| {
                        let weak = Rc::downgrade(s);
                        let epoch = s.cloud.epoch.get();
                        ui::confirm(&s.root, "Eliminar amistad", &title, "Eliminar", move || {
                            if let Some(s) = weak.upgrade()
                                && epoch == s.cloud.epoch.get()
                            {
                                s.act(Action::Remove(id));
                            }
                        });
                    });
                    line.append(&remove);
                    page.append(&line);
                }
            }
        }
    }
    fn friend_lists(self: &Rc<Self>, id: Uuid, owner_name: String) {
        self.social_task(
            move |api| {
                api.post::<serde_json::Value>(
                    "functions/v1/get-profile-playlists",
                    serde_json::json!({"ownerId":id}),
                )
            },
            move |s, data| {
                let Some((win, body)) = s.form_window("Playlists compartidas") else {
                    return;
                };
                body.append(&text(&owner_name, "track-title"));
                let list = column(8);
                for p in data["playlists"].as_array().into_iter().flatten() {
                    let name = p["name"].as_str().unwrap_or("Compartida").to_owned();
                    let tracks = p["tracks"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(search::item)
                        .collect::<Vec<_>>();
                    let line = detail(
                        Icon::ListMusic,
                        &name,
                        &format!("{} canciones", tracks.len()),
                    );
                    let b = ui::icon_button(Icon::Plus, "Guardar copia en mi biblioteca");
                    b.set_sensitive(!tracks.is_empty());
                    s.click(
                        &b,
                        glib::clone!(
                            #[weak]
                            win,
                            move |s| {
                                win.close();
                                s.confirm_import(None, tracks.clone(), Some(name.clone()), false);
                            }
                        ),
                    );
                    line.append(&b);
                    list.append(&line);
                }
                if list.first_child().is_none() {
                    note(&list, "Este perfil no tiene playlists visibles.");
                }
                let scroller = scroll("shared-lists");
                scroller.set_min_content_height(260);
                scroller.set_child(Some(&list));
                body.append(&scroller);
                win.present();
            },
        );
    }

    fn person_line(&self, person: &Person, caption: &str, active: bool) -> gtk::Box {
        let line = row(12);
        line.add_css_class("friend-row");
        if active {
            line.add_css_class("listening");
        }
        if let Some(image) = person
            .avatar_url
            .as_deref()
            .and_then(|u| self.stored_picture(u, "avatars", 42))
        {
            image.add_css_class("avatar");
            line.append(&image);
        } else {
            let initial = person
                .name()
                .chars()
                .next()
                .unwrap_or('R')
                .to_uppercase()
                .to_string();
            let avatar = label(&initial, "initial");
            avatar.set_xalign(0.5);
            avatar.set_size_request(42, 42);
            avatar.set_valign(Align::Center);
            line.append(&avatar);
        }
        let info = column(3);
        info.set_valign(Align::Center);
        info.append(&text(person.name(), "track-title"));
        if active {
            info.append(&text(&person.handle(), "secondary"));
        }
        info.append(&text(
            caption,
            if active {
                "playing-caption"
            } else {
                "secondary"
            },
        ));
        line.append(&info);
        line
    }

    fn requests_page(self: &Rc<Self>, page: &gtk::Box, d: &Community, owner: Uuid) {
        if d.requests.is_empty() && d.invites.is_empty() {
            note(page, "No tienes solicitudes ni invitaciones pendientes.");
        }
        for invite in &d.invites {
            let line = detail(
                Icon::Radio,
                d.name(&invite.sender_id),
                "Invitación a una Jam",
            );
            let accept = button("Unirme", Icon::Headphones);
            let (id, code) = (invite.id, invite.code.clone());
            self.click(&accept, move |s| s.join_jam(Some(code.clone()), Some(id)));
            line.append(&accept);
            self.action(
                &line,
                Icon::X,
                "Rechazar invitación",
                Action::Answer(id, false),
            );
            page.append(&line);
        }
        for req in &d.requests {
            let incoming = req.addressee == owner;
            let other = if incoming {
                req.requester
            } else {
                req.addressee
            };
            let line = detail(
                Icon::UserPlus,
                d.name(&other),
                if incoming {
                    "Solicitud recibida"
                } else {
                    "Solicitud enviada"
                },
            );
            if incoming {
                self.action(
                    &line,
                    Icon::Check,
                    "Aceptar solicitud",
                    Action::Respond(req.id, true),
                );
                self.action(
                    &line,
                    Icon::X,
                    "Rechazar solicitud",
                    Action::Respond(req.id, false),
                );
            } else {
                self.action(&line, Icon::X, "Cancelar solicitud", Action::Cancel(req.id));
            }
            page.append(&line);
        }
    }
    fn find_page(self: &Rc<Self>, page: &gtk::Box) {
        let bar = row(8);
        let search = field(
            &bar,
            "@usuario o correo electrónico",
            &self.social.query.borrow(),
            254,
        );
        let go = button("Buscar", Icon::Search);
        search.connect_activate(glib::clone!(
            #[weak]
            go,
            move |_| go.emit_clicked()
        ));
        self.click(&go, move |s| {
            let q = search.text().trim().to_owned();
            if q.chars().count() < 2 {
                s.notify("Escribe al menos dos caracteres.");
                return;
            }
            s.social.query.replace(q.clone());
            s.social_task(
                move |api| api.find_people(&q),
                |s, results| {
                    s.social.results.replace(results);
                },
            );
        });
        bar.append(&go);
        page.append(&bar);
        let results = self.social.results.borrow();
        if !self.social.query.borrow().is_empty() && results.is_empty() {
            note(page, "Sin resultados.");
        }
        for p in results.iter() {
            let line = self.person_line(p, &p.handle(), false);
            match p.status.as_deref() {
                Some("none") => self.action(
                    &line,
                    Icon::UserPlus,
                    "Enviar solicitud",
                    Action::Send(p.user_id),
                ),
                Some("accepted") => line.append(&label("Amigos", "secondary")),
                _ => line.append(&label("Pendiente", "secondary")),
            }
            page.append(&line);
        }
    }
    fn share_form(self: &Rc<Self>, page: &gtk::Box, view: &View, d: &Community) {
        let Some((title, body)) = self.catalog.borrow().share_body(view) else {
            note(
                page,
                "La selección no contiene canciones de la cuenta que se puedan compartir.",
            );
            return;
        };
        if let View::ShareTrack(i) = *view {
            let preview = self.track(i, 44);
            preview.add_css_class("share-preview");
            page.append(&preview);
        } else {
            page.append(&detail(
                Icon::ListMusic,
                &title,
                "Se excluyen los archivos locales.",
            ));
        }
        let message = field(page, "Mensaje opcional", "", 280);
        page.append(&label("ENVIAR A", "eyebrow"));
        if d.friends.is_empty() {
            note(page, "Añade un amigo para poder enviarle música.");
        }
        for p in &d.friends {
            let line = self.person_line(p, &p.handle(), false);
            let send = button("Enviar", Icon::Send);
            let (id, body, message) = (p.user_id, body.clone(), message.clone());
            self.click(&send, move |s| {
                s.act(Action::Share(body.clone(), id, message.text().into()))
            });
            line.append(&send);
            page.append(&line);
        }
    }
    fn inbox_page(self: &Rc<Self>, page: &gtk::Box, d: &Community) {
        if d.items.is_empty() {
            note(page, "Aquí aparecerá la música que te envíen tus amigos.");
        }
        for item in &d.items {
            let tracks = item.tracks();
            let title = item
                .playlist_name
                .as_deref()
                .or_else(|| tracks.first().map(|t| t.title.as_str()))
                .unwrap_or("Contenido no disponible");
            let mut caption = if tracks.len() == 1 {
                format!("{} · 1 canción", d.name(&item.sender_id))
            } else {
                format!("{} · {} canciones", d.name(&item.sender_id), tracks.len())
            };
            if let Some(message) = &item.message {
                caption.push_str(&format!(" · {message}"));
            }
            let line = detail(
                if item.kind == "playlist" {
                    Icon::ListMusic
                } else {
                    Icon::Music
                },
                title,
                &caption,
            );
            line.set_tooltip_text(Some(&caption));
            if item.read_at.is_none() {
                self.action(
                    &line,
                    Icon::Check,
                    "Marcar como leído",
                    Action::Read(item.id),
                );
            }
            let ids = tracks
                .iter()
                .filter_map(|t| self.catalog.borrow().by_video(&t.yt_id))
                .collect::<Vec<_>>();
            if !ids.is_empty() {
                let play = ui::icon_button(
                    Icon::Play,
                    &format!("Reproducir {} canciones disponibles", ids.len()),
                );
                self.click(&play, move |s| s.play(ids.clone(), 0));
                line.append(&play);
            }
            if !tracks.is_empty() && item.saved_at.is_none() {
                let save = ui::icon_button(Icon::Plus, "Guardar en mi biblioteca");
                let (id, name) = (item.id, item.playlist_name.clone());
                self.click(&save, move |s| {
                    s.confirm_import(Some(id), tracks.clone(), name.clone(), false)
                });
                line.append(&save);
            }
            page.append(&line);
        }
    }
    pub(super) fn confirm_import(
        self: &Rc<Self>,
        id: Option<Uuid>,
        tracks: Vec<Shared>,
        name: Option<String>,
        play: bool,
    ) {
        self.import_then(
            id,
            tracks,
            name,
            if play {
                search::After::Play
            } else {
                search::After::Save
            },
        );
    }

    pub(super) fn import_then(
        self: &Rc<Self>,
        id: Option<Uuid>,
        tracks: Vec<Shared>,
        name: Option<String>,
        after: search::After,
    ) {
        if tracks.is_empty() || !tracks.iter().all(Shared::valid) {
            self.notify("No hay canciones válidas para guardar.");
            return;
        }
        let hint = if name.is_some() {
            " La playlist se guarda en este equipo hasta que la publiques."
        } else {
            ""
        };
        let weak = Rc::downgrade(self);
        let epoch = self.cloud.epoch.get();
        ui::confirm(
            &self.root,
            "Guardar música",
            &format!(
                "Se añadirán a tu biblioteca de Supabase las canciones que te falten de esta selección ({}).{hint}",
                tracks.len()
            ),
            after.caption(),
            move || {
                let Some(s) = weak.upgrade() else { return };
                if s.cloud.epoch.get() != epoch {
                    return;
                }
                let (tracks, name) = (tracks.clone(), name.clone());
                if s.cloud.busy.get() {
                    s.notify("Espera a que se sincronice la biblioteca.");
                    return;
                }
                let revision = s.player.borrow().revision;
                s.social_task(move|api|{
                let base=glib::user_config_dir().join("@ritmiq/desktop");
                let mut snapshot=api.fetch(&base)?;
                let mut known:std::collections::HashSet<_>=snapshot.songs.iter().filter_map(|t|t.yt_id.clone()).collect();
                let new=tracks.iter().filter(|t|known.insert(t.yt_id.clone())).map(|t|serde_json::json!({
                    "user_id":api.owner,"source":"youtube","yt_id":t.yt_id,"title":t.title,"artist":t.artist,"duration_seconds":t.duration_seconds,
                    "cover_url":format!("https://i.ytimg.com/vi/{}/hqdefault.jpg",t.yt_id)
                })).collect::<Vec<_>>();
                if !new.is_empty(){
                    let inserted=api.insert_tracks(&new)?;
                    if inserted.len()!=new.len(){return Err("Revisa la sincronización de tus canciones.".into())}
                    snapshot.songs.extend(inserted);
                }
                Ok((snapshot,tracks,name))
            },move|s,(snapshot,tracks,name)|{
                let mut c=s.catalog.borrow().clone();
                if let Err(e)=c.merge(snapshot,false){s.notify(&e);return;}
                let mut ids=Vec::new();
                for t in tracks {
                    if let Some((&idx,_))=c.cloud.tracks.iter().find(|(_,i)|i.yt.as_ref()==Some(&t.yt_id)){
                        c.library.insert(idx);
                        ids.push(idx);
                    }
                }
                if ids.is_empty(){s.notify("Actualiza tu biblioteca para comprobar el resultado.");return;}
                let mut list=None;
                if let Some(name)=name{
                    let base:String=name.trim().chars().take(64).collect();
                    let mut title=if base.is_empty(){"Compartida".into()}else{base.clone()};
                    let mut suffix=1;
                    while c.lists.values().any(|l|model::fold(&l.title)==model::fold(&title)){suffix+=1;title=format!("{base} ({suffix})");}
                    match c.edit(None,&title,None,&ids){Ok(i)=>list=Some(i),Err(e)=>{s.notify(e);return;}}
                }
                s.catalog.replace(c);
                if let Err(e)=s.checkpoint(None){s.notify(&e);return;}
                s.navigation();
                let Some(id)=id else{
                    if let Some(i)=list{s.navigate(View::Playlist(i));}else{s.page(false);}
                    match after{
                        search::After::Play if revision==s.player.borrow().revision=>s.play(ids,0),
                        search::After::Like=>{s.catalog.borrow_mut().add(FAVORITES,&ids);s.persist();s.page(false);s.update_transport();s.notify("Añadida a Favoritas.");}
                        search::After::Download=>s.transfer_batch(&ids,false),
                        _=>s.notify("Guardado en tu biblioteca.")
                    }
                    return;
                };
                s.social_task(move|api|if api.mark_shared(id,true)?{api.community()}else{Err("No se pudo marcar el envío.".into())},|s,d|{
                    s.social.data.replace(Some(d));s.notify("Guardado en tu biblioteca.");
                });
            });
            },
        );
    }
    fn profile_form(self: &Rc<Self>, page: &gtk::Box, p: &Person) {
        let form = column(10);
        form.add_css_class("account-form");
        let photos = row(8);
        photos.append(&self.avatar(48));
        let upload = button("Cambiar foto", Icon::Pencil);
        self.click(&upload, |s| s.select_picture(None));
        photos.append(&upload);
        if p.avatar_url.is_some() {
            let remove = button("Quitar", Icon::Trash2);
            self.click(&remove, |s| s.confirm_picture(None, None));
            photos.append(&remove);
        }
        form.append(&photos);
        form.append(&detail(Icon::User, p.name(), &p.handle()));
        form.append(&label("Nombre público", "secondary"));
        let name = field(
            &form,
            "Nombre",
            p.display_name.as_deref().unwrap_or_default(),
            60,
        );
        form.append(&label("Usuario", "secondary"));
        let handle = field(
            &form,
            "Usuario",
            p.username.as_deref().unwrap_or_default(),
            24,
        );
        form.append(&label("Biografía", "secondary"));
        let bio = field(
            &form,
            "Biografía",
            p.bio.as_deref().unwrap_or_default(),
            200,
        );
        let privacy = row(8);
        privacy.append(&text("Mostrar actividad a mis amigos", "secondary"));
        let visible = ui::switch("Mostrar actividad a mis amigos");
        visible.set_active(p.show_activity.unwrap_or(false));
        privacy.append(&visible);
        form.append(&privacy);
        let save = ui::button(
            "Guardar perfil",
            Some(Icon::Check),
            Variant::Primary,
            Size::Medium,
        );
        self.click(&save, move |s| {
            let fields = (
                handle.text().to_string(),
                name.text().to_string(),
                bio.text().to_string(),
                visible.is_active(),
            );
            s.social_task(
                move |api| api.update_profile(fields.0, fields.1, fields.2, fields.3),
                |s, p| {
                    if p.show_activity != Some(true) {
                        s.hide_presence();
                    }
                    s.social.profile.replace(Some(p));
                    s.account();
                    s.notify("Perfil actualizado.");
                },
            );
        });
        form.append(&save);
        page.append(&form);
    }
}
#[cfg(test)]
#[path = "../../examples/common/mod.rs"]
pub(super) mod capture;

#[cfg(test)]
impl Shell {
    pub(super) fn exercise_social_views(self: &Rc<Self>, owner: Uuid) {
        use serde_json::json;
        let friend = Uuid::new_v4();
        let p: Person = serde_json::from_value(
            json!({"user_id":friend,"username":"luna","display_name":"Luna Díaz"}),
        )
        .unwrap();
        let mut d = Community::default();
        d.friends.push(p.clone());
        d.people.insert(friend, p.clone());
        d.listening.insert(friend, "Horizonte · Jardín Azul".into());
        d.notices.push(serde_json::from_value(json!({"id":Uuid::new_v4(),"actor_id":friend,"type":"playlist_pulled","data":{"playlistName":"Ruta nocturna"},"created_at":"2026-12-30T12:15:00Z"})).unwrap());
        for (username, display) in [
            ("mara", "Mara Sol"),
            ("nico", "Nico Vera"),
            ("noa", "Noa Peña"),
        ] {
            let id = Uuid::new_v4();
            let person: Person = serde_json::from_value(
                json!({"user_id":id,"username":username,"display_name":display}),
            )
            .unwrap();
            d.people.insert(id, person.clone());
            d.friends.push(person);
        }
        d.requests.push(
            serde_json::from_value(
                json!({"id":Uuid::new_v4(),"requester":friend,"addressee":owner}),
            )
            .unwrap(),
        );
        d.invites.push(
            serde_json::from_value(json!({"id":Uuid::new_v4(),"sender_id":friend,"code":"AB12CD"}))
                .unwrap(),
        );
        d.items.push(serde_json::from_value(json!({"id":Uuid::new_v4(),"sender_id":friend,"kind":"track","yt_id":"demo0000000","title":"Muestra","artist":"Prueba"})).unwrap());
        self.social.data.replace(Some(d));
        self.social.profile.replace(Some(serde_json::from_value(json!({"user_id":owner,"username":"alex","display_name":"Alex Ríos","bio":"Música para viajar","show_activity":true})).unwrap()));
        self.social.results.replace(vec![p]);
        self.social.query.replace("luna".into());
        if let Some(out) = std::env::var_os("RITMIQ_SOCIAL_CAPTURES") {
            let out = std::path::PathBuf::from(out);
            std::fs::create_dir_all(&out).unwrap();
            self.root.set_size_request(1280, 800);
            theme::reduce_motion(&self.root, true);
            self.account();
            self.mock_history();
            let original = self.catalog.borrow().clone();
            {
                let mut c = self.catalog.borrow_mut();
                for (i, t) in c.media.iter_mut().take(TRACKS.len()).enumerate() {
                    t.art = TRACKS[i].art;
                    t.title = TRACKS[i].title.into();
                    t.artist = TRACKS[i].artist.into();
                }
                for (i, (title, _)) in model::LISTS.iter().enumerate() {
                    if let Some(l) = c.lists.get_mut(&i) {
                        l.title = (*title).into();
                        l.art = (i > 0).then_some(i + 9);
                    }
                }
            }
            self.navigate(View::Friends);
            let win = gtk::Window::builder()
                .decorated(false)
                .child(&self.root)
                .build();
            win.present();
            capture::settle(&self.root);
            for (file, view, mode) in [
                ("account-home", View::Home, Theme::Dark),
                ("account-home-light", View::Home, Theme::Light),
                ("friends", View::Friends, Theme::Dark),
                ("profile", View::Profile, Theme::Light),
                ("jam", View::Jam, Theme::Dark),
                ("settings", View::Settings, Theme::Dark),
                ("stats", View::Stats, Theme::Dark),
                ("history", View::History, Theme::Dark),
                ("share", View::ShareTrack(0), Theme::Dark),
                ("guide", View::Welcome(0), Theme::Dark),
                ("guide-friends", View::Welcome(3), Theme::Light),
                (
                    "trophy",
                    View::Award {
                        hours: false,
                        value: 14,
                    },
                    Theme::Dark,
                ),
                (
                    "hours",
                    View::Award {
                        hours: true,
                        value: 10,
                    },
                    Theme::Light,
                ),
                (
                    "legend",
                    View::Award {
                        hours: false,
                        value: 365,
                    },
                    Theme::Dark,
                ),
            ] {
                self.navigate(view);
                theme::set(&self.root, mode);
                capture::settle(&self.root);
                capture::snapshot(&self.root, out.join(format!("{file}.png"))).unwrap();
            }
            win.set_child(gtk::Widget::NONE);
            win.destroy();
            self.catalog.replace(original);
        }
        for width in [940, 1280, 1920] {
            self.reflow(width, 800, false);
            for view in [
                View::Friends,
                View::Profile,
                View::Jam,
                View::ShareTrack(0),
                View::ShareList(1),
                View::Welcome(0),
                View::Award {
                    hours: true,
                    value: 50,
                },
                View::Settings,
                View::Stats,
            ] {
                self.navigate(view.clone());
                if view == View::Welcome(0) {
                    for i in 1..6 {
                        self.view.replace(View::Welcome(i));
                        self.page(false);
                        assert!(self.modal.is_visible());
                    }
                    self.back();
                    assert_eq!(self.option_value("welcome-v1").as_deref(), Some("done"));
                    continue;
                }
                if view == View::Friends {
                    for i in 0..5 {
                        self.social.tab.set(i);
                        self.page(false);
                        assert!(!self.social.busy.get());
                    }
                }
                let min = self
                    .main
                    .child()
                    .unwrap()
                    .measure(gtk::Orientation::Horizontal, -1)
                    .0;
                assert!(
                    min <= self.layout.get().center,
                    "{view:?}: {min} > {}",
                    self.layout.get().center
                );
            }
        }
        self.theme.set(Theme::System);
        self.reduced.set(true);
        self.set_volume(34);
        self.save_appearance();
        assert_eq!(
            self.cloud.store.borrow().as_ref().unwrap().appearance(),
            Some(("system".into(), true, 34, 34))
        );
    }
}

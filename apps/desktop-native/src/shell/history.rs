//! Recent account events, including snapshots of tracks no longer in the library.
use super::*;
use gtk::{
    gio,
    glib::{DateTime, TimeZone},
};
use serde::Deserialize;

#[derive(Default)]
pub(super) struct Recent {
    rows: RefCell<Option<Rc<Vec<Record>>>>,
    busy: Cell<bool>,
    failed: Cell<bool>,
    dirty: Cell<bool>,
}
impl Recent {
    pub fn reset(&self) {
        self.rows.take();
        self.busy.set(false);
        self.failed.set(false);
        self.dirty.set(false);
    }
    #[cfg(test)]
    pub fn fixture(&self) {
        self.rows.replace(Some(Rc::new(
            TRACKS
                .iter()
                .enumerate()
                .map(|(i, t)| Record {
                    title: Some(t.title.into()),
                    artist: Some(t.artist.into()),
                    track_id: None,
                    yt_id: Some(format!("demo{i:07}")),
                    played_at: format!("2026-12-30T12:{:02}:00Z", 59 - i),
                })
                .collect(),
        )));
    }
}
#[derive(Deserialize)]
struct Record {
    title: Option<String>,
    artist: Option<String>,
    track_id: Option<uuid::Uuid>,
    yt_id: Option<String>,
    played_at: String,
}
impl Record {
    fn title(&self) -> &str {
        self.title.as_deref().unwrap_or("Sin título")
    }
    fn artist(&self) -> &str {
        self.artist.as_deref().unwrap_or("Artista desconocido")
    }
    fn time(&self) -> Option<DateTime> {
        DateTime::from_iso8601(&self.played_at, None).ok()
    }
    fn matches(&self, query: &str, artist: Option<&str>, since: Option<&DateTime>) -> bool {
        artist.is_none_or(|a| a == self.artist())
            && since.is_none_or(|after| self.time().is_some_and(|t| t >= *after))
            && (query.is_empty()
                || model::fold(self.title()).contains(query)
                || model::fold(self.artist()).contains(query))
    }
}
impl Shell {
    pub(super) fn invalidate_history(self: &Rc<Self>) {
        let recent = &self.stats.recent;
        if recent.busy.get() {
            recent.dirty.set(true);
        } else if *self.view.borrow() == View::History {
            self.fetch_recent();
        } else {
            recent.rows.take();
            recent.failed.set(false);
        }
    }
    fn fetch_recent(self: &Rc<Self>) {
        let Some(api) = self.cloud.session.borrow().clone() else {
            return;
        };
        if self.stats.recent.busy.replace(true) {
            return;
        }
        self.stats.recent.failed.set(false);
        let epoch = self.cloud.epoch.get();
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || {
                if remote::Session::private_history() {
                    return api.cortex::<Vec<Record>>("history", serde_json::json!({}));
                }
                api.get::<Vec<Record>>(
                    "rest/v1/play_history",
                    &[
                        ("select", "track_id,yt_id,title,artist,played_at".into()),
                        ("user_id", social::eq(api.owner)),
                        ("order", "played_at.desc,id.desc".into()),
                        ("limit", "500".into()),
                    ],
                )
            })
            .await;
            let Some(s) = weak.upgrade() else { return };
            if epoch != s.cloud.epoch.get() {
                return;
            }
            s.stats.recent.busy.set(false);
            if s.stats.recent.dirty.replace(false) {
                s.invalidate_history();
                return;
            }
            match result {
                Ok(Ok(rows)) => {
                    s.stats.recent.rows.replace(Some(Rc::new(rows)));
                }
                _ => s.stats.recent.failed.set(true),
            }
            if *s.view.borrow() == View::History {
                s.page(false);
            }
        });
    }
    pub(super) fn history_page(self: &Rc<Self>, page: &gtk::Box) {
        page.set_spacing(12);
        let top = row(8);
        let title = heading("Historial", 1);
        title.set_hexpand(true);
        top.append(&title);
        let reload = ui::icon_button(Icon::RefreshCw, "Actualizar historial");
        self.click(&reload, |s| {
            s.fetch_recent();
            s.page(false);
        });
        top.append(&reload);
        page.append(&top);
        let recent = &self.stats.recent;
        let rows = recent.rows.borrow().clone();
        if rows.is_none() && !recent.failed.get() {
            self.fetch_recent();
        }
        reload.set_sensitive(!recent.busy.get());
        if recent.busy.get() {
            community::note(page, "Cargando historial…");
        }
        if recent.failed.get() {
            community::note(page, "No se pudo actualizar el historial.");
        }
        let Some(rows) = rows else { return };
        community::note(
            page,
            &format!("{} reproducciones recientes de tu cuenta.", rows.len()),
        );
        let search = ui::search("Buscar por título o artista…");
        page.append(&search);
        let filters = row(8);
        let period = gtk::DropDown::from_strings(&["Todo", "Hoy", "7 días", "30 días", "1 año"]);
        period.update_property(&[Property::Label("Período")]);
        let mut names: Vec<_> = rows.iter().map(Record::artist).collect();
        names.sort_unstable();
        names.dedup();
        names.insert(0, "Todos los artistas");
        let artist = gtk::DropDown::from_strings(&names);
        artist.update_property(&[Property::Label("Artista")]);
        artist.set_hexpand(true);
        let artist_box = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::External)
            .vscrollbar_policy(PolicyType::Never)
            .hexpand(true)
            .child(&artist)
            .build();
        filters.add_css_class("history-filters");
        filters.append(&period);
        filters.append(&artist_box);
        page.append(&filters);
        let body = column(0);
        page.append(&body);
        let weak = Rc::downgrade(self);
        let render = Rc::new(glib::clone!(
            #[weak]
            body,
            #[weak]
            search,
            #[weak]
            period,
            #[weak]
            artist,
            move || {
                let Some(s) = weak.upgrade() else { return };
                let tz = s.profile_zone();
                let query = model::fold(search.text().trim());
                let since = match period.selected() {
                    1..=4 => DateTime::now(&tz)
                        .and_then(|d| {
                            DateTime::new(&tz, d.year(), d.month(), d.day_of_month(), 0, 0, 0.)
                        })
                        .and_then(|day| {
                            day.add_days(1 - [0, 1, 7, 30, 365][period.selected() as usize])
                        })
                        .ok(),
                    _ => None,
                };
                let choice = artist
                    .selected_item()
                    .and_downcast::<gtk::StringObject>()
                    .filter(|_| artist.selected() > 0)
                    .map(|a| a.string());
                let ids = rows
                    .iter()
                    .enumerate()
                    .filter_map(|(i, t)| {
                        t.matches(&query, choice.as_deref(), since.as_ref())
                            .then_some(i)
                    })
                    .collect::<Vec<_>>();
                clear(&body);
                if ids.is_empty() {
                    community::note(&body, "No hay reproducciones con estos filtros.");
                    return;
                }
                let scroll = scroll("history-results");
                let rows = rows.clone();
                scroll.set_child(Some(&virtual_rows(&s, ids, move |s, &idx| {
                    s.event_row(&rows[idx], &tz)
                })));
                body.append(&scroll);
            }
        ));
        render();
        search.connect_changed(glib::clone!(
            #[strong]
            render,
            move |_| render()
        ));
        period.connect_selected_notify(glib::clone!(
            #[strong]
            render,
            move |_| render()
        ));
        artist.connect_selected_notify(move |_| render());
    }

    fn event_row(self: &Rc<Self>, t: &Record, tz: &TimeZone) -> gtk::Widget {
        let cat = self.catalog.borrow();
        let id = t
            .yt_id
            .as_deref()
            .and_then(|yt| cat.by_video(yt))
            .or_else(|| {
                cat.cloud.tracks.iter().find_map(|(&i, v)| {
                    (Some(v.id) == t.track_id && cat.library.contains(&i)).then_some(i)
                })
            });
        let row = if let Some(id) = id {
            self.track(id, 44)
        } else {
            community::detail(Icon::Music, t.title(), t.artist())
        };
        if let Some(time) = t
            .time()
            .and_then(|d| d.to_timezone(tz).ok())
            .and_then(|d| d.format("%d/%m/%y · %H:%M").ok())
        {
            row.append(&label(&time, "setting-sub"));
        }
        let b = gtk::Button::builder()
            .child(&row)
            .css_classes(["history-entry"])
            .build();
        if let Some(id) = id {
            name(&b, &format!("Reproducir {}", t.title()));
            self.click(&b, move |s| s.play(vec![id], 0));
        } else {
            b.set_sensitive(false);
            b.set_tooltip_text(Some("Ya no está en la biblioteca"));
        }
        b.upcast()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_intersects_date_artist_and_title() {
        let t = Record {
            title: Some("Órbita".into()),
            artist: Some("Luz".into()),
            played_at: "2026-11-02T03:59:59Z".into(),
            track_id: None,
            yt_id: None,
        };
        assert!(t.matches("orbita", Some("Luz"), None));
        assert!(!t.matches("", Some("Otro"), None));
        let midnight = DateTime::from_iso8601("2026-11-02T00:00:00-04:00", None).unwrap();
        assert!(!t.matches("luz", None, Some(&midnight)));
    }
}

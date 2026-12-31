//! Read the same account calendar and play history as the mobile client.
use super::{remote::Session, social::eq, store::Result, *};
use gtk::{
    gio,
    glib::{DateTime, TimeZone},
};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Stats {
    data: RefCell<Option<Summary>>,
    period: Cell<usize>,
    busy: Cell<bool>,
    error: RefCell<String>,
}
impl Stats {
    pub fn reset(&self) {
        self.data.take();
        self.error.take();
        self.period.set(0);
        self.busy.set(false);
    }
}
#[derive(Default, Deserialize)]
struct Streak {
    current_streak: u32,
    last_played_date: Option<String>,
}
#[derive(Deserialize)]
struct Play {
    yt_id: Option<String>,
    artist: Option<String>,
    duration_played_seconds: Option<u32>,
    duration_seconds: Option<u32>,
    played_at: String,
}
#[derive(Default)]
struct Summary {
    month: u32,
    days: u32,
    fulfilled: bool,
    count: usize,
    minutes: u32,
    tracks: Vec<(String, usize)>,
    artists: Vec<(String, usize)>,
}
fn rank(counts: HashMap<String, usize>) -> Vec<(String, usize)> {
    let mut list = counts.into_iter().collect::<Vec<_>>();
    list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    list.truncate(10);
    list
}
fn summarize(
    today: &DateTime,
    period: &DateTime,
    month: &DateTime,
    streak: Streak,
    plays: Vec<Play>,
) -> Summary {
    let mut tracks = HashMap::new();
    let mut artists = HashMap::new();
    let mut summary = Summary::default();
    let date = today.format("%F").unwrap();
    let yesterday = today.add_days(-1).unwrap().format("%F").unwrap();
    let last = streak.last_played_date.as_deref().unwrap_or_default();
    if last == date.as_str() || last == yesterday.as_str() {
        summary.days = streak.current_streak;
    }
    let mut month_seconds = 0u64;
    let mut seconds = 0u64;
    for play in plays {
        let Ok(at) = DateTime::from_iso8601(&play.played_at, None) else {
            continue;
        };
        if at >= *today {
            summary.fulfilled = summary.days > 0 && last == date.as_str();
        }
        let duration = play
            .duration_played_seconds
            .filter(|d| *d > 0)
            .or(play.duration_seconds)
            .unwrap_or_default()
            .min(86400) as u64;
        if at >= *month {
            month_seconds += duration;
        }
        if at < *period {
            continue;
        }
        seconds += duration;
        summary.count += 1;
        if let Some(yt) = play.yt_id {
            *tracks.entry(yt).or_default() += 1;
        }
        if let Some(artist) = play.artist.filter(|v| !v.is_empty()) {
            *artists.entry(artist).or_default() += 1;
        }
    }
    summary.month = (month_seconds / 60) as u32;
    summary.minutes = (seconds / 60) as u32;
    summary.tracks = rank(tracks);
    summary.artists = rank(artists);
    summary
}
impl Session {
    fn summary(&self, range: usize) -> Result<Summary> {
        #[derive(Deserialize)]
        struct Zone {
            timezone: Option<String>,
        }
        let user = eq(self.owner);
        let zones: Vec<Zone> = self.get(
            "rest/v1/profiles",
            &[("user_id", user.clone()), ("select", "timezone".into())],
        )?;
        let tz = TimeZone::new(Some(
            zones
                .first()
                .and_then(|z| z.timezone.as_deref())
                .unwrap_or("UTC"),
        ));
        let now = DateTime::now(&tz).map_err(|_| "Fecha no disponible.")?;
        let today = DateTime::new(&tz, now.year(), now.month(), now.day_of_month(), 0, 0, 0.)
            .map_err(|_| "Fecha no disponible.")?;
        let month = today
            .add_days(1 - today.day_of_month())
            .map_err(|_| "Mes no disponible.")?;
        let period = match range {
            0 => month.clone(),
            _ => today
                .add_days(1 - [0, 7, 30, 90, 365][range])
                .map_err(|_| "Período no disponible.")?,
        };
        let start = period
            .clone()
            .min(month.clone())
            .format_iso8601()
            .map_err(|_| "Fecha no disponible.")?;
        let streaks: Vec<Streak> = self.get(
            "rest/v1/user_streaks",
            &[
                ("user_id", user.clone()),
                ("select", "current_streak,last_played_date".into()),
            ],
        )?;
        let mut plays = Vec::new();
        loop {
            let rows: Vec<Play> = self.get(
                "rest/v1/play_history",
                &[
                    ("user_id", user.clone()),
                    ("order", "played_at.desc,id.desc".into()),
                    (
                        "select",
                        "yt_id,artist,duration_seconds,duration_played_seconds,played_at".into(),
                    ),
                    ("played_at", format!("gte.{start}")),
                    ("limit", "500".into()),
                    ("offset", plays.len().to_string()),
                ],
            )?;
            let last = rows.len() < 500;
            plays.extend(rows);
            if last {
                break;
            }
            if plays.len() >= 100_000 {
                return Err("Elige un período más corto.".into());
            }
        }
        Ok(summarize(
            &today,
            &period,
            &month,
            streaks.into_iter().next().unwrap_or_default(),
            plays,
        ))
    }
}
impl Shell {
    pub(super) fn load_stats(self: &Rc<Self>, range: usize) {
        let Some(api) = self.cloud.session.borrow().clone() else {
            return;
        };
        if self.stats.busy.replace(true) {
            return;
        }
        self.stats.error.take();
        let weak = Rc::downgrade(self);
        let epoch = self.cloud.epoch.get();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || api.summary(range)).await;
            let Some(s) = weak.upgrade() else { return };
            if epoch != s.cloud.epoch.get() {
                return;
            }
            s.stats.busy.set(false);
            match result {
                Ok(Ok(data)) => {
                    s.stats.data.replace(Some(data));
                    s.stats.period.set(range);
                }
                _ => {
                    s.stats
                        .error
                        .replace("No se pudo actualizar la actividad.".into());
                }
            }
            if matches!(*s.view.borrow(), View::Stats | View::Home) {
                s.page(false);
            }
        });
    }
    pub(super) fn account_metrics(self: &Rc<Self>, page: &gtk::Box) {
        if let Some(data) = self.stats.data.borrow().as_ref() {
            let month = Metric::Month {
                minutes: data.month,
            }
            .button();
            let streak = Metric::Streak {
                days: data.days,
                fulfilled: data.fulfilled,
            }
            .button();
            self.link(&month, View::Stats);
            self.link(&streak, View::Stats);
            if self.layout.get().center < 540 {
                page.append(&month);
                page.append(&streak);
            } else {
                page.append(&activity::pair(&month, &streak));
            }
        } else {
            let button = community::button("Tu actividad", Icon::TrendingUp);
            button.set_halign(Align::Start);
            self.link(&button, View::Stats);
            page.append(&button);
        }
    }
    pub(super) fn stats_page(self: &Rc<Self>, page: &gtk::Box) {
        let line = row(8);
        let title = heading("Tu actividad", 1);
        title.set_hexpand(true);
        line.append(&title);
        let reload = ui::icon_button(Icon::RefreshCw, "Actualizar actividad");
        self.click(&reload, |s| {
            s.load_stats(s.stats.period.get());
            s.page(false);
        });
        reload.set_sensitive(!self.stats.busy.get());
        line.append(&reload);
        page.append(&line);
        self.account_metrics(page);
        let select =
            gtk::DropDown::from_strings(&["Este mes", "7 días", "30 días", "90 días", "365 días"]);
        select.update_property(&[Property::Label("Período")]);
        select.set_selected(self.stats.period.get() as u32);
        select.set_sensitive(!self.stats.busy.get());
        let weak = Rc::downgrade(self);
        select.connect_selected_notify(move |dd| {
            if let Some(s) = weak.upgrade()
                && dd.selected() < 5
            {
                s.load_stats(dd.selected() as usize);
                s.page(false);
            }
        });
        page.append(&select);
        if self.stats.busy.get() {
            community::note(page, "Consultando el historial…");
        }
        if !self.stats.error.borrow().is_empty() {
            community::note(page, &self.stats.error.borrow());
        }
        if let Some(data) = self.stats.data.borrow().as_ref() {
            community::note(
                page,
                &format!(
                    "{} reproducciones · {} minutos registrados en la cuenta",
                    data.count, data.minutes
                ),
            );
            let catalog = self.catalog.borrow();
            let songs: Vec<_> = data
                .tracks
                .iter()
                .filter_map(|(yt, _)| catalog.by_video(yt))
                .collect();
            if !songs.is_empty() {
                page.append(&heading("Más escuchadas en tu biblioteca", 2));
                self.songs(page, songs);
            }
            if !data.artists.is_empty() {
                page.append(&heading("Artistas", 2));
            }
            for (artist, n) in &data.artists {
                page.append(&community::detail(
                    Icon::Headphones,
                    artist,
                    &format!("{n} reproducciones"),
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn account_day_and_month_respect_zone() {
        let today = DateTime::from_iso8601("2026-12-01T00:00:00-04:00", None).unwrap();
        let period = today.add_days(-6).unwrap();
        let plays = ["2026-12-01T03:59:00Z", "2026-12-01T04:05:00Z"].map(|at| Play {
            yt_id: Some("demo0000000".into()),
            artist: Some("Artista".into()),
            duration_seconds: Some(210),
            duration_played_seconds: Some(120),
            played_at: at.into(),
        });
        let s = summarize(
            &today,
            &period,
            &today,
            Streak {
                current_streak: 8,
                last_played_date: Some("2026-12-01".into()),
            },
            plays.into(),
        );
        assert_eq!((s.month, s.minutes, s.days, s.fulfilled), (2, 4, 8, true));
        assert_eq!(s.tracks[0].1, 2);
    }
}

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
    pub recent: history::Recent,
    rollover: RefCell<Option<glib::SourceId>>,
    data: RefCell<Option<Summary>>,
    period: Cell<usize>,
    busy: Cell<bool>,
    dirty: Cell<bool>,
    error: RefCell<String>,
}
impl Stats {
    pub fn reset(&self) {
        self.recent.reset();
        if let Some(source) = self.rollover.take() {
            source.remove();
        }
        self.data.take();
        self.error.take();
        self.period.set(0);
        self.busy.set(false);
        self.dirty.set(false);
    }
}
#[derive(Default, Deserialize)]
struct Streak {
    current_streak: u32,
    #[serde(default)]
    longest_streak: u32,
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
    today: String,
    zone: String,
    previous: bool,
    longest: u32,
    awards: Option<highlights::Awards>,
    offer: Option<highlights::Offer>,
    resume: Vec<String>,
    top_month: Vec<(String, usize)>,
    monthly_artists: Vec<(String, usize)>,
    unique_tracks: usize,
    unique_artists: usize,
    active_days: usize,
    daily: Vec<u32>,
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
    let mut top_month = HashMap::new();
    let mut monthly_artists = HashMap::new();
    let mut days = HashMap::<_, u32>::new();
    let cutoff = today.add_days(-29).unwrap();
    let mut summary = Summary::default();
    let date = today.format("%F").unwrap();
    let yesterday = today.add_days(-1).unwrap().format("%F").unwrap();
    let last = streak.last_played_date.as_deref().unwrap_or_default();
    summary.today = date.to_string();
    summary.zone = today.timezone().identifier().to_string();
    summary.previous = !last.is_empty() || streak.longest_streak > 0;
    summary.longest = streak.longest_streak;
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
        if at >= cutoff
            && let Some(yt) = play.yt_id.as_ref()
        {
            *top_month.entry(yt.clone()).or_default() += 1;
            if let Some(name) = play.artist.as_ref().filter(|a| !a.trim().is_empty()) {
                *monthly_artists.entry(name.clone()).or_default() += 1;
            }
            if summary.resume.len() < 8
                && !summary.resume.contains(yt)
                && let (Some(played), Some(length)) =
                    (play.duration_played_seconds, play.duration_seconds)
                && played >= 30
                && u64::from(played) * 5 < u64::from(length) * 4
            {
                summary.resume.push(yt.clone());
            }
        }
        if at < *period {
            continue;
        }
        seconds += duration;
        summary.count += 1;
        if let Ok(local) = at.to_timezone(&today.timezone()) {
            *days.entry(local.ymd()).or_default() += 1;
        }
        if let Some(yt) = play.yt_id {
            *tracks.entry(yt).or_default() += 1;
        }
        if let Some(artist) = play.artist.filter(|v| !v.is_empty()) {
            *artists.entry(artist).or_default() += 1;
        }
    }
    summary.month = (month_seconds / 60) as u32;
    summary.minutes = (seconds / 60) as u32;
    summary.unique_tracks = tracks.len();
    summary.unique_artists = artists.len();
    summary.active_days = days.len();
    let mut day = period.clone();
    while day <= *today && summary.daily.len() < 366 {
        summary
            .daily
            .push(days.get(&day.ymd()).copied().unwrap_or_default());
        let Ok(next) = day.add_days(1) else { break };
        day = next;
    }
    summary.top_month = rank(top_month);
    summary.monthly_artists = rank(monthly_artists);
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
            .min(today.add_days(-29).map_err(|_| "Fecha no disponible.")?)
            .format_iso8601()
            .map_err(|_| "Fecha no disponible.")?;
        let streaks: Vec<Streak> = self.get(
            "rest/v1/user_streaks",
            &[
                ("user_id", user.clone()),
                (
                    "select",
                    "current_streak,longest_streak,last_played_date".into(),
                ),
            ],
        )?;
        let mut plays = Vec::new();
        loop {
            let rows: Vec<Play> = if Self::private_history() {
                self.cortex(
                    "history",
                    serde_json::json!({"since":start.as_str(),"offset":plays.len()}),
                )?
            } else {
                self.get(
                    "rest/v1/play_history",
                    &[
                        ("user_id", user.clone()),
                        ("order", "played_at.desc,id.desc".into()),
                        (
                            "select",
                            "yt_id,artist,duration_seconds,duration_played_seconds,played_at"
                                .into(),
                        ),
                        ("played_at", format!("gte.{start}")),
                        ("limit", "500".into()),
                        ("offset", plays.len().to_string()),
                    ],
                )?
            };
            let last = rows.len() < 500;
            plays.extend(rows);
            if last {
                break;
            }
            if plays.len() >= 100_000 {
                return Err("Elige un período más corto.".into());
            }
        }
        let mut summary = summarize(
            &today,
            &period,
            &month,
            streaks.into_iter().next().unwrap_or_default(),
            plays,
        );
        if summary.previous && summary.days == 0 {
            summary.offer = self.offer();
        }
        summary.awards = self.awards().ok();
        Ok(summary)
    }
}
impl Shell {
    pub(super) fn monthly_artists(&self) -> Vec<(String, usize)> {
        self.stats
            .data
            .borrow()
            .as_ref()
            .map(|d| d.monthly_artists.clone())
            .unwrap_or_default()
    }
    #[cfg(test)]
    pub(super) fn mock_history(&self) {
        self.stats.recent.fixture();
        self.stats.data.replace(Some(Summary {
            today: "2026-12-31".into(),
            zone: "UTC".into(),
            previous: true,
            longest: 24,
            offer: None,
            awards: Some(highlights::Awards {
                streak: [14, 7, 3]
                    .map(|value| highlights::Prize {
                        value,
                        achieved_at: "2026-12-22".into(),
                    })
                    .into(),
                hours: [10, 1]
                    .map(|value| highlights::Prize {
                        value,
                        achieved_at: "2026-12-12".into(),
                    })
                    .into(),
            }),
            month: 383,
            days: 17,
            fulfilled: true,
            count: 96,
            minutes: 383,
            unique_tracks: 28,
            unique_artists: 8,
            active_days: 17,
            daily: (0..31)
                .map(|i| if i < 14 { 0 } else { (i * 7) % 11 + 1 })
                .collect(),
            resume: [1, 5, 9, 13, 17, 21, 25]
                .iter()
                .map(|i| format!("demo{i:07}"))
                .collect(),
            top_month: (0..16).map(|i| (format!("demo{i:07}"), 4)).collect(),
            monthly_artists: vec![],
            tracks: (0..10).map(|i| (format!("demo{i:07}"), 4)).collect(),
            artists: vec![("Atlas Sur".into(), 12)],
        }));
    }
    pub(super) fn home_history(&self) -> (Vec<usize>, Vec<usize>) {
        let stats = self.stats.data.borrow();
        let Some(summary) = stats.as_ref() else {
            return Default::default();
        };
        let c = self.catalog.borrow();
        (
            summary
                .resume
                .iter()
                .filter_map(|yt| c.by_video(yt))
                .collect(),
            summary
                .top_month
                .iter()
                .filter_map(|(yt, _)| c.by_video(yt))
                .collect(),
        )
    }
    pub(super) fn refresh_activity(self: &Rc<Self>) {
        self.invalidate_history();
        if self.stats.busy.get() {
            self.stats.dirty.set(true);
        } else {
            self.load_stats(self.stats.period.get());
        }
    }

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
            if s.stats.dirty.replace(false) {
                s.load_stats(range);
                return;
            }
            match result {
                Ok(Ok(data)) => {
                    s.schedule_rollover(&data.zone);
                    s.celebrate_today(&data.today, data.days, data.fulfilled, data.awards.as_ref());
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
    pub(super) fn profile_zone(&self) -> TimeZone {
        let data = self.stats.data.borrow();
        TimeZone::new(Some(data.as_ref().map_or("UTC", |d| d.zone.as_str())))
    }
    fn schedule_rollover(self: &Rc<Self>, zone: &str) {
        let tz = TimeZone::new(Some(zone));
        let Ok(now) = DateTime::now(&tz) else { return };
        let Ok(next) = DateTime::new(&tz, now.year(), now.month(), now.day_of_month(), 0, 0, 0.)
            .and_then(|d| d.add_days(1))
        else {
            return;
        };
        if let Some(old) = self.stats.rollover.take() {
            old.remove();
        }
        let weak = Rc::downgrade(self);
        let epoch = self.cloud.epoch.get();
        let timer = glib::timeout_add_seconds_local_once(
            (next.to_unix() - now.to_unix() + 1).clamp(1, 93000) as u32,
            move || {
                if let Some(s) = weak.upgrade()
                    && epoch == s.cloud.epoch.get()
                {
                    s.stats.rollover.take();
                    s.load_stats(s.stats.period.get());
                }
            },
        );
        self.stats.rollover.replace(Some(timer));
    }
    pub(super) fn account_metrics(self: &Rc<Self>, page: &gtk::Box) {
        if let Some(data) = self.stats.data.borrow().as_ref() {
            let month = Metric::Month {
                minutes: data.month,
            }
            .button();
            let streak = activity::streak_button(
                data.days,
                data.fulfilled,
                data.previous,
                data.offer
                    .as_ref()
                    .is_some_and(highlights::Offer::available),
                &TimeZone::new(Some(&data.zone)),
            );
            self.link(&month, View::Stats);
            self.link(&streak, View::Stats);
            if self.layout.get().center < 540 {
                page.append(&month);
                page.append(&streak);
            } else {
                page.append(&activity::pair(&month, &streak));
            }
            if let Some(offer) = data.offer.as_ref() {
                self.repair_banner(page, offer);
            }
        } else {
            let button = community::button("Tu actividad", Icon::TrendingUp);
            button.set_halign(Align::Start);
            self.link(&button, View::Stats);
            page.append(&button);
        }
    }
    pub(super) fn stats_page(self: &Rc<Self>, page: &gtk::Box) {
        page.add_css_class("stats-page");
        page.set_spacing(16);
        let kicker = row(6);
        kicker.add_css_class("stats-kicker");
        kicker.append(&Icon::TrendingUp.image(15));
        kicker.append(&label("TU ACTIVIDAD", "eyebrow"));
        page.append(&kicker);
        let line = row(8);
        let titles = [
            "Tu mes en Ritmiq",
            "Tu semana en Ritmiq",
            "Tu mes en Ritmiq",
            "Tus 3 meses en Ritmiq",
            "Tu año en Ritmiq",
        ];
        let period = self.stats.period.get();
        let title = text(titles[period], "title");
        title.set_accessible_role(gtk::AccessibleRole::Heading);
        if self.layout.get().center < 620 {
            title.add_css_class("small-stats");
        }
        title.set_hexpand(true);
        line.append(&title);
        let reload = ui::icon_button(Icon::RefreshCw, "Actualizar actividad");
        self.click(&reload, |s| {
            s.load_stats(s.stats.period.get());
            s.page(false);
        });
        reload.set_sensitive(!self.stats.busy.get());
        let history = community::button("Historial", Icon::Clock);
        self.link(&history, View::History);
        line.append(&history);
        line.append(&reload);
        page.append(&line);
        let selector = row(4);
        selector.add_css_class("period");
        selector.set_halign(Align::Start);
        for (i, name) in ["Este mes", "7 días", "30 días", "3 meses", "Año"]
            .iter()
            .enumerate()
        {
            let b = gtk::Button::builder().label(*name).build();
            if i == period {
                b.add_css_class("chosen");
            }
            self.click(&b, move |s| {
                s.load_stats(i);
                s.page(false);
            });
            selector.append(&b);
        }
        selector.set_sensitive(!self.stats.busy.get());
        page.append(&selector);
        if self.stats.busy.get() {
            community::note(page, "Consultando el historial…");
        }
        if !self.stats.error.borrow().is_empty() {
            community::note(page, &self.stats.error.borrow());
        }
        if let Some(data) = self.stats.data.borrow().as_ref() {
            let cards = gtk::Grid::builder()
                .column_homogeneous(true)
                .column_spacing(10)
                .row_spacing(10)
                .build();
            let columns = if self.layout.get().center < 700 { 2 } else { 3 };
            for (i, (icon, number, caption)) in [
                (Icon::Flame, data.days.to_string(), "días de racha"),
                (Icon::Play, data.count.to_string(), "reproducciones"),
                (
                    Icon::Headphones,
                    format!("{} h {} min", data.minutes / 60, data.minutes % 60),
                    "tiempo escuchado",
                ),
                (
                    Icon::Music,
                    data.unique_tracks.to_string(),
                    "canciones distintas",
                ),
                (
                    Icon::User,
                    data.unique_artists.to_string(),
                    "artistas distintos",
                ),
                (
                    Icon::CalendarDays,
                    data.active_days.to_string(),
                    "días activos",
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let card = column(5);
                card.add_css_class("stat-panel");
                if i == 0 && data.fulfilled {
                    card.add_css_class("hot");
                }
                let badge = icon.image(18);
                badge.set_halign(Align::Start);
                badge.add_css_class("stat-glyph");
                card.append(&badge);
                card.append(&text(&number, "stat-number"));
                card.append(&text(caption, "setting-sub"));
                cards.attach(&card, i as i32 % columns, i as i32 / columns, 1, 1);
            }
            page.append(&cards);
            if !data.daily.is_empty() {
                let heat = column(10);
                heat.add_css_class("stat-panel");
                heat.append(&label("Actividad diaria", "setting-name"));
                let chart = gtk::DrawingArea::builder()
                    .content_height(96)
                    .hexpand(true)
                    .build();
                chart.update_property(&[Property::Label(&format!(
                    "{} días con reproducciones de {}",
                    data.active_days,
                    data.daily.len()
                ))]);
                let daily = data.daily.clone();
                chart.set_draw_func(move |w, cr, width, height| {
                    let rows = if daily.len() > 60 {
                        7
                    } else if daily.len() > 7 {
                        3
                    } else {
                        1
                    };
                    let cols = daily.len().div_ceil(rows);
                    let dx = width as f64 / cols as f64;
                    let dy = height as f64 / rows as f64;
                    let high = daily.iter().copied().max().unwrap_or(1).max(1) as f64;
                    let fg = w.color();
                    for (i, &n) in daily.iter().enumerate() {
                        if n == 0 {
                            cr.set_source_rgba(
                                fg.red().into(),
                                fg.green().into(),
                                fg.blue().into(),
                                0.07,
                            );
                        } else {
                            cr.set_source_rgba(
                                0.486,
                                0.36,
                                1.,
                                0.22 + 0.78 * (n as f64 / high).sqrt(),
                            );
                        }
                        cr.rectangle(
                            (i / rows) as f64 * dx,
                            (i % rows) as f64 * dy,
                            (dx - 2.).max(1.),
                            dy - 2.,
                        );
                        let _ = cr.fill();
                    }
                });
                heat.append(&chart);
                heat.append(&label(
                    "Los días con más reproducciones tienen un violeta más intenso.",
                    "setting-sub",
                ));
                page.append(&heat);
            }
            if let Some(awards) = data.awards.as_ref() {
                self.awards_section(page, awards);
                if data.longest > 0 {
                    community::note(page, &format!("Tu mejor racha: {} días", data.longest));
                }
            }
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
                longest_streak: 8,
                last_played_date: Some("2026-12-01".into()),
            },
            plays.into(),
        );
        assert_eq!((s.month, s.minutes, s.days, s.fulfilled), (2, 4, 8, true));
        assert_eq!(s.tracks[0].1, 2);
    }
}

//! Device-local UI preferences, first-run guide and account achievements.
use super::{remote::Session, social::eq, store::Result, *};
use serde::Deserialize;
use serde_json::json;
use ui::{Size, Variant};

const STEPS: [(Option<Icon>, &str, &str); 6] = [
    (
        None,
        "Bienvenido a Ritmiq",
        "Tu música, tu biblioteca, tu sonido. Descubre Ritmiq en seis pasos rápidos.",
    ),
    (
        Some(Icon::Search),
        "Busca y reproduce",
        "Con Ctrl+K puedes buscar canciones, artistas o álbumes. Usa Ctrl+O para abrir archivos de este equipo.",
    ),
    (
        Some(Icon::Heart),
        "Guarda lo que te gusta",
        "Pulsa el corazón para añadir una canción a Favoritas o el botón + para guardarla en una playlist.",
    ),
    (
        Some(Icon::Users),
        "Conecta con amigos",
        "En Amigos puedes buscar por @usuario o correo. Crea una Jam para escuchar juntos.",
    ),
    (
        Some(Icon::Send),
        "Comparte música",
        "Abre el menú de una canción o playlist, elige Compartir y añade un mensaje para tu amigo.",
    ),
    (
        Some(Icon::Bell),
        "Tú eliges los avisos",
        "Consulta tus novedades en Amigos → Actividad. En Ajustes puedes activar los avisos de canción cuando la ventana esté en segundo plano.",
    ),
];

#[derive(Clone, Debug, Deserialize)]
pub(super) struct Prize {
    #[serde(alias = "milestone", alias = "hours")]
    pub value: u32,
    pub achieved_at: String,
}
#[derive(Default)]
pub(super) struct Awards {
    pub streak: Vec<Prize>,
    pub hours: Vec<Prize>,
}
#[derive(Clone, Deserialize, PartialEq, Debug)]
pub(super) struct Offer {
    pub reason: String,
    pub cost: u32,
    pub remaining: u32,
    pub restored_streak: u32,
    pub missed_days: Vec<String>,
    pub deadline: String,
}
impl Offer {
    pub fn available(&self) -> bool {
        self.reason == "ok"
            && self.cost > 0
            && self.cost <= self.remaining
            && self.missed_days.len() == self.cost as usize
            && self.restored_streak > 0
    }
}
impl Session {
    pub fn awards(&self) -> Result<Awards> {
        let rows = |table: &str, field: &str| {
            self.get::<Vec<Prize>>(
                &format!("rest/v1/{table}"),
                &[
                    ("select", format!("{field},achieved_at")),
                    ("user_id", eq(self.owner)),
                    ("order", format!("{field}.desc")),
                ],
            )
        };
        Ok(Awards {
            streak: rows("streak_milestones", "milestone")?,
            hours: rows("hour_milestones", "hours")?,
        })
    }
    pub fn offer(&self) -> Option<Offer> {
        self.post("rest/v1/rpc/get_streak_repair_offer", json!({}))
            .ok()
    }
    fn restore(&self, expected: &Offer) -> Result<()> {
        if !expected.available() || self.offer().as_ref() != Some(expected) {
            return Err("La oferta cambió. Actualiza tu actividad antes de continuar.".into());
        }
        let answer: serde_json::Value = self.post("rest/v1/rpc/repair_streak", json!({}))?;
        if answer["current_streak"]
            .as_u64()
            .is_some_and(|days| days > 0)
        {
            Ok(())
        } else {
            Err("No se pudo confirmar la recuperación.".into())
        }
    }
}

fn award_style(hours: bool, n: u32) -> (&'static str, Icon, &'static str) {
    if hours {
        return ("hours", Icon::Headphones, "Horas de música");
    }
    match n {
        0..=30 => ("spark", Icon::Flame, "La primera chispa"),
        50 | 60 | 90 | 120 | 150 => ("bloom", Icon::Star, "Una racha que crece"),
        365.. => ("legend", Icon::Crown, "Una racha de leyenda"),
        _ => ("fanfare", Icon::Trophy, "Una racha de oro"),
    }
}
fn award_name(hours: bool, value: u32) -> String {
    if hours {
        format!("{value} {}", if value == 1 { "hora" } else { "horas" })
    } else {
        format!("{value} días de racha")
    }
}
fn centered(caption: &str, class: &str) -> gtk::Label {
    let l = label(caption, class);
    l.set_wrap(true);
    l.set_max_width_chars(32);
    l.set_justify(gtk::Justification::Center);
    l.set_xalign(0.5);
    l
}
impl Shell {
    pub(super) fn option_value(&self, key: &str) -> Option<String> {
        self.cloud.store.borrow().as_ref()?.preference(key)
    }
    pub(super) fn save_option(&self, key: &str, value: &str) {
        if let Some(db) = self.cloud.store.borrow().as_ref()
            && let Err(e) = db.set_preference(key, value)
        {
            eprintln!("{e}");
        }
    }
    fn guide_step(self: &Rc<Self>, i: usize) {
        self.view.replace(View::Welcome(i));
        self.page(true);
    }
    pub(super) fn welcome(self: &Rc<Self>, page: &gtk::Box, i: usize) {
        let i = i.min(STEPS.len() - 1);
        let (icon, title, body) = STEPS[i];
        page.set_spacing(18);
        page.add_css_class("guide");
        let stage = column(0);
        stage.set_height_request(108);
        stage.set_halign(Align::Center);
        stage.set_valign(Align::Center);
        let mark: gtk::Widget = if let Some(icon) = icon {
            let image = icon.image(36);
            image.add_css_class("guide-symbol");
            image.upcast()
        } else {
            assets::logo(96).upcast()
        };
        mark.set_vexpand(true);
        mark.set_valign(Align::Center);
        stage.append(&mark);
        page.append(&stage);
        page.append(&centered(title, "guide-title"));
        page.append(&centered(body, "guide-copy"));
        let dots = row(8);
        dots.set_halign(Align::Center);
        for (n, (_, title, _)) in STEPS.iter().enumerate() {
            let dot = gtk::Button::builder().css_classes(["step-dot"]).build();
            if n == i {
                dot.add_css_class("selected");
            }
            name(&dot, &format!("Paso {} de {}: {title}", n + 1, STEPS.len()));
            self.click(&dot, move |s| s.guide_step(n));
            dots.append(&dot);
        }
        page.append(&dots);
        let actions = row(10);
        actions.set_halign(Align::Center);
        if i > 0 {
            let back = ui::icon_button(Icon::ArrowLeft, "Paso anterior");
            self.click(&back, move |s| s.guide_step(i - 1));
            actions.append(&back);
        }
        let last = i + 1 == STEPS.len();
        let next = ui::button(
            if last { "Empezar" } else { "Continuar" },
            Some(if last {
                Icon::Check
            } else {
                Icon::ChevronRight
            }),
            Variant::Primary,
            Size::Large,
        );
        next.add_css_class("guide-next");
        self.click(
            &next,
            move |s| if last { s.back() } else { s.guide_step(i + 1) },
        );
        actions.append(&next);
        page.append(&actions);
    }

    pub(super) fn awards_section(self: &Rc<Self>, parent: &gtk::Box, awards: &Awards) {
        parent.append(&heading("Trofeos", 2));
        if awards.streak.is_empty() && awards.hours.is_empty() {
            community::note(
                parent,
                "Tus trofeos de racha y horas de escucha aparecerán aquí.",
            );
            return;
        }
        let gallery = row(10);
        for (hours, items) in [(false, &awards.streak), (true, &awards.hours)] {
            for entry in items {
                let value = entry.value;
                let (style, icon, _) = award_style(hours, value);
                let card = column(6);
                card.set_halign(Align::Center);
                let art = icon.filled(24);
                art.add_css_class("medal-small");
                art.set_halign(Align::Center);
                card.append(&art);
                let title = award_name(hours, value);
                card.append(&centered(&title, "setting-name"));
                card.append(&centered(&entry.achieved_at, "setting-sub"));
                let b = gtk::Button::builder()
                    .child(&card)
                    .css_classes(["trophy", style])
                    .build();
                name(&b, &format!("Ver trofeo: {title}"));
                self.link(&b, View::Award { hours, value });
                gallery.append(&b);
            }
        }
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Automatic)
            .vscrollbar_policy(PolicyType::Never)
            .child(&gallery)
            .height_request(140)
            .build();
        parent.append(&scroll);
    }
    pub(super) fn award_page(self: &Rc<Self>, page: &gtk::Box, hours: bool, value: u32) {
        let (style, icon, title) = award_style(hours, value);
        page.add_css_class("award");
        page.add_css_class(style);
        page.set_spacing(16);
        let crest = gtk::Overlay::builder()
            .halign(Align::Center)
            .width_request(176)
            .height_request(143)
            .build();
        let symbol = icon.filled(46);
        symbol.add_css_class("medal");
        symbol.set_halign(Align::Center);
        symbol.set_valign(Align::Center);
        crest.set_child(Some(&symbol));
        for i in 0..12 {
            let particle = if hours {
                Icon::Music.image(13)
            } else {
                Icon::Star.filled(7 + (i % 3) * 3)
            };
            particle.set_halign(Align::Center);
            particle.set_valign(Align::Center);
            let angle = std::f64::consts::TAU * (i as f64) / 12.;
            let radius = if i % 2 == 0 { 138. } else { 116. };
            let x = (radius * angle.cos()) as i32;
            let y = (radius * angle.sin()) as i32;
            particle.set_margin_start(x.max(0));
            particle.set_margin_end((-x).max(0));
            particle.set_margin_top(y.max(0));
            particle.set_margin_bottom((-y).max(0));
            particle.add_css_class("celebrate");
            particle.add_css_class(&format!("phase-{}", i % 3));
            crest.add_overlay(&particle);
        }
        page.append(&crest);
        page.append(&centered("TROFEO CONSEGUIDO", "eyebrow"));
        page.append(&centered(&award_name(hours, value), "guide-title"));
        page.append(&centered(title, "guide-copy"));
        let done = ui::button(
            "Continuar",
            Some(Icon::ChevronRight),
            Variant::Primary,
            Size::Large,
        );
        done.set_halign(Align::Center);
        done.add_css_class("guide-next");
        self.click(&done, |s| s.back());
        page.append(&done);
    }

    pub(super) fn repair_banner(self: &Rc<Self>, parent: &gtk::Box, offer: &Offer) {
        if !matches!(offer.reason.as_str(), "ok" | "not_enough") {
            return;
        }
        let desc = format!(
            "Coste: {} · Intentos disponibles: {} · Hasta {}",
            offer.cost, offer.remaining, offer.deadline
        );
        let banner = community::detail(
            Icon::Flame,
            &format!("Recupera tu racha de {} días", offer.restored_streak),
            &desc,
        );
        banner.set_tooltip_text(Some(&desc));
        banner.add_css_class("repair");
        if offer.available() {
            let b = community::button("Recuperar", Icon::RefreshCw);
            let expected = offer.clone();
            self.click(&b, move |s| {
                let weak = Rc::downgrade(s);
                let epoch = s.cloud.epoch.get();
                let expected = expected.clone();
                ui::confirm(
                    &s.root,
                    "Recuperar racha",
                    &format!(
                        "Se usarán {} de tus {} intentos restantes para recuperar los días {}.",
                        expected.cost,
                        expected.remaining,
                        expected.missed_days.join(", ")
                    ),
                    "Recuperar",
                    move || {
                        let Some(s) = weak.upgrade() else { return };
                        if epoch != s.cloud.epoch.get() {
                            return;
                        }
                        let offer = expected.clone();
                        s.social_task(
                            move |api| api.restore(&offer),
                            |s, ()| {
                                s.notify("¡Racha recuperada!");
                                s.load_stats(0);
                            },
                        );
                    },
                );
            });
            banner.append(&b);
        }
        parent.append(&banner);
    }

    pub(super) fn celebrate_today(
        self: &Rc<Self>,
        today: &str,
        days: u32,
        fulfilled: bool,
        awards: Option<&Awards>,
    ) {
        if !self.connected() || !matches!(*self.view.borrow(), View::Home | View::Stats) {
            return;
        }
        let key = format!("celebration:{}", self.owner());
        let previous = self.option_value(&key).unwrap_or_default();
        if let Some(awards) = awards {
            for (hours, items) in [(false, &awards.streak), (true, &awards.hours)] {
                if let Some(p) = items.iter().find(|p| p.achieved_at == today) {
                    let tag = format!("{today}:{hours}:{}", p.value);
                    if previous != tag {
                        self.save_option(&key, &tag);
                        self.navigate(View::Award {
                            hours,
                            value: p.value,
                        });
                    }
                    return;
                }
            }
        }
        if fulfilled && days > 0 && !previous.starts_with(today) {
            self.save_option(&key, today);
            let toast = ui::button(
                &format!(
                    "¡Día cumplido! · {days} {} de racha",
                    if days == 1 { "día" } else { "días" }
                ),
                Some(Icon::Flame),
                Variant::Subtle,
                Size::Medium,
            );
            toast.add_css_class("daily");
            toast.set_halign(Align::Center);
            toast.set_valign(Align::Start);
            toast.set_margin_top(24);
            self.root.add_overlay(&toast);
            self.daily.set(Some(&toast));
            let epoch = self.cloud.epoch.get();
            self.click(
                &toast,
                glib::clone!(
                    #[weak]
                    toast,
                    move |s| {
                        s.root.remove_overlay(&toast);
                        if s.cloud.epoch.get() == epoch {
                            s.navigate(View::Stats);
                        }
                    }
                ),
            );
            let weak = Rc::downgrade(self);
            glib::timeout_add_seconds_local_once(
                7,
                glib::clone!(
                    #[weak]
                    toast,
                    move || {
                        if let Some(s) = weak.upgrade()
                            && toast.parent().is_some()
                        {
                            s.root.remove_overlay(&toast);
                        }
                    }
                ),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn honors_old_and_new_trophies() {
        assert_eq!(award_style(false, 3).0, "spark");
        assert_eq!(award_style(false, 50).0, "bloom");
        assert_eq!(award_style(false, 180).0, "fanfare");
        assert_eq!(award_style(false, 730).0, "legend");
        assert_eq!(award_style(true, 1000).0, "hours");
    }
    #[test]
    fn changed_cost_prevents_write() {
        let mut offer = Offer {
            reason: "ok".into(),
            remaining: 2,
            cost: 1,
            restored_streak: 10,
            missed_days: vec!["2026-12-29".into()],
            deadline: "2026-12-31".into(),
        };
        assert!(offer.available());
        let (api, server) = social::mock(
            uuid::Uuid::new_v4(),
            vec![(
                "POST /rest/v1/rpc/get_streak_repair_offer",
                json!({"reason":"not_enough","remaining":0,"cost":1,"restored_streak":10,"missed_days":["2026-12-29"],"deadline":"2026-12-31"}),
            )],
        );
        assert!(api.restore(&offer).is_err());
        assert_eq!(server.join().unwrap().len(), 1);
        offer.cost = 3;
        assert!(!offer.available());
    }
}

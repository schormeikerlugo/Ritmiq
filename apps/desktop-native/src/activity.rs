use crate::{
    assets::Icon,
    components::{column, label, row},
};
use gtk::{Align, accessible::Property, glib, prelude::*};

// Keep the glowing badge at rest. Continuous CSS particles otherwise make the
// entire home screen participate in every frame on high-refresh-rate displays.
fn animate_badge(button: &gtk::Button) {
    if button.has_css_class("burst") || !button.is_mapped() {
        return;
    }
    button.add_css_class("burst");
    let weak = button.downgrade();
    glib::timeout_add_local_once(std::time::Duration::from_millis(5600), move || {
        if let Some(button) = weak.upgrade() {
            button.remove_css_class("burst");
        }
    });
}

#[derive(Clone, Copy)]
pub enum Metric {
    Month { minutes: u32 },
    Streak { days: u32, fulfilled: bool },
}

impl Metric {
    fn text(self) -> (&'static str, u32, &'static str, String) {
        match self {
            Self::Month { minutes } if minutes >= 60 => (
                "ESTE MES",
                minutes / 60,
                if minutes < 120 { "hora" } else { "horas" },
                if minutes.is_multiple_of(60) {
                    String::new()
                } else {
                    format!("y {} min", minutes % 60)
                },
            ),
            Self::Month { minutes } => (
                "ESTE MES",
                minutes,
                if minutes == 1 { "minuto" } else { "minutos" },
                "de música".into(),
            ),
            Self::Streak { days, fulfilled } => (
                if fulfilled {
                    "¡DÍA CUMPLIDO!"
                } else {
                    "TU RACHA"
                },
                days,
                if days == 1 { "día" } else { "días" },
                if days == 1 {
                    "consecutivo"
                } else {
                    "consecutivos"
                }
                .into(),
            ),
        }
    }

    fn badge(self) -> gtk::Overlay {
        let badge = gtk::Overlay::new();
        badge.set_accessible_role(gtk::AccessibleRole::Presentation);
        badge.set_valign(Align::Center);
        badge.set_size_request(44, 44);
        badge.add_css_class("badge");
        badge.set_overflow(gtk::Overflow::Visible);
        let halo = row(0);
        halo.add_css_class("halo");
        halo.set_can_target(false);
        badge.add_overlay(&halo);
        let (icon, particles) = match self {
            Self::Month { .. } => (Icon::Headphones.image(20), &["♪", "♫", "♪"][..]),
            Self::Streak {
                fulfilled: true, ..
            } => (Icon::Flame.filled(22), &["", "", "", "", "", ""][..]),
            Self::Streak { .. } => (Icon::Flame.image(20), &["", "", "", ""][..]),
        };
        icon.add_css_class("glyph");
        let core = row(0);
        core.add_css_class("core");
        core.set_halign(Align::Center);
        core.set_valign(Align::Center);
        core.append(&icon);
        badge.add_overlay(&core);
        for (index, text) in particles.iter().enumerate() {
            let particle = label(text, "particle");
            particle.set_accessible_role(gtk::AccessibleRole::Presentation);
            particle.set_halign(Align::Center);
            particle.set_valign(Align::Center);
            particle.add_css_class(&format!("p{index}"));
            badge.add_overlay(&particle);
        }
        badge
    }

    pub fn button(self) -> gtk::Button {
        self.widgets().0
    }

    fn widgets(self) -> (gtk::Button, gtk::Label, gtk::Label) {
        let (title, count, unit, subtitle) = self.text();
        let content = row(12);
        content.append(&self.badge());
        let text = column(0);
        text.set_valign(Align::Center);
        let value = row(7);
        let number = label(&count.to_string(), "metric-value");
        number.set_valign(Align::BaselineCenter);
        value.append(&number);
        let suffix = label(unit, "unit");
        suffix.set_valign(Align::BaselineCenter);
        value.append(&suffix);
        let heading = label(title, "metric-title");
        text.append(&heading);
        text.append(&value);
        let detail = label(&subtitle, "metric-detail");
        detail.set_visible(!subtitle.is_empty());
        text.append(&detail);
        content.append(&text);
        let kind = match self {
            Self::Month { .. } => "month",
            Self::Streak {
                fulfilled: true, ..
            } => "fulfilled",
            Self::Streak { .. } => "inactive",
        };
        let button = gtk::Button::builder()
            .css_classes(["metric", kind])
            .child(&content)
            .build();
        button.set_cursor_from_name(Some("pointer"));
        button.connect_map(animate_badge);
        button.connect_state_flags_changed(|button, old| {
            if old.contains(gtk::StateFlags::BACKDROP)
                && !button.state_flags().contains(gtk::StateFlags::BACKDROP)
            {
                animate_badge(button);
            }
        });
        let pointer = gtk::EventControllerMotion::new();
        pointer.connect_enter(glib::clone!(
            #[weak]
            button,
            move |_, _, _| animate_badge(&button)
        ));
        button.add_controller(pointer);
        button.connect_has_focus_notify(|b| {
            if b.has_focus() {
                animate_badge(b);
            }
        });
        button.update_property(&[Property::Label(&format!(
            "{title}: {count} {unit} {subtitle}"
        ))]);
        (button, heading, detail)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StreakState {
    New,
    Complete,
    Calm,
    Danger,
    Urgent,
    LastHour,
    Paused,
    Broken,
}

impl StreakState {
    pub fn at(complete: bool, days: u32, previous: bool, repair: bool, hour: i32) -> Self {
        if complete {
            Self::Complete
        } else if repair {
            Self::Paused
        } else if days == 0 {
            if previous { Self::Broken } else { Self::New }
        } else {
            match hour {
                0..=11 => Self::Calm,
                12..=17 => Self::Danger,
                18..=22 => Self::Urgent,
                _ => Self::LastHour,
            }
        }
    }
}

pub(crate) fn streak_button(
    days: u32,
    complete: bool,
    previous: bool,
    repair: bool,
    tz: &glib::TimeZone,
) -> gtk::Button {
    use StreakState::*;
    let (b, title, detail) = Metric::Streak {
        days,
        fulfilled: complete,
    }
    .widgets();
    let zone = tz.clone();
    let update = move |b: &gtk::Button| {
        let Ok(now) = glib::DateTime::now(&zone) else {
            return false;
        };
        let state = StreakState::at(complete, days, previous, repair, now.hour());
        let minutes = (24 - now.hour()) * 60 - now.minute();
        let (class, caption, sub) = match state {
            Complete => return false,
            New => ("inactive", "EMPIEZA TU RACHA".into(), "escucha hoy".into()),
            Broken => (
                "broken",
                "RACHA INTERRUMPIDA".into(),
                "vuelve a empezar".into(),
            ),
            Paused => (
                "paused-streak",
                "RACHA EN PAUSA".into(),
                "puedes recuperarla".into(),
            ),
            Calm => ("calm", "MANTÉN TU RACHA".into(), "escucha hoy".into()),
            Danger => (
                "danger-streak",
                format!("TE QUEDAN {} H", (minutes + 59) / 60),
                "escucha hoy".into(),
            ),
            Urgent => (
                "urgent",
                format!("¡QUEDAN {} H {} MIN!", minutes / 60, minutes % 60),
                "escucha hoy".into(),
            ),
            LastHour => (
                "last-hour",
                "TU RACHA SE APAGA".into(),
                format!(
                    "{:02}:{:02} restantes",
                    59 - now.minute(),
                    59 - now.second()
                ),
            ),
        };
        if !b.has_css_class(class) {
            for old in [
                "inactive",
                "calm",
                "danger-streak",
                "urgent",
                "last-hour",
                "broken",
                "paused-streak",
            ] {
                b.remove_css_class(old);
            }
            b.add_css_class(class);
            animate_badge(b);
        }
        if title.text() != caption.as_str() || detail.text() != sub.as_str() {
            title.set_label(&caption);
            detail.set_label(&sub);
            b.update_property(&[Property::Label(&format!("{caption}: {days} días · {sub}"))]);
        }
        matches!(state, LastHour)
    };
    let fast = std::cell::Cell::new(update(&b));
    if days > 0 && !complete {
        let weak = b.downgrade();
        let mut ticks = 0;
        glib::timeout_add_seconds_local(1, move || {
            let Some(b) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            ticks += 1;
            if b.is_mapped() && (fast.get() || ticks % 60 == 0) {
                fast.set(update(&b));
            }
            glib::ControlFlow::Continue
        });
    }
    b
}

pub fn pair(month: &gtk::Button, streak: &gtk::Button) -> gtk::Box {
    let pair = row(8);
    pair.set_homogeneous(true);
    pair.append(month);
    pair.append(streak);
    pair
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn status_at_hour_boundaries() {
        use StreakState::*;
        for (h, state) in [
            (0, Calm),
            (11, Calm),
            (12, Danger),
            (17, Danger),
            (18, Urgent),
            (22, Urgent),
            (23, LastHour),
        ] {
            assert_eq!(StreakState::at(false, 9, true, false, h), state);
            assert_eq!(StreakState::at(true, 9, true, false, h), Complete);
        }
        assert_eq!(StreakState::at(false, 0, false, false, 8), New);
        assert_eq!(StreakState::at(false, 0, true, true, 22), Paused);
        assert_eq!(StreakState::at(false, 0, true, false, 8), Broken);
    }
    #[test]
    fn metric_labels() {
        assert_eq!(
            Metric::Month { minutes: 383 }.text(),
            ("ESTE MES", 6, "horas", "y 23 min".into())
        );
        assert_eq!(Metric::Month { minutes: 60 }.text().2, "hora");
        assert_eq!(Metric::Month { minutes: 1 }.text().2, "minuto");
        assert_eq!(
            Metric::Streak {
                days: 1,
                fulfilled: false
            }
            .text()
            .3,
            "consecutivo"
        );
    }
}

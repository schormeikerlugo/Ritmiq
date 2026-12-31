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
        let (icon, particles) = match self {
            Self::Month { .. } => {
                let halo = row(0);
                halo.add_css_class("halo");
                badge.add_overlay(&halo);
                (Icon::Headphones.image(20), &["♪", "♫", "♪"][..])
            }
            Self::Streak {
                fulfilled: true, ..
            } => (Icon::Flame.filled(20), &["", "", "", ""][..]),
            Self::Streak { .. } => (Icon::Flame.image(20), &[][..]),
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
        text.append(&label(title, "metric-title"));
        text.append(&value);
        if !subtitle.is_empty() {
            text.append(&label(&subtitle, "metric-detail"));
        }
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
        button
    }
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

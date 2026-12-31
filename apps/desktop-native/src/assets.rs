use gtk::{gdk, glib, prelude::*};
use rustix::fs::{MemfdFlags, memfd_create};
use std::{error::Error, fs::File, io::Write, os::fd::AsRawFd};

include!(concat!(env!("OUT_DIR"), "/icons.rs"));

impl Icon {
    pub fn source(self) -> &'static str {
        self.svg()
    }

    pub fn image(self, size: i32) -> gtk::Image {
        self.render(size, false)
    }

    pub fn filled(self, size: i32) -> gtk::Image {
        self.render(size, true)
    }

    fn render(self, size: i32, filled: bool) -> gtk::Image {
        // The SVG is immutable after loading; GTK resolves the foreground
        // color for each Image. Never share GTK objects between threads.
        thread_local! {
            static SYMBOLS:std::cell::RefCell<std::collections::HashMap<(usize,bool),gtk::Svg>>=Default::default();
        }
        let svg = SYMBOLS.with(|symbols| {
            symbols
                .borrow_mut()
                .entry((self as usize, filled))
                .or_insert_with(|| self.symbol(filled))
                .clone()
        });
        gtk::Image::builder()
            .paintable(&svg)
            .pixel_size(size)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build()
    }

    fn symbol(self, filled: bool) -> gtk::Svg {
        // GtkSvg resolves plain currentColor to black. Use GTK's symbolic
        // paint so the exact Lucide outlines follow the parent widget.
        let mut data = self
            .svg()
            .replace(
                "<svg ",
                "<svg xmlns:gpa=\"https://www.gtk.org/grappa\" gpa:version=\"1\" ",
            )
            .replace("stroke=\"currentColor\"", "");
        let paint = if filled {
            "stroke=\"#000\" fill=\"#000\" gpa:stroke=\"foreground\" gpa:fill=\"foreground\""
        } else {
            "stroke=\"#000\" gpa:stroke=\"foreground\""
        };
        for tag in ["path", "circle", "line", "rect", "polyline"] {
            data = data.replace(&format!("<{tag} "), &format!("<{tag} {paint} "));
        }
        let svg = gtk::Svg::new();
        svg.set_features(gtk::SvgFeatures::EXTENSIONS);
        svg.load_from_bytes(&glib::Bytes::from_owned(data));
        svg
    }
}

pub fn logo(width: i32) -> gtk::Overlay {
    let data = glib::Bytes::from_static(include_bytes!(
        "../../../packages/ui/src/assets/logotipo.png"
    ));
    let texture = gdk::Texture::from_bytes(&data).expect("logotipo PNG");
    let picture = gtk::Picture::builder()
        .paintable(&texture)
        .alternative_text("Ritmiq")
        .build();
    let frame = gtk::Overlay::builder()
        .width_request(width)
        .height_request(width * 167 / 450)
        .valign(gtk::Align::Center)
        .halign(gtk::Align::Start)
        .build();
    frame.add_overlay(&picture);
    frame
}

pub fn window_icon() -> gdk::Texture {
    let bytes = glib::Bytes::from_static(include_bytes!(
        "../../../packages/ui/src/assets/icon-mark.png"
    ));
    gdk::Texture::from_bytes(&bytes).expect("icon-mark PNG")
}

pub const LICENSES: &str = concat!(
    include_str!("../assets/fonts/Inter-OFL.txt"),
    "\n",
    include_str!("../assets/fonts/JetBrainsMono-OFL.txt"),
    "\n",
    include_str!("../assets/icons/LICENSE")
);

/// Pango reopens font files lazily. Keep their anonymous descriptors alive for
/// the entire GTK session; no system-wide registration or persistent cache.
pub struct Fonts {
    _files: Vec<File>,
}

impl Fonts {
    pub fn load() -> Result<Self, Box<dyn Error>> {
        let context = gtk::Label::new(None).pango_context();
        let map = context.font_map().ok_or("Pango sin mapa de fuentes")?;
        let sources: &[(&str, &[u8])] = &[
            ("Inter.ttf", include_bytes!("../assets/fonts/Inter.ttf")),
            (
                "JetBrainsMono-Regular.otf",
                include_bytes!("../assets/fonts/JetBrainsMono-Regular.otf"),
            ),
            (
                "JetBrainsMono-SemiBold.otf",
                include_bytes!("../assets/fonts/JetBrainsMono-SemiBold.otf"),
            ),
        ];
        let mut files = Vec::new();
        for &(name, data) in sources {
            let mut file = File::from(memfd_create(name, MemfdFlags::CLOEXEC)?);
            file.write_all(data)?;
            map.add_font_file(format!("/proc/self/fd/{}", file.as_raw_fd()))?;
            files.push(file);
        }
        for family in ["Inter", "JetBrains Mono"] {
            let desc = pango::FontDescription::from_string(family);
            let actual = context.load_font(&desc).ok_or("Fuente ausente")?.describe();
            if actual.family().as_deref() != Some(family) {
                return Err(format!("Pango sustituyó {family} por {actual}").into());
            }
        }
        Ok(Self { _files: files })
    }
}

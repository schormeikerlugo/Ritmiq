//! Session media keys. Only control the current queue: no path or URI import.
use super::*;
use gtk::{
    gio,
    glib::{Variant, variant::ObjectPath},
};
use std::collections::BTreeMap;

const PATH: &str = "/org/mpris/MediaPlayer2";
const BASE: &str = "org.mpris.MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const LOOP: [&str; 3] = ["None", "Playlist", "Track"];

pub(super) struct Server {
    bus: gio::DBusConnection,
    owner: Option<gio::OwnerId>,
    objects: Vec<gio::RegistrationId>,
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(owner) = self.owner.take() {
            gio::bus_unown_name(owner);
        }
        for id in self.objects.drain(..) {
            let _ = self.bus.unregister_object(id);
        }
    }
}

impl Shell {
    pub fn enable_mpris(self: &Rc<Self>) -> Result<(), glib::Error> {
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)?;
        let xml = gio::DBusNodeInfo::for_xml(include_str!("mpris.xml"))?;
        let mut server = Server {
            bus,
            owner: None,
            objects: Vec::new(),
        };
        for iface in [BASE, PLAYER] {
            let info = xml.lookup_interface(iface).expect("Interfaz MPRIS");
            let caller = Rc::downgrade(self);
            let reader = caller.clone();
            let writer = caller.clone();
            let id = server
                .bus
                .register_object(PATH, &info)
                .method_call(move |_, _, _, _, name, args, reply| {
                    if let Some(s) = caller.upgrade() {
                        s.media_call(name, args);
                        reply.return_value(None);
                    } else {
                        reply.return_dbus_error(
                            "org.freedesktop.DBus.Error.Failed",
                            "Reproductor cerrado",
                        );
                    }
                })
                .property(move |_, _, _, _, key| {
                    reader
                        .upgrade()
                        .map(|s| s.media_property(key))
                        .unwrap_or_else(|| false.to_variant())
                })
                .set_property(move |_, _, _, _, key, value| {
                    let Some(s) = writer.upgrade() else {
                        return false;
                    };
                    match key {
                        "Volume" => s.set_volume(
                            (value.get::<f64>().unwrap_or_default() * 100.).round() as i32,
                        ),
                        "LoopStatus" | "Shuffle" if s.on_tv() => return false,
                        "LoopStatus" => {
                            let Some(mode) = LOOP.iter().position(|v| Some(*v) == value.str())
                            else {
                                return false;
                            };
                            s.player.borrow_mut().queue.repeat_mode = mode as u32;
                            s.update_transport();
                        }
                        "Shuffle" => {
                            s.player.borrow_mut().queue.shuffle =
                                u32::from(value.get::<bool>().unwrap_or_default());
                            s.update_transport();
                        }
                        _ => return false,
                    }
                    true
                })
                .build()?;
            server.objects.push(id);
        }
        server.owner = Some(gio::bus_own_name_on_connection(
            &server.bus,
            "org.mpris.MediaPlayer2.ritmiq_native",
            gio::BusNameOwnerFlags::DO_NOT_QUEUE,
            |_, _| {},
            |_, _| {},
        ));
        self.mpris.replace(Some(server));
        Ok(())
    }

    fn track_path(&self) -> ObjectPath {
        if let Some(tv) = self.tv_display() {
            let id = tv.track.map_or_else(
                || "idle".into(),
                |t| t.yt_id.replace('_', "_5f").replace('-', "_2d"),
            );
            return ObjectPath::try_from(format!("{PATH}/TV/{id}")).unwrap();
        }
        let revision = self.player.borrow().revision;
        ObjectPath::try_from(format!("{PATH}/Track/{revision}")).unwrap()
    }

    pub(super) fn media_property(&self, key: &str) -> Variant {
        let p = self.player.borrow();
        let current = p.current();
        let tv = self.tv_display();
        match key {
            "Identity" => "Ritmiq Native".to_variant(),
            "HasTrackList" => false.to_variant(),
            "SupportedUriSchemes" | "SupportedMimeTypes" => Vec::<String>::new().to_variant(),
            "PlaybackStatus" => if tv.as_ref().map_or(p.playing, |t| t.playing) {
                "Playing"
            } else if self.sound.loaded() || tv.as_ref().is_some_and(|t| t.track.is_some()) {
                "Paused"
            } else {
                "Stopped"
            }
            .to_variant(),
            "Metadata" => {
                let mut tags = BTreeMap::new();
                if let Some(tv) = tv {
                    if let Some(t) = tv.track {
                        tags.insert("mpris:trackid", self.track_path().to_variant());
                        tags.insert("mpris:length", ((tv.duration * 1000) as i64).to_variant());
                        tags.insert("xesam:title", t.title.to_variant());
                        tags.insert(
                            "xesam:artist",
                            t.artist.into_iter().collect::<Vec<_>>().to_variant(),
                        );
                    }
                } else if let Some(id) = current {
                    let c = self.catalog.borrow();
                    let t = &c.media[id];
                    tags.insert("mpris:trackid", self.track_path().to_variant());
                    tags.insert(
                        "mpris:length",
                        ((p.duration_ms.unwrap_or_default() * 1000) as i64).to_variant(),
                    );
                    tags.insert("xesam:title", t.title.to_variant());
                    tags.insert("xesam:artist", vec![&t.artist].to_variant());
                    tags.insert("xesam:album", t.album.to_variant());
                }
                tags.to_variant()
            }
            "Position" => {
                ((tv.as_ref().map_or(p.queue.position_ms, |t| t.ms) * 1000) as i64).to_variant()
            }
            "Volume" => (self.output_volume() as f64 / 100.).to_variant(),
            "Shuffle" if tv.is_some() => false.to_variant(),
            "LoopStatus" if tv.is_some() => "None".to_variant(),
            "Shuffle" => (p.queue.shuffle != 0).to_variant(),
            "LoopStatus" => LOOP[p.queue.repeat_mode as usize].to_variant(),
            "Rate" | "MinimumRate" | "MaximumRate" => 1.0f64.to_variant(),
            "CanQuit" | "CanRaise" | "CanControl" => true.to_variant(),
            "CanSeek" => tv
                .as_ref()
                .map_or(self.sound.loaded() && p.duration() > 0, |t| {
                    t.connected && t.duration > 0
                })
                .to_variant(),
            _ => tv
                .as_ref()
                .map_or(current.is_some(), |t| t.connected)
                .to_variant(),
        }
    }

    pub(super) fn media_call(self: &Rc<Self>, name: &str, args: Variant) {
        let (current, _, playing) = self.position();
        let tv = self.tv_display();
        let playing = tv.as_ref().map_or(playing, |t| t.playing);
        let duration = tv
            .as_ref()
            .map_or(self.player.borrow().duration_ms.unwrap_or_default(), |t| {
                t.duration
            });
        match name {
            "Quit" | "Raise" => {
                if let Some(window) = self.root.root().and_downcast::<gtk::Window>() {
                    if name == "Quit" {
                        window.close();
                    } else {
                        window.present();
                    }
                }
            }
            _ if current.is_none() && tv.is_none() => {}
            "PlayPause" => self.toggle_play(),
            "Play" if !playing => self.toggle_play(),
            "Pause" if playing => self.toggle_play(),
            "Stop" if tv.is_some() => {
                self.tv_control(jam::Command::Pause);
            }
            "Stop" => {
                self.shutdown();
                let mut p = self.player.borrow_mut();
                p.playing = false;
                p.queue.position_ms = 0;
                drop(p);
                self.jam_control("pause", None);
                self.update_transport();
            }
            "Next" => self.skip(true),
            "Previous" => self.skip(false),
            "Seek" => {
                let pos = tv
                    .as_ref()
                    .map_or(self.player.borrow().queue.position_ms, |t| t.ms);
                let ms = pos.saturating_add_signed(args.child_get::<i64>(0) / 1000);
                if ms >= duration && duration > 0 {
                    self.skip(true);
                } else {
                    self.seek_ms(ms);
                }
            }
            "SetPosition" if args.child_get::<ObjectPath>(0) == self.track_path() => {
                let us = args.child_get::<i64>(1);
                if us >= 0 && us as u64 / 1000 <= duration {
                    self.seek_ms(us as u64 / 1000);
                }
            }
            _ => {}
        }
    }

    pub(super) fn changed(&self, keys: &[&str]) {
        if let Some(server) = self.mpris.borrow().as_ref() {
            let changes = keys
                .iter()
                .map(|&k| (k, self.media_property(k)))
                .collect::<BTreeMap<_, _>>();
            let args = (PLAYER, changes, Vec::<String>::new()).to_variant();
            let _ = server.bus.emit_signal(
                None,
                PATH,
                "org.freedesktop.DBus.Properties",
                "PropertiesChanged",
                Some(&args),
            );
        }
    }

    pub(super) fn seeked(&self, ms: u64) {
        if let Some(server) = self.mpris.borrow().as_ref() {
            let _ = server.bus.emit_signal(
                None,
                PATH,
                PLAYER,
                "Seeked",
                Some(&(((ms * 1000) as i64,).to_variant())),
            );
        }
    }
}

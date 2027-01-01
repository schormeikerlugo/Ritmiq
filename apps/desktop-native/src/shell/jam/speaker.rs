//! A speaker guest owns no audio pipeline. Keep its state out of the personal queue.
use super::*;

// The web player may supply a fractional duration or a local-only track.
fn parse_track(mut value: Value) -> Option<Shared> {
    for key in ["durationSeconds", "duration_seconds"] {
        if let Some(duration) = value[key].as_f64() {
            if !(0.0..=86400.).contains(&duration) {
                return None;
            }
            value[key] = json!(duration.round() as u64);
        }
    }
    serde_json::from_value::<Shared>(value)
        .ok()
        .filter(Shared::valid)
}

pub(super) fn room_track<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Shared>, D::Error> {
    Ok(parse_track(Value::deserialize(d)?))
}

#[derive(Clone)]
pub(in crate::shell) enum Command {
    Track(Shared),
    Play,
    Pause,
    Previous,
    Next,
    Seek(f64),
    Volume(i32),
}

impl Command {
    fn payload(&self) -> Value {
        let mut data = match self {
            Self::Track(t) => {
                let mut track = json!(t);
                track["id"] = json!(format!("yt:{}", t.yt_id));
                json!({"action":"play-now","track":track})
            }
            Self::Play => json!({"action":"play"}),
            Self::Pause => json!({"action":"pause"}),
            Self::Next => json!({"action":"next"}),
            Self::Previous => json!({"action":"prev"}),
            Self::Seek(s) => json!({"action":"seek","seconds":s}),
            Self::Volume(v) => json!({"action":"volume","value":*v as f64/100.}),
        };
        data["speaker"] = json!(true);
        data
    }
}

#[derive(Default)]
pub(super) struct Remote {
    active: Cell<bool>,
    volume: Cell<Option<i32>>,
    unmuted: Cell<Option<i32>>,
    transfer: RefCell<Option<(Shared, f64)>>,
    resume: RefCell<Option<(String, f64, Instant)>>,
    awaiting: Cell<Option<Instant>>,
}

impl Remote {
    pub(super) fn cancel_handoff(&self) {
        self.awaiting.take();
        self.transfer.take();
        self.resume.take();
    }
    pub(super) fn timed_out(&self) -> bool {
        if self
            .awaiting
            .get()
            .is_some_and(|at| at.elapsed() >= Duration::from_secs(12))
        {
            self.awaiting.take();
            return true;
        }
        false
    }
    pub(super) fn reset(&self) -> bool {
        self.cancel_handoff();
        self.volume.take();
        self.unmuted.take();
        self.active.replace(false)
    }
    fn set_volume(&self, v: i32) {
        self.volume.set(Some(v));
        if v > 0 {
            self.unmuted.set(Some(v));
        }
    }
}

pub(in crate::shell) struct Display {
    pub track: Option<Shared>,
    pub playing: bool,
    pub connected: bool,
    pub ms: u64,
    pub duration: u64,
}

impl Shell {
    pub(in crate::shell) fn on_tv(&self) -> bool {
        self.jam.tv.active.get()
    }
    pub(in crate::shell) fn tv_display(&self) -> Option<Display> {
        if !self.on_tv() {
            return None;
        }
        let state = self.jam.active.borrow();
        let a = state.as_ref()?;
        let track = a.room.current_track.clone();
        Some(Display {
            playing: a.room.is_playing,
            connected: a.connected,
            ms: (a.room.position_seconds.clamp(0., 86400.) * 1000.) as u64,
            duration: track
                .as_ref()
                .and_then(|t| t.duration_seconds)
                .unwrap_or_default()
                * 1000,
            track,
        })
    }
    pub(in crate::shell) fn output_volume(&self) -> i32 {
        self.jam
            .tv
            .volume
            .get()
            .unwrap_or_else(|| self.volume.get())
    }
    pub(in crate::shell) fn restore_volume(&self) -> i32 {
        if self.on_tv() {
            self.jam.tv.unmuted.get().unwrap_or(50)
        } else {
            self.unmuted.get()
        }
    }
    pub(super) fn enter_tv(self: &Rc<Self>) {
        let own_idle = {
            let state = self.jam.active.borrow();
            let Some(a) = state
                .as_ref()
                .filter(|a| !a.host && a.room.kind == "speaker")
            else {
                return;
            };
            !a.room.is_playing
                && self
                    .cloud
                    .session
                    .borrow()
                    .as_ref()
                    .is_some_and(|s| s.owner == a.room.host_id)
        };
        if !self.jam.tv.active.replace(true) {
            let (id, _, playing) = self.position();
            let seconds = self.player.borrow().queue.position_ms as f64 / 1000.;
            self.player.borrow_mut().playing = false;
            self.cancel_stream();
            self.shutdown();
            self.jam.tv.set_volume(self.volume.get());
            if playing && own_idle {
                if let Some(t) = id.and_then(|i| self.catalog.borrow().shared(i)) {
                    self.jam.tv.transfer.replace(Some((t, seconds)));
                } else {
                    self.notify("Este archivo local no está disponible en la TV.");
                }
            }
        }
        self.update_route_label();
        self.highlight();
        self.update_transport();
    }
    pub(super) fn tv_connected(&self) {
        if let Some((track, pos)) = self.jam.tv.transfer.take() {
            let id = track.yt_id.clone();
            if self.tv_control(Command::Track(track)) && pos >= 1. {
                self.jam.tv.resume.replace(Some((id, pos, Instant::now())));
            }
        }
        self.update_transport();
    }
    pub(in crate::shell) fn tv_control(&self, command: Command) -> bool {
        {
            let mut active = self.jam.active.borrow_mut();
            let Some(a) = active
                .as_mut()
                .filter(|a| a.connected && !a.host && a.room.kind == "speaker")
            else {
                return false;
            };
            if matches!(&command,Command::Track(t) if !t.valid())
                || !a.link.send("control", command.payload())
            {
                return false;
            }
            if !matches!(command, Command::Volume(_)) {
                self.jam.tv.resume.take();
            }
            match command {
                Command::Track(_) | Command::Play => self.jam.tv.awaiting.set(Some(Instant::now())),
                Command::Pause | Command::Next | Command::Previous => {
                    self.jam.tv.awaiting.set(None)
                }
                _ => {}
            }
            // Paused TVs only broadcast on changes. Never start the local clock.
            match command {
                Command::Track(t) => {
                    a.room.current_track = Some(t);
                    a.room.is_playing = true;
                    a.room.position_seconds = 0.;
                }
                Command::Pause => a.room.is_playing = false,
                Command::Play => a.room.is_playing = true,
                Command::Seek(s) => a.room.position_seconds = s,
                Command::Volume(v) => self.jam.tv.set_volume(v),
                Command::Next | Command::Previous => {}
            }
        }
        self.highlight();
        self.update_transport();
        true
    }
    pub(in crate::shell) fn tv_track(self: &Rc<Self>, track: Option<Shared>) {
        if let Some(track) = track.filter(Shared::valid) {
            if !self.tv_control(Command::Track(track)) {
                self.notify("Sin conexión con la TV. Vuelve a intentarlo cuando se conecte.");
            }
        } else {
            self.notify(
                "La TV no puede abrir este archivo local. Selecciona una canción de Ritmiq.",
            );
        }
    }
    pub(super) fn tv_state(&self, p: Value) {
        let mut seek = None;
        {
            let mut active = self.jam.active.borrow_mut();
            let Some(a) = active
                .as_mut()
                .filter(|a| a.connected && !a.host && a.room.kind == "speaker")
            else {
                return;
            };
            if let Some(t) = p.get("currentTrack") {
                a.room.current_track = parse_track(t.clone());
            }
            if let Some(play) = p["isPlaying"].as_bool() {
                a.room.is_playing = play;
            }
            if let Some(pos) = p["positionSeconds"].as_f64() {
                a.room.position_seconds = pos.clamp(0., 86400.);
                if a.room.is_playing && pos > 0. {
                    self.jam.tv.awaiting.take();
                }
            }
            if let Some(v) = p["volume"].as_f64() {
                self.jam
                    .tv
                    .set_volume((v.clamp(0., 1.) * 100.).round() as i32);
            }
            // Seeking before the receiver loads the new source can move the previous track.
            if let Some((id, pos, start)) = self.jam.tv.resume.take()
                && start.elapsed() < Duration::from_secs(20)
                && a.room.is_playing
                && a.room.current_track.as_ref().is_some_and(|t| t.yt_id == id)
            {
                if a.room.position_seconds > 0. {
                    if a.room.position_seconds < pos {
                        seek = Some(pos);
                    }
                } else {
                    self.jam.tv.resume.replace(Some((id, pos, start)));
                }
            }
        }
        if let Some(pos) = seek {
            self.tv_control(Command::Seek(pos));
        }
        self.highlight();
        self.update_transport();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tv_handles_fractional_duration_and_missing_ids() {
        let track = parse_track(json!({"ytId":"demo_123-45","title":"Luz","durationSeconds":12.6}))
            .unwrap();
        assert_eq!(track.duration_seconds, Some(13));
        assert_eq!(
            Command::Track(track).payload()["track"]["id"],
            "yt:demo_123-45"
        );
        assert!(parse_track(json!({"title":"local","ytId":null})).is_none());
        assert!(
            parse_track(json!({"ytId":"demo_123-45","title":"Luz","durationSeconds":1e20}))
                .is_none()
        );
    }

    #[test]
    fn tv_timeout_warns_once_and_is_cancelled_on_leave() {
        let tv = Remote::default();
        let stale = Instant::now() - Duration::from_secs(13);
        tv.awaiting.set(Some(stale));
        assert!(tv.timed_out());
        assert!(!tv.timed_out());
        tv.awaiting.set(Some(stale));
        tv.reset();
        assert!(!tv.timed_out());
    }

    #[test]
    #[ignore = "Private GTK display, synthetic audio, isolated TV control channel"]
    fn isolated_tv_remote() {
        use crate::audio::Engine;
        use crate::shell::community::capture;
        use gst::prelude::*;
        assert_eq!(std::env::var("GDK_BACKEND").as_deref(), Ok("broadway"));
        gtk::init().unwrap();
        crate::audio::init().unwrap();
        let _fonts = assets::Fonts::load().unwrap();
        theme::install().unwrap();
        let owner = Uuid::new_v4();
        let s = Shell::local();
        s.cloud.session.replace(Some(Session::fixture(owner)));
        let mut c = Catalog::default();
        for id in 0..2 {
            c.library.insert(id);
            c.cloud.tracks.insert(
                id,
                sync::Identity {
                    id: Uuid::new_v4(),
                    yt: Some(format!("demo{id:07}")),
                    cover_url: None,
                    metadata_edited: false,
                },
            );
        }
        s.catalog.replace(c);
        s.account();
        s.view.replace(View::Jam);
        s.show_page();
        let win = gtk::Window::builder()
            .decorated(false)
            .child(&s.root)
            .default_width(1180)
            .default_height(720)
            .build();
        win.present();
        capture::settle(&s.root);
        use std::io::Write;
        let mut wav = tempfile::NamedTempFile::new().unwrap();
        let uri = glib::filename_to_uri(wav.path(), None).unwrap();
        let bytes = 96_000u32 * 60;
        wav.write_all(b"RIFF").unwrap();
        wav.write_all(&(36 + bytes).to_le_bytes()).unwrap();
        wav.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x01\0").unwrap();
        wav.write_all(&48_000u32.to_le_bytes()).unwrap();
        wav.write_all(&96_000u32.to_le_bytes()).unwrap();
        wav.write_all(b"\x02\0\x10\0data").unwrap();
        wav.write_all(&bytes.to_le_bytes()).unwrap();
        wav.as_file().set_len(u64::from(bytes) + 44).unwrap();
        let sink = gst::ElementFactory::make("fakesink")
            .property("sync", true)
            .build()
            .unwrap();
        let engine = Engine::play_uri(&uri, &sink, |_| {}).unwrap();
        let (first, pcm) = mpsc::channel();
        engine.first_buffer(move || {
            let _ = first.send(());
        });
        engine.set_playing(true).unwrap();
        pcm.recv_timeout(Duration::from_secs(5)).unwrap();
        capture::settle(&s.root);
        assert!(engine.position().is_some_and(|ms| ms > 0));
        assert_eq!(
            sink.state(gst::ClockTime::from_seconds(4)).1,
            gst::State::Playing
        );
        s.sound.engine.replace(Some(engine));
        s.player.borrow_mut().play(vec![0, 1], 0);
        s.player.borrow_mut().queue.position_ms = 42000;
        let local_volume = s.volume.get();
        let attach = |busy: bool, host: Uuid| {
            let (link, rx) = Link::fixture();
            s.jam.active.replace(Some(Active {
                room: Room {
                    id: Uuid::new_v4(),
                    host_id: host,
                    code: "TEST12".into(),
                    kind: "speaker".into(),
                    current_track: None,
                    position_seconds: 0.,
                    is_playing: busy,
                },
                host: false,
                link,
                connected: false,
                snapshots: mpsc::sync_channel(1).0,
                roster: Default::default(),
                refreshing: false,
                last_refresh: Instant::now(),
            }));
            s.enter_tv();
            rx
        };
        let rx = attach(false, owner);
        assert!(!s.sound.loaded() && !s.position().2 && s.on_tv());
        assert_eq!(
            sink.state(gst::ClockTime::from_seconds(2)).1,
            gst::State::Null
        );
        assert!(rx.try_recv().is_err());
        let expect = |action: &str| {
            let (event, p) = rx.try_recv().unwrap();
            assert_eq!(event, "control");
            assert_eq!(p["speaker"], true);
            assert_eq!(p["action"], action);
            p
        };
        s.jam_connected();
        let first = expect("play-now");
        assert_eq!(first["track"]["id"], "yt:demo0000000");
        s.receive_jam(
            "speaker-state",
            json!({"currentTrack":first["track"],"isPlaying":true,"positionSeconds":0}),
        );
        assert!(rx.try_recv().is_err());
        s.receive_jam("speaker-state",json!({"currentTrack":first["track"],"isPlaying":true,"positionSeconds":2.7,"volume":0.28}));
        assert_eq!(expect("seek")["seconds"], 42.);
        assert_eq!(s.output_volume(), 28);
        s.play(vec![0, 1], 1);
        assert_eq!(expect("play-now")["track"]["ytId"], "demo0000001");
        let outside = parse_track(
            json!({"title":"Luz","artist":"Prueba","ytId":"demo_123-45","durationSeconds":150}),
        )
        .unwrap();
        s.listen_result(&outside);
        assert_eq!(expect("play-now")["track"]["id"], "yt:demo_123-45");
        s.receive_jam(
            "speaker-state",
            json!({"currentTrack":outside,"positionSeconds":12.5,"isPlaying":true}),
        );
        assert_eq!(s.media_property("PlaybackStatus").str(), Some("Playing"));
        assert_eq!(s.media_property("Position").get::<i64>(), Some(12500000));
        assert!(s.media_property("Metadata").to_string().contains("Luz"));
        capture::settle(&s.root);
        if let Some(path) = std::env::var_os("RITMIQ_TV_CAPTURE") {
            capture::snapshot(&s.root, path.into()).unwrap();
        }
        s.toggle_play();
        expect("pause");
        s.media_call("Play", ().to_variant());
        expect("play");
        s.skip(false);
        expect("prev");
        s.media_call("Next", ().to_variant());
        expect("next");
        s.seek_ms(9400);
        assert_eq!(expect("seek")["seconds"], 9.4);
        s.mute();
        assert_eq!(expect("volume")["value"], 0.);
        s.mute();
        assert_eq!(expect("volume")["value"], 0.28);
        s.media_call("Stop", ().to_variant());
        expect("pause");
        s.play(vec![2], 0);
        assert!(rx.try_recv().is_err());
        s.jam.active.borrow_mut().as_mut().unwrap().connected = false;
        s.play(vec![0], 0);
        s.toggle_play();
        assert!(rx.try_recv().is_err() && !s.sound.loaded());
        let reconnected = attach(false, owner);
        s.jam_connected();
        assert!(reconnected.try_recv().is_err());
        s.detach_room();
        assert!(!s.on_tv() && !s.sound.loaded());
        assert_eq!(s.position(), (Some(0), 42, false));
        assert_eq!(s.player.borrow().tracks, [0, 1]);
        assert_eq!(s.output_volume(), local_volume);
        for (busy, host) in [(true, owner), (false, Uuid::new_v4())] {
            s.player.borrow_mut().playing = true;
            let silent = attach(busy, host);
            s.jam_connected();
            assert!(silent.try_recv().is_err() && !s.position().2);
            s.detach_room();
        }
        win.close();
    }
}

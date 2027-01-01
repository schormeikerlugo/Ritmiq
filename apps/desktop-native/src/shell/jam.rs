use super::{
    community::{button, detail, field, note},
    live::{Event, Link},
    remote::Session,
    social::{Action, Shared, eq, now},
    store::Result,
    *,
};
use gtk::gio;
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    sync::mpsc::{self, SyncSender},
    time::{Duration, Instant},
};
use uuid::Uuid;
mod speaker;
pub(super) use speaker::Command;

const LOST: &str = "La sala se cerró o ya no eres participante.";
const INVALID: &str = "Escribe el código de seis caracteres de la Jam.";
fn code(input: &str) -> Result<String> {
    let s = input.trim();
    let s = s.strip_prefix("https://ritmiq.app/jam/").unwrap_or(s);
    if s.len() != 6 || !s.bytes().all(|c| c.is_ascii_alphanumeric()) {
        return Err(INVALID.into());
    }
    Ok(s.to_ascii_uppercase())
}
fn new_code() -> String {
    const SET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    Uuid::new_v4().as_bytes()[..6]
        .iter()
        .map(|b| SET[(b & 31) as usize] as char)
        .collect()
}
#[derive(Clone, Deserialize)]
struct Room {
    id: Uuid,
    host_id: Uuid,
    code: String,
    kind: String,
    #[serde(default, deserialize_with = "speaker::room_track")]
    current_track: Option<Shared>,
    position_seconds: f64,
    is_playing: bool,
}
#[derive(Deserialize)]
struct Suggestion {
    id: Uuid,
    track: Shared,
    position: f64,
    suggested_by: Uuid,
}
#[derive(Default)]
struct Roster {
    members: Vec<Uuid>,
    queue: Vec<Suggestion>,
    names: std::collections::HashMap<Uuid, String>,
    new_host: Option<Uuid>,
}
struct Active {
    room: Room,
    host: bool,
    link: Link,
    connected: bool,
    snapshots: SyncSender<Value>,
    roster: Roster,
    refreshing: bool,
    last_refresh: Instant,
}
struct Round {
    id: u64,
    waiting: HashSet<Uuid>,
    started: bool,
    ready: bool,
}
#[derive(Default)]
pub(super) struct Jam {
    tv: speaker::Remote,
    active: RefCell<Option<Active>>,
    epoch: Cell<u64>,
    round: RefCell<Option<Round>>,
    applying: Cell<bool>,
    offset: Cell<u64>,
    play_id: Cell<u64>,
    speakers: RefCell<Vec<Room>>,
    retries: Cell<u32>,
}
impl Session {
    fn join(&self, requested: Option<String>) -> Result<Room> {
        let host = requested.is_none();
        let room: Room = if let Some(value) = requested {
            let rows: Vec<Room> = self.get(
                "rest/v1/jam_sessions",
                &[
                    ("code", format!("eq.{}", code(&value)?)),
                    ("limit", "1".into()),
                ],
            )?;
            rows.into_iter().next().ok_or("No se encontró esa Jam.")?
        } else {
            let mut attempts = 0;
            loop {
                attempts += 1;
                let result = self.mutate(
                    Method::POST,
                    "jam_sessions",
                    &[],
                    json!({"host_id":self.owner,"code":new_code(),"kind":"sync"}),
                );
                if attempts < 5 && result.as_ref().is_err_and(|e| e == remote::CONFLICT) {
                    continue;
                }
                break result?;
            }
        };
        if !matches!(room.kind.as_str(), "sync" | "speaker")
            || code(&room.code).is_err()
            || host && room.host_id != self.owner
        {
            return Err(LOST.into());
        }
        // A TV and its remote may share a UUID. The host owns that participant row.
        if host || room.host_id != self.owner {
            let joined=self.mutate::<Value>(Method::POST,"jam_participants",&[("on_conflict","session_id,user_id".into())],
                json!({"user_id":self.owner,"session_id":room.id,"role":if host{"host"}else{"guest"},"last_seen_at":now()}));
            if let Err(e) = joined {
                if host {
                    let _ = self.exit_room(&room, true);
                }
                return Err(e);
            }
        }
        Ok(room)
    }
    fn exit_room(&self, room: &Room, host: bool) -> Result<()> {
        if host && room.host_id == self.owner {
            self.mutate::<Value>(
                Method::DELETE,
                "jam_sessions",
                &[("id", eq(room.id)), ("host_id", eq(self.owner))],
                Value::Null,
            )?;
        } else if room.host_id != self.owner {
            self.mutate::<Value>(
                Method::DELETE,
                "jam_participants",
                &[
                    ("session_id", eq(room.id)),
                    ("user_id", eq(self.owner)),
                    ("role", "eq.guest".into()),
                ],
                Value::Null,
            )?;
        }
        Ok(())
    }
    fn roster(&self, room: &Room, host: bool, heartbeat: bool) -> Result<Roster> {
        #[derive(Deserialize)]
        struct Member {
            user_id: Uuid,
            role: String,
        }
        let rows: Vec<Member> = self.get(
            "rest/v1/jam_participants",
            &[
                ("session_id", eq(room.id)),
                ("select", "user_id,role".into()),
            ],
        )?;
        if !rows.iter().any(|m| m.user_id == self.owner) {
            return Err(LOST.into());
        }
        let current = rows.iter().find(|m| m.role == "host").ok_or(LOST)?.user_id;
        if current != room.host_id {
            return Ok(Roster {
                new_host: Some(current),
                ..Default::default()
            });
        }
        if heartbeat && (host || room.host_id != self.owner) {
            self.mutate::<Value>(
                Method::PATCH,
                "jam_participants",
                &[("session_id", eq(room.id)), ("user_id", eq(self.owner))],
                json!({"last_seen_at":now()}),
            )?;
        }
        let queue = self.get(
            "rest/v1/jam_queue",
            &[
                ("session_id", eq(room.id)),
                ("played_at", "is.null".into()),
                ("select", "id,track,position,suggested_by".into()),
                ("order", "position.asc,created_at.asc,id.asc".into()),
            ],
        )?;
        let names = self
            .people(rows.iter().map(|m| m.user_id).collect())
            .unwrap_or_default()
            .into_iter()
            .map(|(id, p)| (id, p.name().to_owned()))
            .collect();
        Ok(Roster {
            members: rows.into_iter().map(|m| m.user_id).collect(),
            queue,
            names,
            new_host: None,
        })
    }
    fn manage_member(&self, room: Uuid, member: Uuid, transfer: bool) -> Result<()> {
        if member == self.owner {
            return Err("Elige otro participante.".into());
        }
        if transfer {
            self.rpc_void(
                "jam_transfer_host",
                json!({"p_session_id":room,"p_new_host_id":member}),
            )
        } else {
            self.mutate::<Value>(
                Method::DELETE,
                "jam_participants",
                &[
                    ("session_id", eq(room)),
                    ("user_id", eq(member)),
                    ("role", "eq.guest".into()),
                ],
                Value::Null,
            )?;
            Ok(())
        }
    }

    fn recover_room(&self, id: Uuid) -> Result<Room> {
        let rows: Vec<Room> = self.get(
            "rest/v1/jam_sessions",
            &[("id", eq(id)), ("limit", "1".into())],
        )?;
        let room = rows
            .into_iter()
            .find(|r| r.id == id && matches!(r.kind.as_str(), "sync" | "speaker"))
            .ok_or(LOST)?;
        let members: Vec<Value> = self.get(
            "rest/v1/jam_participants",
            &[
                ("session_id", eq(id)),
                ("user_id", eq(self.owner)),
                ("select", "user_id,role".into()),
            ],
        )?;
        if members.iter().any(|m| {
            m["user_id"] == json!(self.owner)
                && m["role"]
                    == if room.host_id == self.owner {
                        "host"
                    } else {
                        "guest"
                    }
        }) {
            Ok(room)
        } else {
            Err(LOST.into())
        }
    }
}
impl Shell {
    pub(super) fn in_jam(&self) -> bool {
        self.jam.active.borrow().is_some()
    }
    pub(super) fn hosted_room(&self) -> Option<Uuid> {
        self.jam
            .active
            .borrow()
            .as_ref()
            .filter(|a| a.host)
            .map(|a| a.room.id)
    }
    pub(super) fn following(&self) -> bool {
        self.jam
            .active
            .borrow()
            .as_ref()
            .is_some_and(|a| !a.host && a.room.kind == "sync")
    }
    pub(super) fn jam_locked(&self) -> bool {
        self.following() && !self.jam.applying.get()
    }
    fn redraw_jam(self: &Rc<Self>) {
        if *self.view.borrow() == View::Jam {
            self.page(false);
        }
    }
    pub(super) fn join_jam(self: &Rc<Self>, input: Option<String>, invite: Option<Uuid>) {
        if self.in_jam() {
            self.notify("Sal de la Jam actual primero.");
            return;
        }
        if input.as_ref().is_some_and(|s| code(s).is_err()) {
            self.notify(INVALID);
            return;
        }
        let host = input.is_none();
        self.social_task(
            move |api| {
                let room = api.join(input)?;
                if let Some(id) = invite {
                    let _ = api.send_action(Action::Answer(id, true));
                }
                Ok((api, room))
            },
            move |s, (api, room)| {
                s.social.data.take();
                s.install_room(api, room, host);
                s.navigate(View::Jam);
            },
        );
    }
    fn install_room(self: &Rc<Self>, api: Session, room: Room, host: bool) {
        self.jam.epoch.set(self.jam.epoch.get().wrapping_add(1));
        self.jam.round.take();
        let id = room.id;
        let link = Link::open(api.clone(), Some(id));
        let (snapshots, rx) = mpsc::sync_channel::<Value>(8);
        // Serialize host snapshots; coalesce rapid seeks without holding GTK.
        if host {
            std::thread::spawn(move || {
                while let Ok(mut body) = rx.recv() {
                    for latest in rx.try_iter() {
                        body = latest;
                    }
                    if api
                        .mutate::<Value>(
                            Method::PATCH,
                            "jam_sessions",
                            &[("id", eq(id)), ("host_id", eq(api.owner))],
                            body,
                        )
                        .is_err()
                    {
                        break;
                    }
                }
            });
        }
        self.jam.active.replace(Some(Active {
            room,
            host,
            link,
            snapshots,
            connected: false,
            roster: Default::default(),
            refreshing: false,
            last_refresh: Instant::now(),
        }));
        self.enter_tv();
        self.refresh_jam(false);
        let epoch = self.jam.epoch.get();
        let weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(60), move || {
            let Some(s) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if s.jam.epoch.get() != epoch {
                return glib::ControlFlow::Break;
            }
            if s.jam.tv.timed_out() {
                s.notify("La TV no confirmó la reproducción. Comprueba que Ritmiq esté abierto en la TV.");
            }
            for _ in 0..32 {
                let event = s
                    .jam
                    .active
                    .borrow()
                    .as_ref()
                    .map(|a| a.link.events.try_recv());
                match event {
                    Some(Ok(Event::Joined)) => s.jam_connected(),
                    Some(Ok(Event::Broadcast(e, p))) => s.receive_jam(&e, p),
                    Some(Ok(Event::Refresh)) => s.refresh_jam(false),
                    Some(Err(mpsc::TryRecvError::Empty)) => break,
                    Some(Ok(Event::End)) => {
                        s.detach_room();
                        s.notify(LOST);
                        s.redraw_jam();
                        return glib::ControlFlow::Break;
                    }
                    _ => {
                        s.reconnect_room(false);
                        return glib::ControlFlow::Break;
                    }
                }
            }
            if s.jam
                .active
                .borrow()
                .as_ref()
                .is_some_and(|a| a.last_refresh.elapsed() >= Duration::from_secs(25))
            {
                s.refresh_jam(true);
                s.snapshot_jam();
            }
            glib::ControlFlow::Continue
        });
    }
    fn refresh_jam(self: &Rc<Self>, heartbeat: bool) {
        let Some(api) = self.cloud.session.borrow().clone() else {
            return;
        };
        let (room, host) = {
            let mut state = self.jam.active.borrow_mut();
            let Some(a) = state.as_mut() else { return };
            if a.refreshing {
                return;
            }
            a.refreshing = true;
            if heartbeat {
                a.last_refresh = Instant::now();
            }
            (a.room.clone(), a.host)
        };
        let weak = Rc::downgrade(self);
        let epoch = self.jam.epoch.get();
        glib::spawn_future_local(async move {
            let r = gio::spawn_blocking(move || api.roster(&room, host, heartbeat)).await;
            let Some(s) = weak.upgrade() else { return };
            if epoch != s.jam.epoch.get() {
                return;
            }
            if let Some(a) = s.jam.active.borrow_mut().as_mut() {
                a.refreshing = false;
            }
            match r {
                Ok(Ok(roster)) if roster.new_host.is_some() => {
                    s.reconnect_room(true);
                    return;
                }
                Ok(Ok(roster)) => {
                    if let Some(round) = s.jam.round.borrow_mut().as_mut() {
                        round.waiting.retain(|id| roster.members.contains(id));
                    }
                    if let Some(a) = s.jam.active.borrow_mut().as_mut() {
                        a.roster = roster;
                    }
                    s.try_start(false);
                }
                Ok(Err(e)) if e == LOST => {
                    s.detach_room();
                    s.notify(LOST);
                }
                _ => s.notify("No se pudo actualizar la sala."),
            }
            s.redraw_jam();
        });
    }
    fn reconnect_room(self: &Rc<Self>, immediate: bool) {
        let Some(api) = self.cloud.session.borrow().clone() else {
            return;
        };
        let id = {
            let mut active = self.jam.active.borrow_mut();
            let Some(state) = active.as_mut() else { return };
            state.connected = false;
            state.room.id
        };
        self.jam.epoch.set(self.jam.epoch.get().wrapping_add(1));
        let epoch = self.jam.epoch.get();
        let wait = if immediate {
            0
        } else {
            (2u32 << self.jam.retries.get().min(4)).min(30)
        };
        self.jam
            .retries
            .set(self.jam.retries.get().saturating_add(1));
        let weak = Rc::downgrade(self);
        if self.on_tv() {
            self.jam.tv.cancel_handoff();
            self.update_transport();
        }
        self.redraw_jam();
        glib::spawn_future_local(async move {
            if wait > 0 {
                glib::timeout_future(Duration::from_secs(wait.into())).await;
            }
            if weak.upgrade().is_none_or(|s| s.jam.epoch.get() != epoch) {
                return;
            }
            let check = api.clone();
            let result = gio::spawn_blocking(move || check.recover_room(id)).await;
            let Some(s) = weak.upgrade().filter(|s| s.jam.epoch.get() == epoch) else {
                return;
            };
            match result {
                Ok(Ok(room)) => {
                    let host = room.kind == "sync" && room.host_id == api.owner;
                    s.install_room(api, room, host);
                }
                Ok(Err(e)) if e == LOST => {
                    s.detach_room();
                    s.notify(LOST);
                    s.redraw_jam();
                }
                _ => s.reconnect_room(false),
            }
        });
    }

    fn detach_room(&self) -> Option<Active> {
        self.jam.epoch.set(self.jam.epoch.get() + 1);
        self.jam.retries.set(0);
        if self.jam.round.take().is_some() {
            self.player.borrow_mut().playing = false;
            self.stop_clock();
            self.update_transport();
        }
        self.jam.offset.set(0);
        self.jam.speakers.take();
        let previous = self.jam.active.take();
        if self.jam.tv.reset() {
            self.update_route_label();
            self.highlight();
            self.update_transport();
        }
        previous
    }
    pub(super) fn stop_jam(&self) {
        let Some(state) = self.detach_room() else {
            return;
        };
        if let Some(api) = self.cloud.session.borrow().clone() {
            let (room, host) = (state.room, state.host);
            gio::spawn_blocking(move || api.exit_room(&room, host));
        }
    }
    pub(super) fn jam_failed(&self) {
        if let Some(round) = self.jam.round.take()
            && self.following()
        {
            self.broadcast("ready", json!({"userId":self.owner(),"playId":round.id}));
        }
        self.jam_control("pause", None);
    }
    fn broadcast(&self, name: &'static str, data: Value) {
        if let Some(a) = self.jam.active.borrow().as_ref()
            && a.connected
        {
            a.link.send(name, data);
        }
    }
    fn snapshot_jam(&self) {
        if self.hosted_room().is_none() {
            return;
        }
        let (id, elapsed, playing) = self.position();
        let track = id.and_then(|id| self.catalog.borrow().shared(id));
        let playing = playing && track.is_some() && self.jam.round.borrow().is_none();
        if let Some(a) = self.jam.active.borrow_mut().as_mut() {
            a.room.current_track = track.clone();
            a.room.position_seconds = elapsed as f64;
            a.room.is_playing = playing;
            let _=a.snapshots.try_send(json!({"current_track":track,"is_playing":playing,"position_seconds":elapsed,"updated_at":now()}));
        }
    }
    fn jam_connected(self: &Rc<Self>) {
        self.jam.retries.set(0);
        let room = {
            let mut state = self.jam.active.borrow_mut();
            let Some(a) = state.as_mut() else { return };
            a.connected = true;
            a.room.clone()
        };
        if self.on_tv() {
            self.tv_connected();
        } else if self.following() {
            if self.position().2 {
                self.jam_playing(false);
            }
            if let Some(track) = room.current_track
                && track.valid()
            {
                self.jam
                    .offset
                    .set((room.position_seconds.clamp(0., 86400.) * 1000.) as u64);
                if room.is_playing && !self.follow_track(&track) {
                    self.jam.offset.set(0);
                }
            }
        } else {
            self.snapshot_jam();
        }
        self.redraw_jam();
    }
    fn follow_track(self: &Rc<Self>, track: &Shared) -> bool {
        let index = self.catalog.borrow().by_video(&track.yt_id);
        let Some(index) = index else {
            self.notify("La canción de esta Jam no está en tu biblioteca.");
            return false;
        };
        self.jam.applying.set(true);
        self.play(vec![index], 0);
        self.jam.applying.set(false);
        true
    }
    fn jam_playing(self: &Rc<Self>, play: bool) {
        if self.position().0.is_some() && self.position().2 != play {
            self.jam.applying.set(true);
            self.toggle_play();
            self.jam.applying.set(false);
        }
    }
    pub(super) fn jam_control(&self, action: &str, seconds: Option<f64>) {
        if self.hosted_room().is_none() {
            return;
        }
        if action == "pause" {
            self.jam.round.take();
        }
        self.broadcast("control", json!({"action":action,"seconds":seconds}));
        self.snapshot_jam();
    }
    pub(super) fn jam_track(self: &Rc<Self>) {
        if self.hosted_room().is_none() {
            return;
        }
        self.jam.round.take();
        let (idx, _, playing) = self.position();
        let track = idx.and_then(|i| self.catalog.borrow().shared(i));
        if !playing || track.is_none() {
            self.jam_control("pause", None);
            return;
        }
        let waiting = {
            let state = self.jam.active.borrow();
            let Some(a) = state.as_ref().filter(|a| a.connected) else {
                return;
            };
            a.roster
                .members
                .iter()
                .copied()
                .filter(|x| *x != a.room.host_id)
                .collect()
        };
        let id = self.jam.play_id.get() + 1;
        self.jam.play_id.set(id);
        self.jam.round.replace(Some(Round {
            id,
            waiting,
            started: false,
            ready: false,
        }));
        self.broadcast("prepare", json!({"playId":id,"track":track}));
        self.snapshot_jam();
        self.redraw_jam();
    }
    pub(super) fn preparing(&self) -> bool {
        self.jam.round.borrow().is_some()
    }
    pub(super) fn jam_ready(self: &Rc<Self>) {
        let offset = self.jam.offset.replace(0);
        if offset > 0 {
            self.jam_seek(offset);
        }
        let id = {
            let mut round = self.jam.round.borrow_mut();
            let Some(r) = round.as_mut().filter(|r| !r.ready) else {
                return;
            };
            r.ready = true;
            r.id
        };
        if self.following() {
            self.broadcast("ready", json!({"userId":self.owner(),"playId":id}));
        } else {
            self.try_start(false);
        }
    }
    fn try_start(self: &Rc<Self>, force: bool) {
        if self.hosted_room().is_none() {
            return;
        }
        let id = {
            let round = self.jam.round.borrow();
            let Some(r) = round
                .as_ref()
                .filter(|r| r.ready && !r.started && (force || r.waiting.is_empty()))
            else {
                return;
            };
            r.id
        };
        self.broadcast("start", json!({"playId":id,"startInMs":300}));
        self.schedule_start(id, 300);
    }
    fn schedule_start(self: &Rc<Self>, id: u64, delay: u64) {
        {
            let mut round = self.jam.round.borrow_mut();
            let Some(r) = round.as_mut().filter(|r| r.id == id && !r.started) else {
                return;
            };
            r.started = true;
        }
        let epoch = self.jam.epoch.get();
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(Duration::from_millis(delay.min(3000)), move || {
            let Some(s) = weak.upgrade() else { return };
            if s.jam.epoch.get() != epoch
                || !s
                    .jam
                    .round
                    .borrow()
                    .as_ref()
                    .is_some_and(|r| r.id == id && r.started)
            {
                return;
            }
            s.jam.round.take();
            if s.sound.loaded() && s.position().2 {
                s.resume_audio();
            }
            s.snapshot_jam();
            s.redraw_jam();
        });
    }
    fn jam_seek(&self, ms: u64) {
        self.jam.applying.set(true);
        self.seek_ms(ms);
        self.jam.applying.set(false);
    }
    fn receive_jam(self: &Rc<Self>, event: &str, p: Value) {
        let id = p["playId"].as_u64();
        match event {
            "prepare" if self.following() => {
                let (Some(id), Ok(track)) =
                    (id, serde_json::from_value::<Shared>(p["track"].clone()))
                else {
                    return;
                };
                if !track.valid() {
                    return;
                }
                self.jam_playing(false);
                self.jam.offset.set(0);
                self.jam.round.replace(Some(Round {
                    id,
                    waiting: Default::default(),
                    started: false,
                    ready: false,
                }));
                if let Some(a) = self.jam.active.borrow_mut().as_mut() {
                    a.room.current_track = Some(track.clone());
                }
                if !self.follow_track(&track) {
                    self.jam.round.take();
                    self.broadcast("ready", json!({"userId":self.owner(),"playId":id}));
                }
                self.redraw_jam();
            }
            "ready" if self.hosted_room().is_some() => {
                if let Some(r) = self.jam.round.borrow_mut().as_mut()
                    && Some(r.id) == id
                    && let Ok(user) = serde_json::from_value::<Uuid>(p["userId"].clone())
                {
                    r.waiting.remove(&user);
                }
                self.try_start(false);
            }
            "start" if self.following() => {
                if let Some(id) = id {
                    self.schedule_start(id, p["startInMs"].as_u64().unwrap_or(300));
                }
            }
            "control" if self.following() && p["speaker"] != true => {
                if !self.following_current() {
                    if p["action"] == "play" {
                        let track = self
                            .jam
                            .active
                            .borrow()
                            .as_ref()
                            .and_then(|a| a.room.current_track.clone());
                        if let Some(t) = track.filter(Shared::valid) {
                            self.follow_track(&t);
                        }
                    }
                    return;
                }
                match p["action"].as_str() {
                    Some("pause") => {
                        self.jam.round.take();
                        self.jam_playing(false);
                    }
                    Some("play") => {
                        self.jam.round.take();
                        self.jam_playing(true);
                    }
                    Some("seek") => {
                        if let Some(v) = p["seconds"].as_f64() {
                            self.jam_seek((v.clamp(0., 86400.) * 1000.) as u64);
                        }
                    }
                    _ => {}
                }
            }
            "speaker-state" if self.on_tv() => {
                self.tv_state(p);
                self.redraw_jam();
            }
            _ => {}
        }
    }
    fn following_current(&self) -> bool {
        let current = self
            .position()
            .0
            .and_then(|i| self.catalog.borrow().shared(i));
        self.jam
            .active
            .borrow()
            .as_ref()
            .and_then(|a| a.room.current_track.as_ref())
            .zip(current)
            .is_some_and(|(a, b)| a.yt_id == b.yt_id)
    }
    pub(super) fn suggest(self: &Rc<Self>, idx: usize) {
        let Some(track) = self.catalog.borrow().shared(idx) else {
            return;
        };
        let (room, position) = {
            let state = self.jam.active.borrow();
            let Some(a) = state.as_ref() else { return };
            (
                a.room.id,
                a.roster.queue.last().map_or(0., |q| q.position + 1.),
            )
        };
        self.social_task(move|api|api.mutate::<Value>(Method::POST,"jam_queue",&[],json!({"session_id":room,"suggested_by":api.owner,"track":track,"position":position})),|s,_|{
            s.refresh_jam(false);s.notify("Sugerencia añadida a la Jam.");
        });
    }
    pub(super) fn jam_page(self: &Rc<Self>, page: &gtk::Box) {
        page.set_spacing(12);
        page.append(&heading("Jam", 2));
        page.add_css_class("jam-dialog");
        if !self.connected() {
            self.account_page(page);
            return;
        }
        if self.social.busy.get() {
            note(page, "Conectando…");
        }
        let state = self.jam.active.borrow();
        let Some(a) = state.as_ref() else {
            let signal = Icon::Radio.image(30);
            signal.add_css_class("jam-signal");
            signal.set_halign(Align::Center);
            page.append(&signal);
            note(
                page,
                "Escucha con amigos o controla la reproducción de tu TV. En una Jam sincronizada solo se reproducen canciones de tu biblioteca.",
            );
            let create = ui::button(
                "Crear una Jam",
                Some(Icon::Radio),
                ui::Variant::Primary,
                ui::Size::Medium,
            );
            create.set_halign(Align::Fill);
            self.click(&create, |s| s.join_jam(None, None));
            page.append(&create);
            page.append(&label("Unirse a una Jam", "setting-name"));
            let line = row(8);
            let entry = field(&line, "Código o enlace de la Jam", "", 80);
            let join = button("Unirme", Icon::Headphones);
            entry.connect_activate(glib::clone!(
                #[weak]
                join,
                move |_| join.emit_clicked()
            ));
            self.click(&join, move |s| s.join_jam(Some(entry.text().into()), None));
            line.append(&join);
            page.append(&line);
            page.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
            let tv = button("Buscar mis televisores", Icon::Tv);
            tv.set_halign(Align::Start);
            self.click(&tv, |s| {
                s.social_task(
                    |api| {
                        let since = glib::DateTime::now_utc()
                            .unwrap()
                            .add_seconds(-180.)
                            .unwrap()
                            .format_iso8601()
                            .unwrap();
                        api.get(
                            "rest/v1/jam_sessions",
                            &[
                                ("host_id", eq(api.owner)),
                                ("kind", "eq.speaker".into()),
                                ("updated_at", format!("gt.{since}")),
                                ("order", "updated_at.desc".into()),
                            ],
                        )
                    },
                    |s, rooms: Vec<Room>| {
                        if rooms.is_empty() {
                            s.notify("No hay televisores activos en tu cuenta.");
                        }
                        s.jam.speakers.replace(rooms);
                    },
                )
            });
            page.append(&tv);
            for r in self.jam.speakers.borrow().iter() {
                let line = detail(
                    Icon::Tv,
                    &r.code,
                    r.current_track.as_ref().map_or("En espera", |t| &t.title),
                );
                let connect = button("Conectar", Icon::Cast);
                let code = r.code.clone();
                self.click(&connect, move |s| s.join_jam(Some(code.clone()), None));
                line.append(&connect);
                page.append(&line);
            }
            return;
        };
        let room = &a.room;
        let speaker = room.kind == "speaker";
        let sub = if !a.connected {
            "Conectando…"
        } else if speaker {
            "Mando de TV"
        } else if a.host {
            "Anfitrión"
        } else {
            "Siguiendo al anfitrión"
        };
        let line = detail(
            if speaker { Icon::Tv } else { Icon::Radio },
            &room.code,
            &format!("{sub} · {} participantes", a.roster.members.len()),
        );
        let copy = ui::icon_button(Icon::Copy, "Copiar enlace de Jam");
        let link = format!("https://ritmiq.app/jam/{}", room.code);
        self.click(&copy, move |s| {
            s.root.clipboard().set_text(&link);
            s.notify("Enlace copiado.");
        });
        line.append(&copy);
        let leave = button(if a.host { "Finalizar" } else { "Salir" }, Icon::LogOut);
        self.click(&leave, |s| {
            s.stop_jam();
            s.redraw_jam();
        });
        line.append(&leave);
        page.append(&line);
        if let Some(track) = &room.current_track {
            page.append(&detail(
                Icon::Music,
                &track.title,
                track.artist.as_deref().unwrap_or_default(),
            ));
        }
        if speaker {
            let controls = row(8);
            for (event, icon, title) in [
                (Command::Previous, Icon::SkipBack, "Anterior"),
                if room.is_playing {
                    (Command::Pause, Icon::Pause, "Pausar")
                } else {
                    (Command::Play, Icon::Play, "Reproducir")
                },
                (Command::Next, Icon::SkipForward, "Siguiente"),
            ] {
                let b = ui::icon_button(icon, title);
                self.click(&b, move |s| {
                    s.tv_control(event.clone());
                    s.redraw_jam();
                });
                controls.append(&b);
            }
            controls.append(&label(&model::time(room.position_seconds as u64), "time"));
            if let Some(duration) = room
                .current_track
                .as_ref()
                .and_then(|t| t.duration_seconds)
                .filter(|n| *n > 0)
            {
                for (offset, icon, caption) in [
                    (-10., Icon::ChevronLeft, "Retroceder 10 segundos"),
                    (10., Icon::ChevronRight, "Avanzar 10 segundos"),
                ] {
                    let b = ui::icon_button(icon, caption);
                    self.click(&b, move |s| {
                        let pos = s
                            .jam
                            .active
                            .borrow()
                            .as_ref()
                            .map(|a| a.room.position_seconds);
                        if let Some(pos) = pos {
                            s.tv_control(Command::Seek((pos + offset).clamp(0., duration as f64)));
                            s.redraw_jam();
                        }
                    });
                    controls.append(&b);
                }
            }
            if let Some(track) = self
                .position()
                .0
                .and_then(|i| self.catalog.borrow().shared(i))
            {
                let b = ui::icon_button(Icon::Cast, "Enviar la canción local a la TV");
                self.click(&b, move |s| {
                    s.tv_control(Command::Track(track.clone()));
                    s.redraw_jam();
                });
                controls.append(&b);
            }
            controls.set_sensitive(a.connected);
            page.append(&controls);
        }
        if a.host {
            for &member in a.roster.members.iter().filter(|id| **id != room.host_id) {
                let Some(name) = a.roster.names.get(&member) else {
                    continue;
                };
                let line = detail(Icon::User, name, "Invitado");
                for (transfer, title, icon) in [
                    (true, "Pasar el control", Icon::Users),
                    (false, "Expulsar de la Jam", Icon::UserMinus),
                ] {
                    let b = ui::icon_button(icon, title);
                    b.set_sensitive(a.connected);
                    let id = room.id;
                    let prompt = format!("{title}: {name}.");
                    self.click(&b, move |s| {
                        let epoch = s.jam.epoch.get();
                        let weak = Rc::downgrade(s);
                        ui::confirm(&s.root, title, &prompt, "Confirmar", move || {
                            let Some(s) = weak.upgrade().filter(|s| {
                                s.jam.epoch.get() == epoch && s.hosted_room() == Some(id)
                            }) else {
                                return;
                            };
                            s.social_task(
                                move |api| api.manage_member(id, member, transfer),
                                move |s, _| {
                                    if s.jam.epoch.get() == epoch {
                                        if transfer {
                                            s.reconnect_room(true);
                                        } else {
                                            s.refresh_jam(false);
                                        }
                                    }
                                },
                            );
                        });
                    });
                    line.append(&b);
                }
                page.append(&line);
            }
            let invite = button("Invitar desde Amigos", Icon::UserPlus);
            self.link(&invite, View::Friends);
            page.append(&invite);
            if self.preparing() {
                let start = button("Iniciar sin esperar", Icon::Play);
                self.click(&start, |s| s.try_start(true));
                page.append(&start);
            }
        }
        page.append(&heading("Sugerencias", 2));
        if a.roster.queue.is_empty() {
            note(
                page,
                "Usa el menú de una canción para proponerla en esta Jam.",
            );
        }
        for item in &a.roster.queue {
            let line = detail(
                Icon::Music,
                &item.track.title,
                item.track.artist.as_deref().unwrap_or_default(),
            );
            let (room, id) = (room.id, item.id);
            if a.host
                && let Some(i) = self.catalog.borrow().by_video(&item.track.yt_id)
            {
                let b = ui::icon_button(Icon::Play, "Reproducir sugerencia");
                self.click(&b, move |s| {
                    s.play(vec![i], 0);
                    s.social_task(
                        move |api| {
                            api.mutate::<Value>(
                                Method::PATCH,
                                "jam_queue",
                                &[("id", eq(id)), ("session_id", eq(room))],
                                json!({"played_at":now()}),
                            )
                        },
                        |s, _| s.refresh_jam(false),
                    );
                });
                line.append(&b);
            }
            if a.host || self.owner() == item.suggested_by.to_string() {
                let b = ui::icon_button(Icon::X, "Quitar sugerencia");
                self.click(&b, move |s| {
                    s.social_task(
                        move |api| {
                            api.mutate::<Value>(
                                Method::DELETE,
                                "jam_queue",
                                &[("id", eq(id)), ("session_id", eq(room))],
                                Value::Null,
                            )
                        },
                        |s, _| s.refresh_jam(false),
                    )
                });
                line.append(&b);
            }
            page.append(&line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::social::mock;
    use super::*;
    #[test]
    fn codes_and_links_are_strict() {
        assert_eq!(code(" https://ritmiq.app/jam/ab12cD ").unwrap(), "AB12CD");
        for s in [
            "https://other.invalid/jam/AB12CD",
            "ABÉ123",
            "AB12CD?x",
            "ABC/12",
            "12345",
        ] {
            assert!(code(s).is_err());
        }
        assert!(code(&new_code()).is_ok());
    }
    #[test]
    fn tv_with_same_account_keeps_host_membership() {
        let owner = Uuid::new_v4();
        let id = Uuid::new_v4();
        let (api, server) = mock(
            owner,
            vec![(
                "GET /rest/v1/jam_sessions",
                json!([{"id":id,"host_id":owner,"code":"TEST12","kind":"speaker","position_seconds":5.5,"is_playing":true}]),
            )],
        );
        let tv = api.join(Some("test12".into())).unwrap();
        assert_eq!(tv.kind, "speaker");
        api.exit_room(&tv, false).unwrap();
        let calls = server.join().unwrap();
        assert!(calls[0].0.contains("code=eq.TEST12"));
        assert_eq!(calls.len(), 1);
    }
    #[test]
    fn host_creation_and_guest_exit_are_scoped() {
        let me = Uuid::new_v4();
        let host = Uuid::new_v4();
        let id = Uuid::new_v4();
        let (api, server) = mock(
            me,
            vec![
                (
                    "POST /rest/v1/jam_sessions",
                    json!([{"id":id,"host_id":me,"kind":"sync","code":"ABC123","position_seconds":0,"is_playing":false}]),
                ),
                ("POST /rest/v1/jam_participants", json!([{"user_id":me}])),
                ("DELETE /rest/v1/jam_sessions", json!([{"id":id}])),
                (
                    "GET /rest/v1/jam_sessions",
                    json!([{"id":id,"host_id":host,"kind":"sync","code":"ABC123","position_seconds":0,"is_playing":false}]),
                ),
                ("POST /rest/v1/jam_participants", json!([{"user_id":me}])),
                (
                    "GET /rest/v1/jam_participants",
                    json!([{"user_id":host,"role":"host"},{"user_id":me,"role":"guest"}]),
                ),
                ("GET /rest/v1/jam_queue", json!([])),
                ("GET /rest/v1/profiles", json!([])),
                ("DELETE /rest/v1/jam_participants", json!([{"user_id":me}])),
            ],
        );
        let own = api.join(None).unwrap();
        api.exit_room(&own, true).unwrap();
        let room = api.join(Some("ABC123".into())).unwrap();
        assert_eq!(api.roster(&room, false, false).unwrap().members.len(), 2);
        api.exit_room(&room, false).unwrap();
        let calls = server.join().unwrap();
        assert_eq!(calls[1].1["role"], "host");
        assert!(calls[2].0.contains(&format!("host_id=eq.{me}")));
        assert_eq!(calls[4].1["role"], "guest");
        assert!(calls[8].0.contains(&format!("user_id=eq.{me}")));
        assert!(calls[8].0.contains("role=eq.guest"));
    }
    #[test]
    fn moderation_and_reconnect_never_restore_removed_membership() {
        let me = Uuid::new_v4();
        let guest = Uuid::new_v4();
        let id = Uuid::new_v4();
        let (api, server) = mock(
            me,
            vec![
                ("POST /rest/v1/rpc/jam_transfer_host", Value::Null),
                (
                    "DELETE /rest/v1/jam_participants",
                    json!([{"user_id":guest}]),
                ),
                (
                    "GET /rest/v1/jam_sessions",
                    json!([{"id":id,"host_id":guest,"kind":"sync","code":"ABC123","position_seconds":0,"is_playing":false}]),
                ),
                ("GET /rest/v1/jam_participants", json!([])),
            ],
        );
        assert!(api.manage_member(id, me, true).is_err());
        api.manage_member(id, guest, true).unwrap();
        api.manage_member(id, guest, false).unwrap();
        assert!(api.recover_room(id).is_err());
        let calls = server.join().unwrap();
        assert_eq!(calls[0].1["p_new_host_id"], json!(guest));
        assert!(calls[1].0.contains(&format!("session_id=eq.{id}")));
        assert!(calls[1].0.contains("role=eq.guest"));
    }
}

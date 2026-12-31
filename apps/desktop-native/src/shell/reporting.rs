//! Account listening events. Playback time comes from the audio engine, not the slider.
use super::{remote::Session, *};
use gtk::gio;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use uuid::Uuid;

#[derive(Default)]
struct Meter {
    last: Option<(u64, Instant)>,
    listened: u64,
    qualified: bool,
    event: Option<Value>,
}

impl Meter {
    fn advance(&mut self, position: u64, now: Instant) -> bool {
        let Some((old, at)) = self.last.replace((position, now)) else {
            return false;
        };
        let delta = position.saturating_sub(old);
        let elapsed = now.saturating_duration_since(at).as_millis() as u64;
        if delta == 0 || delta > elapsed + 500 {
            return false;
        }
        self.listened = self.listened.saturating_add(delta);
        true
    }

    fn qualifies(&mut self, duration: u64) -> bool {
        let threshold = if duration == 0 {
            30000
        } else {
            duration.min(100000) * 3 / 10
        };
        if self.qualified || self.listened < threshold {
            return false;
        }
        self.qualified = true;
        true
    }
}

#[derive(Default)]
struct Live {
    sequence: AtomicU64,
    published: Mutex<Option<String>>,
}
impl Live {
    fn submit(self: &Arc<Self>, api: Session, update: Option<Value>) {
        let seq = self.sequence.fetch_add(1, Ordering::SeqCst) + 1;
        let state = self.clone();
        gio::spawn_blocking(move || {
            let Ok(mut previous) = state.published.lock() else {
                return;
            };
            if seq != state.sequence.load(Ordering::SeqCst) {
                return;
            }
            if let Some(row) = update {
                if api.write_presence(&row).is_ok() {
                    *previous = row["started_at"].as_str().map(str::to_owned);
                }
            } else if let Some(start) = previous.take() {
                // Never delete a more recent presence written by another device.
                let _ = api.clear_presence(&start);
            }
        });
    }
}

#[derive(Default)]
pub(super) struct Reporting {
    meter: RefCell<Meter>,
    recent: RefCell<HashMap<String, Instant>>,
    publishing: Cell<bool>,
    retry: Cell<bool>,
    heartbeat: Cell<Option<Instant>>,
    live: RefCell<Arc<Live>>,
}
impl Reporting {
    pub fn reset(&self) {
        self.meter.take();
        self.recent.borrow_mut().clear();
        self.publishing.set(false);
        self.retry.set(false);
        self.heartbeat.take();
        self.live.take();
    }
}

impl Shell {
    pub(super) fn report_seek(&self) {
        self.reporting.meter.borrow_mut().last = None;
    }

    pub(super) fn hide_presence(&self) {
        if self.reporting.heartbeat.take().is_some()
            && let Some(api) = self.cloud.session.borrow().clone()
        {
            self.reporting.live.borrow().submit(api, None);
        }
    }

    pub(super) fn finish_listen(&self, reset: bool) {
        self.hide_presence();
        let mut meter = self.reporting.meter.borrow_mut();
        meter.last = None;
        let seconds = ((meter.listened + 500) / 1000).max(1);
        if let Some(event) = meter.event.as_mut()
            && event["duration_played_seconds"].as_u64() != Some(seconds)
            && let Some(api) = self.cloud.session.borrow().as_ref()
            && let Some(db) = self.cloud.store.borrow().as_ref()
        {
            event["duration_played_seconds"] = json!(seconds);
            if let Err(e) = db.queue_play(api.owner, event) {
                eprintln!("{e}");
            }
        }
        if reset {
            *meter = Meter::default();
        }
    }

    pub(super) fn report_progress(self: &Rc<Self>, ms: u64) {
        if self.demo || self.preparing() {
            return;
        }
        let session = self.cloud.session.borrow();
        let Some(api) = session.as_ref() else {
            return;
        };
        let p = self.player.borrow();
        let Some(id) = p.current().filter(|_| p.playing) else {
            return;
        };
        let catalog = self.catalog.borrow();
        let Some(track) = catalog.cloud.tracks.get(&id) else {
            return;
        };
        let Some(yt) = track.yt.as_deref().filter(|s| sync::valid_video(s)) else {
            return;
        };
        let t = &catalog.media[id];
        let now = Instant::now();
        let duration = p.duration_ms.unwrap_or(t.seconds * 1000);
        let mut meter = self.reporting.meter.borrow_mut();
        if !meter.advance(ms, now) {
            return;
        }
        let visible = self.social.profile.borrow().as_ref().is_some_and(|person| {
            person.user_id == api.owner && person.show_activity == Some(true)
        });
        if !visible {
            self.hide_presence();
        }
        let publish = visible
            && self
                .reporting
                .heartbeat
                .get()
                .is_none_or(|last| last.elapsed() >= Duration::from_secs(30));
        let record = meter.qualifies(duration);
        if !record && !publish {
            return;
        }
        let mut row = json!({"user_id":api.owner,"yt_id":yt,"title":t.title,"artist":t.artist,
            "duration_seconds":duration.div_ceil(1000),"cover_url":track.cover_url});
        if publish {
            let mut presence = row.clone();
            presence["position_seconds"] = json!(ms / 1000);
            let at = glib::DateTime::now_utc().unwrap();
            presence["started_at"] = json!(at.format_iso8601().unwrap().as_str());
            presence["expires_at"] = json!(
                at.add_seconds(120.)
                    .unwrap()
                    .format_iso8601()
                    .unwrap()
                    .as_str()
            );
            self.reporting.heartbeat.set(Some(now));
            self.reporting
                .live
                .borrow()
                .submit(api.clone(), Some(presence));
        }
        if !record {
            return;
        }
        let mut recent = self.reporting.recent.borrow_mut();
        recent.retain(|_, at| at.elapsed() < Duration::from_secs(60));
        if recent.contains_key(yt) {
            return;
        }
        row["id"] = json!(Uuid::new_v4());
        row["track_id"] = json!(track.id);
        row["played_at"] = json!(social::now());
        row["source"] = json!("youtube");
        row["duration_played_seconds"] = json!(((meter.listened + 500) / 1000).max(1));
        let saved = self
            .cloud
            .store
            .borrow()
            .as_ref()
            .is_some_and(|db| db.queue_play(api.owner, &row).is_ok());
        if saved {
            recent.insert(yt.to_owned(), now);
            meter.event = Some(row);
            self.flush_plays();
        } else {
            meter.qualified = false;
            self.notify("No se pudo guardar la escucha en este equipo.");
        }
    }

    pub(super) fn flush_plays(self: &Rc<Self>) {
        let Some(api) = self.cloud.session.borrow().clone() else {
            return;
        };
        let owner = api.owner;
        if self.reporting.publishing.get() || self.reporting.retry.get() {
            return;
        }
        let Some(rows) = self
            .cloud
            .store
            .borrow()
            .as_ref()
            .and_then(|db| db.pending_plays(owner).ok())
            .filter(|r| !r.is_empty())
        else {
            return;
        };
        self.reporting.publishing.set(true);
        let weak = Rc::downgrade(self);
        let epoch = self.cloud.epoch.get();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || api.send_plays(&rows).map(|_| rows)).await;
            let Some(s) = weak.upgrade().filter(|s| s.cloud.epoch.get() == epoch) else {
                return;
            };
            s.reporting.publishing.set(false);
            let acknowledged = if let Ok(Ok(sent)) = result {
                s.cloud
                    .store
                    .borrow_mut()
                    .as_mut()
                    .is_some_and(|db| db.acknowledge_plays(owner, &sent).is_ok())
            } else {
                false
            };
            if acknowledged {
                s.flush_plays();
                if !s.reporting.publishing.get() {
                    s.refresh_activity();
                }
            } else {
                s.reporting.retry.set(true);
                s.notify("Escucha guardada en el equipo. Se reintentará la sincronización.");
                glib::timeout_add_seconds_local_once(60, move || {
                    if let Some(s) = weak.upgrade().filter(|s| s.cloud.epoch.get() == epoch) {
                        s.reporting.retry.set(false);
                        s.flush_plays();
                    }
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Requires private GTK and a synthetic account"]
    fn isolated_reporting() {
        assert_eq!(std::env::var("GDK_BACKEND").as_deref(), Ok("broadway"));
        gtk::init().unwrap();
        theme::install().unwrap();
        let s = Shell::local();
        let tmp = tempfile::tempdir().unwrap();
        s.cloud
            .store
            .replace(Some(store::Store::open(tmp.path().into()).unwrap()));
        let owner = Uuid::new_v4();
        let now = social::now();
        let (api, server) = social::mock(
            owner,
            vec![
                ("POST /rest/v1/play_history", json!([])),
                ("GET /rest/v1/profiles", json!([{"timezone":"UTC"}])),
                (
                    "GET /rest/v1/user_streaks",
                    json!([{"current_streak":1,"last_played_date":&now[..10]}]),
                ),
                (
                    "GET /rest/v1/play_history",
                    json!([{"yt_id":"demo0000000","played_at":now,"duration_seconds":100,"duration_played_seconds":30}]),
                ),
                ("GET /rest/v1/streak_milestones", json!([])),
                ("GET /rest/v1/hour_milestones", json!([])),
                ("POST /rest/v1/presence", json!([])),
                ("DELETE /rest/v1/presence", json!([])),
            ],
        );
        s.cloud.session.replace(Some(api));
        s.catalog.replace(Catalog::default());
        s.player.borrow_mut().play(vec![0], 0);
        s.player.borrow_mut().duration_ms = Some(100_000);
        let sample = |ms| {
            s.reporting.meter.borrow_mut().last =
                Some((0, Instant::now() - Duration::from_millis(ms)));
            s.report_progress(ms);
        };
        sample(31_000);
        assert!(s.reporting.meter.borrow().event.is_none());
        s.catalog.borrow_mut().cloud.tracks.insert(
            0,
            sync::Identity {
                id: Uuid::new_v4(),
                yt: Some("demo0000000".into()),
                cover_url: None,
                metadata_edited: false,
            },
        );
        sample(30_000);
        assert!(s.reporting.meter.borrow().event.is_some());
        assert!(s.reporting.heartbeat.get().is_none());
        let context = glib::MainContext::default();
        let until = |ready: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !ready() {
                assert!(Instant::now() < deadline, "Tiempo de espera agotado");
                context.block_on(glib::timeout_future(Duration::from_millis(10)));
            }
        };
        until(&|| !s.reporting.publishing.get() && !s.home_history().1.is_empty());
        assert!(
            s.cloud
                .store
                .borrow()
                .as_ref()
                .unwrap()
                .pending_plays(owner)
                .unwrap()
                .is_empty()
        );
        s.social.profile.replace(Some(
            serde_json::from_value(json!({"user_id":owner,"show_activity":true})).unwrap(),
        ));
        sample(500);
        until(&|| {
            s.reporting
                .live
                .borrow()
                .published
                .try_lock()
                .is_ok_and(|v| v.is_some())
        });
        s.hide_presence();
        until(&|| server.is_finished());
        let calls = server.join().unwrap();
        assert_eq!(calls[0].1[0]["duration_played_seconds"], 30);
        assert_eq!(calls[6].1["user_id"], json!(owner));
        assert!(
            calls
                .iter()
                .all(|(_, data)| !data.to_string().contains("file_path"))
        );
    }
    #[test]
    fn authenticated_events_and_conditional_presence_cleanup() {
        let owner = Uuid::new_v4();
        let (api, server) = social::mock(
            owner,
            vec![
                ("POST /rest/v1/play_history?on_conflict=id", json!([])),
                ("POST /rest/v1/presence?on_conflict=user_id", json!([])),
                ("DELETE /rest/v1/presence?", json!([])),
            ],
        );
        let event = json!({"id":Uuid::new_v4(),"user_id":owner,"duration_played_seconds":30});
        assert!(
            api.send_plays(&[json!({"id":Uuid::new_v4(),"user_id":Uuid::new_v4()})])
                .is_err()
        );
        api.send_plays(std::slice::from_ref(&event)).unwrap();
        let time = "2026-12-31T12:30:25Z";
        api.write_presence(&json!({"user_id":owner,"started_at":time}))
            .unwrap();
        api.clear_presence(time).unwrap();
        let requests = server.join().unwrap();
        assert_eq!(requests[0].1[0], event);
        assert_eq!(requests[1].1["started_at"], time);
        assert!(requests[2].0.contains(&format!("user_id=eq.{owner}")));
        assert!(
            requests[2]
                .0
                .contains("started_at=eq.2026-12-31T12%3A30%3A25Z")
        );
    }
    #[test]
    fn elapsed_excludes_seeks_stalls_and_pauses() {
        let mut m = Meter::default();
        let start = Instant::now();
        for (t, p) in [
            (0, 0),
            (500, 500),
            (750, 75000),
            (1000, 75000),
            (1250, 75250),
            (1500, 1000),
        ] {
            m.advance(p, start + Duration::from_millis(t));
        }
        assert_eq!(m.listened, 750);
        m.last = None;
        m.advance(80000, start + Duration::from_secs(600));
        assert!(!m.qualifies(10_000));
        m.advance(82250, start + Duration::from_millis(602250));
        assert!(m.qualifies(10_000));
        assert!(!m.qualifies(10_000));
        for duration in [0, 240_000] {
            let mut m = Meter {
                listened: 29_999,
                ..Default::default()
            };
            assert!(!m.qualifies(duration));
            m.listened += 1;
            assert!(m.qualifies(duration));
        }
    }
    #[test]
    fn offline_events_are_scoped_and_late_acks_preserve_newer_duration() {
        let dir = tempfile::tempdir().unwrap();
        let owner = Uuid::new_v4();
        let other = Uuid::new_v4();
        let mut event = json!({"id":Uuid::new_v4(),"user_id":owner,"duration_played_seconds":30});
        let db = store::Store::open(dir.path().into()).unwrap();
        assert!(db.queue_play(other, &event).is_err());
        db.queue_play(owner, &event).unwrap();
        drop(db);
        let mut db = store::Store::open(dir.path().into()).unwrap();
        assert!(db.pending_plays(other).unwrap().is_empty());
        let sent = db.pending_plays(owner).unwrap();
        event["duration_played_seconds"] = json!(120);
        db.queue_play(owner, &event).unwrap();
        db.acknowledge_plays(owner, &sent).unwrap();
        assert_eq!(db.pending_plays(owner).unwrap(), [event.clone()]);
        db.acknowledge_plays(owner, &[event]).unwrap();
        assert!(db.pending_plays(owner).unwrap().is_empty());
    }
}

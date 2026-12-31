use crate::layout::*;
use ritmiq_playback::{Queue, rq_next, rq_previous};

pub struct Track {
    pub title: &'static str,
    pub artist: &'static str,
    pub album: &'static str,
    pub seconds: u32,
    pub saved: bool,
    pub art: Option<usize>,
}

include!("../../assets/demo.rs");

pub fn artwork(id: usize) -> &'static str {
    ART[id % ART.len()]
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Home,
    Account,
    Library,
    Downloads,
    Friends,
    Welcome(usize),
    Award {
        hours: bool,
        value: u32,
    },
    ShareTrack(usize),
    ShareList(usize),
    Jam,
    Settings,
    Playlist(usize),
    Search(String),
    Artist(String),
    Album(String, String),
    MusicAlbum {
        artist: String,
        title: String,
        id: String,
    },
    Stats,
    History,
    Profile,
    Save(Vec<usize>),
    EditList(Option<usize>, Vec<usize>),
    AddSongs(usize),
    Help,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Panel {
    Queue,
    Artist,
    Lyrics,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub sidebar: i32,
    pub center: i32,
    pub queue: bool,
    pub detail: Option<Panel>,
    pub compact: bool,
}

#[derive(Default, Debug)]
pub struct Panels {
    queue: bool,
    detail: Option<Panel>,
    queue_last: bool,
}

impl Panels {
    pub fn layout(&self, width: i32, height: i32) -> Layout {
        let both_fit = width >= FRAME + SIDEBAR + MIN_CENTER + QUEUE + NOW_PLAYING;
        let queue = self.queue && (self.detail.is_none() || both_fit || self.queue_last);
        let detail = if queue && !both_fit {
            None
        } else {
            self.detail
        };
        let available = width
            - FRAME
            - if queue { QUEUE } else { 0 }
            - if detail.is_some() { NOW_PLAYING } else { 0 };
        let sidebar = if available - SIDEBAR < MIN_CENTER {
            RAIL
        } else {
            SIDEBAR
        };
        Layout {
            sidebar,
            center: available - sidebar,
            queue,
            detail,
            compact: player_height(height) == 60,
        }
    }

    // At small widths the most recently requested panel takes the shared slot.
    // Re-expanding the window restores both panels in their original order.
    pub fn toggle(&mut self, panel: Panel, visible: Layout) {
        match panel {
            Panel::Queue => {
                self.queue = !visible.queue;
                self.queue_last = self.queue;
            }
            _ => {
                self.detail = (visible.detail != Some(panel)).then_some(panel);
                self.queue_last = self.detail.is_none();
            }
        }
    }

    pub fn top(&self) -> Option<Panel> {
        if self.queue_last && self.queue {
            Some(Panel::Queue)
        } else {
            self.detail.or(self.queue.then_some(Panel::Queue))
        }
    }
}

#[derive(Default)]
pub struct Player {
    pub tracks: Vec<usize>,
    pub queue: Queue,
    pub playing: bool,
    pub duration_ms: Option<u64>,
    pub revision: u64,
}

impl Player {
    pub fn current(&self) -> Option<usize> {
        self.tracks.get(self.queue.index as usize).copied()
    }
    pub fn position(&self) -> u64 {
        self.queue.position_ms / 1000
    }
    pub fn duration(&self) -> u64 {
        self.duration_ms
            .map(|ms| ms.div_ceil(1000))
            .unwrap_or_else(|| {
                self.current()
                    .and_then(|id| TRACKS.get(id))
                    .map_or(0, |t| t.seconds as u64)
            })
    }
    pub fn select(&mut self, index: usize) {
        if index < self.tracks.len() {
            self.revision = self.revision.wrapping_add(1);
            self.duration_ms = None;
            self.queue.index = index as u32;
            self.queue.position_ms = 0;
            self.playing = true;
        }
    }
    pub fn play(&mut self, tracks: Vec<usize>, index: usize) {
        if index >= tracks.len() {
            return;
        }
        self.tracks = tracks;
        self.queue.count = self.tracks.len() as u32;
        self.select(index);
    }
    pub fn toggle(&mut self) {
        if self.current().is_some() {
            if self.position() >= self.duration() {
                self.seek(0);
            }
            self.playing = !self.playing;
        }
    }
    pub fn seek(&mut self, seconds: u64) {
        self.queue.position_ms = seconds.min(self.duration()) * 1000;
    }
    pub fn next(&mut self, random: u32, automatic: bool) {
        if self.current().is_none() {
            return;
        }
        let mut state = self.queue;
        if !automatic && state.repeat_mode == 2 {
            state.repeat_mode = 0;
        }
        let next = rq_next(state, random);
        if next == self.queue.count {
            self.revision = self.revision.wrapping_add(1);
            self.playing = false;
            self.queue.position_ms = self.duration_ms.unwrap_or_else(|| self.duration() * 1000);
        } else {
            self.select(next as usize);
        }
    }
    pub fn previous(&mut self) {
        self.select(rq_previous(self.queue) as usize);
    }
    pub fn tick(&mut self, milliseconds: u64, random: u32) -> bool {
        if !self.playing {
            return false;
        }
        self.queue.position_ms += milliseconds;
        if self.position() < self.duration() {
            return false;
        }
        self.next(random, true);
        true
    }
    pub fn append(&mut self, id: usize) {
        self.tracks.push(id);
        self.queue.count = self.tracks.len() as u32;
    }
    pub fn play_next(&mut self, id: usize) {
        let next = (self.queue.index as usize + 1).min(self.tracks.len());
        self.tracks.insert(next, id);
        self.queue.count = self.tracks.len() as u32;
    }
    pub fn remove(&mut self, index: usize) {
        if index <= self.queue.index as usize || index >= self.tracks.len() {
            return;
        }
        self.tracks.remove(index);
        self.queue.count -= 1;
    }
    pub fn clear_upcoming(&mut self) {
        self.tracks.truncate(self.queue.index as usize + 1);
        self.queue.count = self.tracks.len() as u32;
    }
    pub fn move_upcoming(&mut self, from: usize, to: usize) {
        if from.min(to) <= self.queue.index as usize || from.max(to) >= self.tracks.len() {
            return;
        }
        let id = self.tracks.remove(from);
        self.tracks.insert(to, id);
    }
}

pub fn time(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

pub fn matches(query: &str) -> Vec<usize> {
    let query = fold(query);
    TRACKS
        .iter()
        .enumerate()
        .filter(|(_, track)| {
            [track.title, track.artist, track.album]
                .iter()
                .any(|field| fold(field).contains(&query))
        })
        .map(|(i, _)| i)
        .collect()
}

pub fn fold(value: &str) -> String {
    gtk::glib::normalize(
        value.trim().to_lowercase(),
        gtk::glib::NormalizeMode::Default,
    )
    .chars()
    .filter(|c| !matches!(c, '\u{0300}'..='\u{036f}'))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_keep_controls_reachable() {
        let mut p = Panels::default();
        for w in 934..=2560 {
            p = Panels::default();
            p.toggle(Panel::Queue, p.layout(w, 680));
            p.toggle(Panel::Artist, p.layout(w, 680));
            let l = p.layout(w, 680);
            assert!(l.center >= MIN_CENTER && l.compact);
            assert_eq!(l.detail, Some(Panel::Artist));
            assert_eq!(l.queue, w >= 1440);
            assert_eq!(
                l.center + l.sidebar + FRAME + NOW_PLAYING + if l.queue { QUEUE } else { 0 },
                w
            );
        }
        assert_eq!(p.layout(934, 1000).center, 450);
        assert_eq!(p.layout(1680, 680).center, 680);
        p.toggle(Panel::Queue, p.layout(934, 1000));
        assert_eq!(p.layout(934, 1000).detail, None);
        assert_eq!(p.layout(1680, 680).detail, Some(Panel::Artist));
    }
    #[test]
    fn end_repeat_and_pause() {
        let mut p = Player::default();
        p.play(vec![0, 1], 0);
        p.toggle();
        assert!(!p.tick(300_000, 0));
        assert_eq!(p.position(), 0);
        p.toggle();
        p.queue.repeat_mode = 2;
        assert!(p.tick(225_000, 0));
        assert_eq!(p.current(), Some(0));
        p.next(0, false);
        assert_eq!(p.current(), Some(1));
        p.queue.repeat_mode = 0;
        p.tick(256_000, 0);
        assert!(!p.playing);
        p.toggle();
        assert_eq!(p.position(), 0);
        p.queue.repeat_mode = 1;
        p.next(0, true);
        assert_eq!(p.current(), Some(0));
    }
    #[test]
    fn edit_queue_preserves_current() {
        let mut p = Player::default();
        p.play(vec![0, 1, 2], 1);
        p.append(3);
        p.move_upcoming(3, 2);
        p.move_upcoming(2, 1);
        p.remove(1);
        assert_eq!(p.tracks, [0, 1, 3, 2]);
        p.seek(10);
        p.previous();
        assert_eq!((p.current(), p.position()), (Some(1), 0));
        p.clear_upcoming();
        assert_eq!(p.queue.count, 2);
        p.queue.shuffle = 1;
        p.next(10, false);
        assert_eq!(p.current(), Some(0));
    }
    #[test]
    fn fixture_and_search() {
        assert_eq!(TRACKS.len(), 48);
        assert_eq!(matches(" atlas SUR ").len(), 6);
        assert!(matches("Meridiano").contains(&0));
        assert!(matches("空白").is_empty());
        assert_eq!(time(225), "3:45");
    }
}

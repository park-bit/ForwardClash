//! Background client for the desktop window.
//!
//! Thumbnail fetching and decoding run separately from control requests.

use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui::ColorImage;
use serde_json::Value;

use crate::client;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Slot {
    Devices,
    Overview,
    Clip,
    ClipHistory,
    Files,
    Threads,
    Thread,
    Doctor,
    Photos,
    Timeline,
}

enum Job {
    Get {
        slot: Slot,
        path: String,
    },
    Post {
        slot: Slot,
        path: String,
        body: Value,
        refresh: Vec<(Slot, String)>,
    },
}

enum Out {
    Read(Slot, String, Result<Value, String>),
    Json(Slot, Result<Value, String>),
    Thumbnail(String, Result<ColorImage, String>),
}

pub struct Data {
    pub devices: Value,
    pub overview: Value,
    pub clip: Value,
    pub clip_history: Value,
    pub files: Value,
    pub threads: Value,
    pub thread: Value,
    pub doctor: Value,
    pub photos: Value,
    pub timeline: Value,
    pub thumbs: HashMap<String, Result<ColorImage, String>>,
    pub loaded: bool,
}

impl Default for Data {
    fn default() -> Self {
        Self {
            devices: Value::Null,
            overview: Value::Null,
            clip: Value::Null,
            clip_history: Value::Null,
            files: Value::Null,
            threads: Value::Null,
            thread: Value::Null,
            doctor: Value::Null,
            photos: Value::Null,
            timeline: Value::Null,
            thumbs: HashMap::new(),
            loaded: false,
        }
    }
}

impl Data {
    fn apply(&mut self, slot: Slot, value: Value) {
        match slot {
            Slot::Devices => self.devices = value,
            Slot::Overview => self.overview = value,
            Slot::Clip => self.clip = value,
            Slot::ClipHistory => self.clip_history = value,
            Slot::Files => self.files = value,
            Slot::Threads => {
                self.threads = value;
                self.loaded = true;
            }
            Slot::Thread => self.thread = value,
            Slot::Doctor => self.doctor = value,
            Slot::Photos => self.photos = value,
            Slot::Timeline => self.timeline = value,
        }
    }
}

/// Hold window for commands that must not repeat.
///
/// A ring restarts the ring, and a second mirror start opens a second scrcpy
/// window. One press can reach the handler twice when a key repeats, when a
/// screen reader delivers a second activation, or when two controls answer in
/// the same frame. Repeats of the same command inside the hold are dropped.
#[derive(Default)]
pub struct Hold {
    last: HashMap<String, Instant>,
}

impl Hold {
    /// Records the command and reports whether it may be sent.
    pub fn allows(&mut self, key: String, window: Duration, now: Instant) -> bool {
        if self
            .last
            .get(&key)
            .is_some_and(|at| now.saturating_duration_since(*at) < window)
        {
            return false;
        }
        self.last.insert(key, now);
        true
    }
}

pub struct Api {
    tx: Sender<Job>,
    thumbnails: Sender<String>,
    rx: Receiver<Out>,
    pub data: Data,
    pub errors: VecDeque<String>,
    pub toast: Option<(String, Instant)>,
    pending: HashMap<Slot, String>,
}

impl Api {
    pub fn new(port: u16, token: String) -> Self {
        let (job_tx, job_rx) = channel::<Job>();
        let (done_tx, done_rx) = channel::<Out>();
        let (thumbnails, thumbnail_jobs) = channel::<String>();
        let images = done_tx.clone();
        let image_token = token.clone();
        std::thread::Builder::new()
            .name("desktop-thumbnails".into())
            .spawn(move || {
                for path in thumbnail_jobs {
                    let result = client::get_bytes(port, &image_token, &path).and_then(|bytes| {
                        let image =
                            image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg)
                                .map_err(|err| err.to_string())?
                                .into_rgba8();
                        Ok(ColorImage::from_rgba_unmultiplied(
                            [image.width() as usize, image.height() as usize],
                            image.as_raw(),
                        ))
                    });
                    if images.send(Out::Thumbnail(path, result)).is_err() {
                        break;
                    }
                }
            })
            .ok();
        std::thread::Builder::new()
            .name("desktop-api".into())
            .spawn(move || {
                for job in job_rx {
                    match job {
                        Job::Get { slot, path } => {
                            let result = client::get(port, &token, &path);
                            let done = Out::Read(slot, path, result);
                            if done_tx.send(done).is_err() {
                                break;
                            }
                        }
                        Job::Post {
                            slot,
                            path,
                            body,
                            refresh,
                        } => match client::post(port, &token, &path, &body) {
                            Ok(_) => {
                                // The ack only says the command was accepted.
                                // Reload the state it changed instead of storing it.
                                for (rslot, rpath) in refresh {
                                    let done = Out::Json(rslot, client::get(port, &token, &rpath));
                                    if done_tx.send(done).is_err() {
                                        return;
                                    }
                                }
                            }
                            Err(err) => {
                                if done_tx.send(Out::Json(slot, Err(err))).is_err() {
                                    break;
                                }
                            }
                        },
                    }
                }
            })
            .ok();
        Self {
            tx: job_tx,
            thumbnails,
            rx: done_rx,
            data: Data::default(),
            errors: VecDeque::new(),
            toast: None,
            pending: HashMap::new(),
        }
    }

    pub fn get(&mut self, slot: Slot, path: &str) {
        if self
            .pending
            .get(&slot)
            .is_some_and(|pending| pending == path)
        {
            return;
        }
        let path = path.to_owned();
        if self
            .tx
            .send(Job::Get {
                slot,
                path: path.clone(),
            })
            .is_ok()
        {
            self.pending.insert(slot, path);
        }
    }

    pub fn request_thumbnail(&mut self, path: &str) {
        if self.thumbnails.send(path.into()).is_err() {
            self.data
                .thumbs
                .insert(path.into(), Err("Thumbnail worker stopped".into()));
        }
    }

    pub fn clear_selection_data(&mut self) {
        for slot in [Slot::Threads, Slot::Thread, Slot::Photos] {
            self.pending.remove(&slot);
        }
        self.data.threads = Value::Null;
        self.data.thread = Value::Null;
        self.data.photos = Value::Null;
    }

    pub fn post(&mut self, slot: Slot, path: &str, body: Value) {
        if self
            .tx
            .send(Job::Post {
                slot,
                path: path.into(),
                body,
                refresh: refresh_for(path),
            })
            .is_err()
        {
            self.notify("Desktop connection worker stopped");
        }
    }

    /// Returns true when at least one result arrived, so the caller repaints.
    pub fn pump(&mut self) -> bool {
        let mut painted = false;
        while let Ok(out) = self.rx.try_recv() {
            let result = match out {
                Out::Read(slot, path, result) => {
                    if self.pending.get(&slot) != Some(&path) {
                        continue;
                    }
                    self.pending.remove(&slot);
                    result.map(|value| self.data.apply(slot, value))
                }
                Out::Json(slot, result) => result.map(|value| self.data.apply(slot, value)),
                Out::Thumbnail(key, result) => {
                    self.data.thumbs.insert(key, result);
                    Ok(())
                }
            };
            if let Err(err) = result {
                if self.errors.len() >= 4 {
                    self.errors.pop_front();
                }
                self.errors.push_back(err);
            }
            painted = true;
        }
        painted
    }

    pub fn notify(&mut self, message: impl Into<String>) {
        self.toast = Some((message.into(), Instant::now()));
    }

    pub fn toast_text(&self) -> Option<&str> {
        match &self.toast {
            Some((text, at)) if at.elapsed() < Duration::from_secs(4) => Some(text.as_str()),
            _ => None,
        }
    }
}

/// State to reload after a POST. The POST reply is only an acknowledgement, so
/// storing it would replace a whole panel with `{ ok: true }`.
fn refresh_for(path: &str) -> Vec<(Slot, String)> {
    let mut out = Vec::new();
    if path.starts_with("/api/clip") && !path.starts_with("/api/clip/files") {
        out.push((Slot::Clip, "/api/clip".to_string()));
        out.push((Slot::ClipHistory, "/api/clip/history".to_string()));
    } else if path.starts_with("/api/devices") {
        out.push((Slot::Devices, "/api/devices".to_string()));
    } else if path.starts_with("/api/outbox") || path.starts_with("/api/files") {
        out.push((Slot::Files, "/api/files/all".to_string()));
    } else if path.starts_with("/api/doctor") {
        out.push((Slot::Doctor, "/api/doctor".to_string()));
    } else {
        out.push((Slot::Overview, "/api/overview".to_string()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::Hold;
    use std::time::{Duration, Instant};

    #[test]
    fn hold_drops_a_repeat_but_lets_a_new_command_and_a_later_one_through() {
        let mut hold = Hold::default();
        let start = Instant::now();
        let window = Duration::from_secs(1);
        let ring_a = r#"/api/phone/ring {"deviceId":"a"}"#.to_string();
        let ring_b = r#"/api/phone/ring {"deviceId":"b"}"#.to_string();

        assert!(hold.allows(ring_a.clone(), window, start));
        // Two controls answering in one frame arrive at the same instant.
        assert!(!hold.allows(ring_a.clone(), window, start));
        // A second activation of the same command is the duplicate under test.
        assert!(!hold.allows(ring_a.clone(), window, start + Duration::from_millis(1)));
        assert!(!hold.allows(ring_a.clone(), window, start + Duration::from_millis(900)));
        // A different phone is a different command.
        assert!(hold.allows(ring_b, window, start + Duration::from_millis(2)));
        // After the window the same command is allowed again.
        assert!(hold.allows(ring_a, window, start + window));
    }
}

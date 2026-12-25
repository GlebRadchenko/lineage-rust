//! A blocking read of a remote file stops the frame, so a sound whose bytes are not here yet waits for them.
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use killer_assets::client::Client;
use killer_platform::deferred_io::{self, Ticket};

use crate::world_sound::{SoundBank, SoundPlan};

/// Seconds a sound of a moment may wait. The number is chosen here, it does not come from the client.
const TOO_LATE: f64 = 0.8;

type Encoded = Arc<[u8]>;

pub enum Arrival {
    Waiting,
    Here,
    Failed,
}

pub trait SoundFiles {
    type Ticket;
    /// The sound, `None` when the client has none of that name, or a ticket for the bytes that are missing.
    fn read(&mut self, name: &str) -> Result<Option<Encoded>, Self::Ticket>;
    fn arrival(&self, ticket: &Self::Ticket) -> Arrival;
}

impl SoundFiles for Client {
    type Ticket = Ticket;

    fn read(&mut self, name: &str) -> Result<Option<Encoded>, Ticket> {
        self.begin_attempt();
        let sound = deferred_io::attempt(|| self.sound(name));
        self.finish_attempt(sound.is_ok());
        if sound.is_err() {
            deferred_io::dispatch();
        }
        sound.map(|sound| sound.map(|(_, encoded)| encoded.into()))
    }

    fn arrival(&self, ticket: &Ticket) -> Arrival {
        arrival(ticket)
    }
}

fn arrival(ticket: &Ticket) -> Arrival {
    if !deferred_io::ready(ticket) {
        Arrival::Waiting
    } else if deferred_io::incomplete(ticket) {
        Arrival::Failed
    } else {
        Arrival::Here
    }
}

/// The files of the music and of the Ogg voices.
pub trait TrackFiles {
    fn read(&mut self, path: &Path) -> Result<std::io::Result<Vec<u8>>, Ticket>;
    fn arrival(&self, ticket: &Ticket) -> Arrival;
}

pub struct ClientTracks;

impl TrackFiles for ClientTracks {
    fn read(&mut self, path: &Path) -> Result<std::io::Result<Vec<u8>>, Ticket> {
        let track = deferred_io::attempt(|| killer_platform::fs::read(path));
        if track.is_err() {
            deferred_io::dispatch();
        }
        track
    }

    fn arrival(&self, ticket: &Ticket) -> Arrival {
        arrival(ticket)
    }
}

struct Load<T> {
    ticket: T,
    asked: bool,
}

pub enum Moment {
    World(SoundPlan),
    Interface(String),
}

impl Moment {
    fn name(&self) -> &str {
        match self {
            Moment::World(plan) => &plan.name,
            Moment::Interface(name) => name,
        }
    }
}

pub struct SoundLoads<T = Ticket> {
    bank: SoundBank,
    loads: HashMap<String, Load<T>>,
    failed: HashSet<String>,
    /// With the time at which each began to wait.
    moments: Vec<(Option<f64>, Moment)>,
}

impl<T> Default for SoundLoads<T> {
    fn default() -> Self {
        Self { bank: SoundBank::default(), loads: HashMap::new(), failed: HashSet::new(), moments: Vec::new() }
    }
}

impl<T> SoundLoads<T> {
    /// `None` while the sound waits for its bytes, `Some(None)` when there is no such sound or it did not load.
    pub fn get(&mut self, files: &mut impl SoundFiles<Ticket = T>, name: &str) -> Option<Option<Encoded>> {
        if let Some(known) = self.bank.known(name) {
            return Some(known);
        }
        let key = name.to_ascii_lowercase();
        if self.failed.contains(&key) {
            return Some(None);
        }
        if let Some(load) = self.loads.get_mut(&key) {
            load.asked = true;
            match files.arrival(&load.ticket) {
                Arrival::Waiting => return None,
                Arrival::Here => {}
                Arrival::Failed => {
                    log::warn!("sound {name}: its bytes did not arrive");
                    self.loads.remove(&key);
                    self.failed.insert(key);
                    return Some(None);
                }
            }
        }
        match files.read(name) {
            Ok(encoded) => {
                self.loads.remove(&key);
                self.bank.insert(name, encoded.clone());
                Some(encoded)
            }
            Err(ticket) => {
                self.loads.insert(key, Load { ticket, asked: true });
                None
            }
        }
    }

    pub fn push(&mut self, moment: Moment) {
        self.moments.push((None, moment));
    }

    /// The sounds to play now, in the order in which they came. Called once a frame, after every `get` of the frame.
    pub fn take_ready(&mut self, files: &mut impl SoundFiles<Ticket = T>, now: f64) -> Vec<(Moment, Encoded)> {
        let mut ready = Vec::new();
        for (since, moment) in std::mem::take(&mut self.moments) {
            let since = since.unwrap_or(now);
            match self.get(files, moment.name()) {
                Some(Some(encoded)) if now - since <= TOO_LATE => ready.push((moment, encoded)),
                None if now - since <= TOO_LATE => self.moments.push((Some(since), moment)),
                _ => {}
            }
        }
        self.loads.retain(|_, load| std::mem::take(&mut load.asked));
        ready
    }

    /// Nothing waits any longer, and a sound that did not load is tried again.
    pub fn left_the_place(&mut self) {
        self.moments.clear();
        self.loads.clear();
        self.failed.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// Every sound needs two reads: one for the tables of its package and one for itself.
    #[derive(Default)]
    struct Remote {
        reads: Vec<String>,
        arrived: Cell<u32>,
        failed: bool,
    }

    impl SoundFiles for Remote {
        type Ticket = u32;
        fn read(&mut self, name: &str) -> Result<Option<Encoded>, u32> {
            self.reads.push(name.to_owned());
            if self.arrived.get() < 2 { Err(self.arrived.get() + 1) } else { Ok(Some(Arc::from([7]))) }
        }
        fn arrival(&self, ticket: &u32) -> Arrival {
            if self.failed {
                Arrival::Failed
            } else if self.arrived.get() >= *ticket {
                Arrival::Here
            } else {
                Arrival::Waiting
            }
        }
    }

    fn interface(name: &str) -> Moment {
        Moment::Interface(name.to_owned())
    }

    #[test]
    fn a_sound_waits_for_its_bytes_and_reads_only_when_some_arrived() {
        let (mut files, mut sounds) = (Remote::default(), SoundLoads::default());
        sounds.push(interface("Sounds.click"));
        for frame in 0..10 {
            assert!(sounds.take_ready(&mut files, f64::from(frame) * 0.01).is_empty());
        }
        assert_eq!(files.reads.len(), 1);
        files.arrived.set(1);
        assert!(sounds.take_ready(&mut files, 0.2).is_empty());
        assert!(sounds.take_ready(&mut files, 0.3).is_empty());
        files.arrived.set(2);
        assert_eq!(sounds.take_ready(&mut files, 0.4).len(), 1);
        sounds.push(interface("sounds.CLICK"));
        assert_eq!(sounds.take_ready(&mut files, 0.5).len(), 1);
        assert_eq!(files.reads.len(), 3);
    }

    #[test]
    fn a_sound_of_a_moment_is_dropped_when_it_is_late_and_a_loop_is_not() {
        let (mut files, mut sounds) = (Remote::default(), SoundLoads::default());
        sounds.push(interface("Sounds.click"));
        assert!(sounds.take_ready(&mut files, 0.0).is_empty());
        assert_eq!(sounds.get(&mut files, "Sounds.wind"), None);
        assert!(sounds.take_ready(&mut files, 0.9).is_empty());
        files.arrived.set(2);
        assert!(sounds.take_ready(&mut files, 1.0).is_empty());
        assert_eq!(sounds.get(&mut files, "Sounds.wind"), Some(Some(Arc::from([7]))));
    }

    #[test]
    fn a_sound_that_does_not_arrive_is_given_up_until_the_next_place() {
        let (mut files, mut sounds) = (Remote::default(), SoundLoads::default());
        assert_eq!(sounds.get(&mut files, "Sounds.wind"), None);
        files.failed = true;
        for _ in 0..3 {
            assert_eq!(sounds.get(&mut files, "Sounds.wind"), Some(None));
        }
        assert_eq!(files.reads.len(), 1);
        sounds.push(interface("Sounds.click"));
        files.failed = false;
        files.arrived.set(2);
        sounds.left_the_place();
        assert!(sounds.take_ready(&mut files, 0.0).is_empty());
        assert_eq!(sounds.get(&mut files, "Sounds.wind"), Some(Some(Arc::from([7]))));
    }
}

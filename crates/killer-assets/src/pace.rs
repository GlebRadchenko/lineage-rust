//! Loads that a thread runs to the end in one go and that the web client, which has no thread for them, continues a
//! little in every frame. Both run the same code: it says where it can rest, and the [`Pace`] says whether it has to.

use crate::client::Client;
use killer_platform::deferred_io::{self, Ticket};
use killer_platform::time::{Duration, Instant};
use std::cell::Cell;
use std::future::{Future, poll_fn};
use std::io;
use std::path::Path;
use std::pin::{Pin, pin};
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

/// How many reads wait for their bytes at a time. One asks for a few chunks of 1 MiB, so all of them fit in the cache
/// of the browser (192 MiB) until they are used.
const WAITING: usize = 32;

/// When a load has to rest; without an end it never does, and its reads wait for the disk.
#[derive(Default)]
pub struct Pace {
    end: Cell<Option<Instant>>,
}

impl Pace {
    /// Leaves the rest of the work to the next frame when the time of this one is over.
    pub async fn rest(&self) {
        if self.end.get().is_some_and(|end| Instant::now() >= end) {
            next_frame().await;
        }
    }

    /// The result of `read` once every byte it needs is there; until then it runs again when more have arrived.
    pub async fn read<T>(&self, client: &mut Client, mut read: impl FnMut(&mut Client) -> T) -> T {
        loop {
            match self.attempt(client, &mut read) {
                Ok(result) => {
                    self.rest().await;
                    return result;
                }
                Err(ticket) => arrival(&ticket).await,
            }
        }
    }

    /// `read` of every key, in the order of the keys. The bytes of many keys are on their way at the same time.
    pub async fn read_each<K, T>(
        &self,
        client: &mut Client,
        keys: &[K],
        mut read: impl FnMut(&mut Client, &K) -> T,
    ) -> Vec<T> {
        let mut results: Vec<Option<T>> = keys.iter().map(|_| None).collect();
        let mut waiting: Vec<(usize, Ticket)> = Vec::new();
        let mut next = 0;
        while next < keys.len() || !waiting.is_empty() {
            let index = if let Some(arrived) = waiting.iter().position(|(_, ticket)| deferred_io::ready(ticket)) {
                waiting.swap_remove(arrived).0
            } else if next < keys.len() && waiting.len() < WAITING {
                next += 1;
                next - 1
            } else {
                next_frame().await;
                continue;
            };
            match self.attempt(client, |client| read(client, &keys[index])) {
                Ok(result) => results[index] = Some(result),
                Err(ticket) => waiting.push((index, ticket)),
            }
            self.rest().await;
        }
        results.into_iter().flatten().collect()
    }

    pub async fn open(&self, root: &Path) -> io::Result<Client> {
        while self.end.get().is_some() {
            match deferred_io::attempt(|| Client::open(root)) {
                Ok(client) => return client,
                Err(ticket) => arrival(&ticket).await,
            }
        }
        Client::open(root)
    }

    fn attempt<T>(&self, client: &mut Client, read: impl FnOnce(&mut Client) -> T) -> Result<T, Ticket> {
        if self.end.get().is_none() {
            return Ok(read(client));
        }
        client.begin_attempt();
        let result = deferred_io::attempt(|| read(client));
        client.finish_attempt(result.is_ok());
        result
    }
}

async fn next_frame() {
    let mut waited = false;
    poll_fn(|_| if std::mem::replace(&mut waited, true) { Poll::Ready(()) } else { Poll::Pending }).await;
}

async fn arrival(ticket: &Ticket) {
    while !deferred_io::ready(ticket) {
        next_frame().await;
    }
}

/// Runs a load to its end.
pub fn at_once<T>(load: impl AsyncFnOnce(&Pace) -> T) -> T {
    let pace = Pace::default();
    let mut load = pin!(load(&pace));
    loop {
        if let Poll::Ready(result) = load.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            return result;
        }
    }
}

/// A load that goes on for a while in every frame. Dropping it ends it.
pub struct Paced<T> {
    pace: Rc<Pace>,
    load: Pin<Box<dyn Future<Output = T>>>,
}

impl<T: 'static> Paced<T> {
    pub fn new(load: impl AsyncFnOnce(&Pace) -> T + 'static) -> Self {
        let pace = Rc::new(Pace::default());
        let own = pace.clone();
        Self { pace, load: Box::pin(async move { load(&own).await }) }
    }

    /// Goes on with the load for `time`; its result when it is finished.
    pub fn advance(&mut self, time: Duration) -> Option<T> {
        self.pace.end.set(Some(Instant::now() + time));
        match self.load.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(result) => Some(result),
            Poll::Pending => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_load_goes_on_where_the_last_frame_left_it() {
        let steps = Rc::new(Cell::new(0));
        let count = steps.clone();
        let mut load = Paced::new(async move |pace| {
            for step in 1..=3 {
                count.set(step);
                pace.rest().await;
            }
            "whole"
        });
        for step in 1..=3 {
            assert_eq!((load.advance(Duration::ZERO), steps.get()), (None, step));
        }
        assert_eq!(load.advance(Duration::ZERO), Some("whole"));
    }

    #[test]
    fn a_dropped_load_lets_go_of_everything() {
        let held = Rc::new(());
        let own = held.clone();
        let mut load = Paced::new(async move |pace| {
            pace.rest().await;
            drop(own);
        });
        assert_eq!(load.advance(Duration::ZERO), None);
        drop(load);
        assert_eq!(Rc::strong_count(&held), 1);
    }

    #[test]
    fn a_thread_does_not_rest() {
        let steps = Cell::new(0);
        let load = async |pace: &Pace| {
            for _ in 0..3 {
                pace.rest().await;
                steps.set(steps.get() + 1);
            }
            steps.get()
        };
        let pace = Pace::default();
        let mut load = pin!(load(&pace));
        assert_eq!(load.as_mut().poll(&mut Context::from_waker(Waker::noop())), Poll::Ready(3));
    }

    #[test]
    fn reads_come_back_in_the_order_of_their_keys() {
        let mut load = Paced::new(async |pace| {
            let mut client = Client::open(&std::env::temp_dir()).unwrap();
            pace.read_each(&mut client, &[3, 1, 2], |_, key| key * 10).await
        });
        let mut frames = 1;
        let results = loop {
            if let Some(results) = load.advance(Duration::ZERO) {
                break results;
            }
            frames += 1;
        };
        assert_eq!((results, frames), (vec![30, 10, 20], 4));
    }
}

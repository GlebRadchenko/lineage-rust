//! Reading a part of a file over HTTP: which failures pass and when to try again. Nothing here calls the browser, so the
//! tests run natively.

use std::future::Future;

const ATTEMPTS: u32 = 5;
const FIRST_PAUSE_MS: u32 = 500;
const TIMEOUT_MS: u32 = 20_000;
/// The slowest transfer that the timeout still allows: 50 KB per second.
const SLOWEST_BYTES_PER_MS: u64 = 50;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The network or a busy server. The same request can succeed later.
    Passing(String),
    /// The answer is about the file and stays the same.
    Final(String),
}

/// The pause after the failed attempt with this number, from 1. `None` after the last one.
pub fn pause_ms(attempt: u32) -> Option<u32> {
    (attempt < ATTEMPTS).then(|| FIRST_PAUSE_MS << attempt.saturating_sub(1))
}

pub fn timeout_ms(bytes: u64) -> u32 {
    TIMEOUT_MS.saturating_add(u32::try_from(bytes / SLOWEST_BYTES_PER_MS).unwrap_or(u32::MAX))
}

/// The bytes `start..end` of a file with `size` bytes, from the answer to a request for that range. A server without
/// ranges answers 200 with the whole file.
pub fn body(status: u16, mut bytes: Vec<u8>, start: u64, end: u64, size: u64) -> Result<Vec<u8>, Failure> {
    let failed = format!("HTTP {status}, {} bytes for {start}..{end} of {size}", bytes.len());
    match status {
        206 if bytes.len() as u64 == end - start => Ok(bytes),
        200 if bytes.len() as u64 == size => {
            bytes.truncate(end as usize);
            bytes.drain(..start as usize);
            Ok(bytes)
        }
        0 | 200 | 206 | 408 | 425 | 429 | 500..=599 => Err(Failure::Passing(failed)),
        _ => Err(Failure::Final(failed)),
    }
}

/// Runs `read` until it succeeds, fails for good or has used up its attempts, with a longer `pause` each time.
pub async fn repeat<T, R, P>(mut read: impl FnMut() -> R, mut pause: impl FnMut(u32) -> P) -> Result<T, Failure>
where
    R: Future<Output = Result<T, Failure>>,
    P: Future<Output = ()>,
{
    let mut attempt = 1;
    loop {
        match read().await {
            Err(Failure::Passing(reason)) => match pause_ms(attempt) {
                Some(ms) => pause(ms).await,
                None => return Err(Failure::Passing(reason)),
            },
            done => return done,
        }
        attempt += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::future::ready;
    use std::task::{Context, Poll, Waker};

    /// Runs `repeat` over prepared answers. Returns its result, the number of reads and the pauses.
    fn run(answers: Vec<Result<u8, Failure>>) -> (Result<u8, Failure>, u32, Vec<u32>) {
        let (reads, pauses, answers) = (Cell::new(0), RefCell::new(Vec::new()), RefCell::new(answers.into_iter()));
        let read = || {
            reads.set(reads.get() + 1);
            ready(answers.borrow_mut().next().unwrap())
        };
        let pause = |ms| {
            pauses.borrow_mut().push(ms);
            ready(())
        };
        let result = {
            let mut future = std::pin::pin!(repeat(read, pause));
            let Poll::Ready(result) = future.as_mut().poll(&mut Context::from_waker(Waker::noop())) else {
                panic!("nothing here waits");
            };
            result
        };
        (result, reads.get(), pauses.into_inner())
    }

    fn passing() -> Result<u8, Failure> {
        Err(Failure::Passing("reset".into()))
    }

    #[test]
    fn a_failure_that_passes_is_asked_again_after_a_growing_pause() {
        assert_eq!(run(vec![Ok(7)]), (Ok(7), 1, vec![]));
        assert_eq!(run(vec![passing(), passing(), Ok(7)]), (Ok(7), 3, vec![500, 1000]));
        assert_eq!(run(vec![passing(); 9]), (passing(), ATTEMPTS, vec![500, 1000, 2000, 4000]));
    }

    #[test]
    fn a_final_failure_is_not_asked_again() {
        let gone = Err(Failure::Final("HTTP 404".into()));
        assert_eq!(run(vec![gone.clone(), Ok(7)]), (gone.clone(), 1, vec![]));
        assert_eq!(run(vec![passing(), gone.clone(), Ok(7)]), (gone, 2, vec![500]));
    }

    #[test]
    fn the_status_and_the_length_decide_whether_a_failure_passes() {
        let answer = |status, length: usize| body(status, vec![1; length], 10, 20, 100);
        assert_eq!(answer(206, 10), Ok(vec![1; 10]));
        for (status, length) in [(206, 4), (200, 40), (0, 0), (408, 0), (429, 0), (500, 0), (502, 3), (503, 0), (504, 0)] {
            assert!(matches!(answer(status, length), Err(Failure::Passing(_))), "{status}");
        }
        for status in [400, 401, 403, 404, 410, 416] {
            assert!(matches!(answer(status, 0), Err(Failure::Final(_))), "{status}");
        }
    }

    #[test]
    fn a_whole_file_is_cut_to_the_range() {
        assert_eq!(body(200, (0..100).collect(), 10, 13, 100), Ok(vec![10, 11, 12]));
    }

    #[test]
    fn a_large_read_gets_more_time() {
        assert_eq!(timeout_ms(0), 20_000);
        assert_eq!(timeout_ms(8 << 20), 20_000 + (8 << 20) / 50);
        assert_eq!(timeout_ms(u64::MAX), u32::MAX);
    }
}

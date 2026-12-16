//! Ordered work on several threads, using only the standard library.

use crate::Result;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

/// More threads than this did not make a long novel measurably faster.
const MOST_THREADS: usize = 6;

/// Ranges per thread, so that one slow stretch of text does not leave the others waiting.
const SHARE: usize = 4;

/// The threads worth using for one text: the available cores, within reason, or one where the
/// platform has no threads.
pub(crate) fn available() -> usize {
    static CORES: OnceLock<usize> = OnceLock::new();
    *CORES.get_or_init(|| {
        std::thread::available_parallelism().map_or(1, |cores| cores.get().min(MOST_THREADS))
    })
}

/// Do `work` for each number below `count` on at most `threads` threads, this one included, and
/// return the results in order. The first failure stops the rest. A thread that the system refuses
/// to start leaves its share to the others.
pub(crate) fn map<T: Send>(
    count: usize,
    threads: usize,
    work: impl Fn(usize) -> Result<T> + Sync,
) -> Result<Vec<T>> {
    let threads = threads.min(count);
    if threads <= 1 {
        return (0..count).map(work).collect();
    }
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let run = || {
        let mut done = Vec::new();
        while !failed.load(Ordering::Relaxed) {
            let index = next.fetch_add(1, Ordering::Relaxed);
            if index >= count {
                break;
            }
            let result = work(index);
            if result.is_err() {
                failed.store(true, Ordering::Relaxed);
            }
            done.push((index, result));
        }
        done
    };
    let mut done = std::thread::scope(|scope| {
        let others: Vec<_> = (1..threads)
            .map_while(|_| std::thread::Builder::new().spawn_scoped(scope, run).ok())
            .collect();
        let mut done = run();
        for thread in others {
            match thread.join() {
                Ok(more) => done.extend(more),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        done
    });
    done.sort_unstable_by_key(|(index, _)| *index);
    done.into_iter().map(|(_, result)| result).collect()
}

/// Do `work` for consecutive ranges that cover `0..len`, and return the results in order.
pub(crate) fn ranges<T: Send>(
    len: usize,
    threads: usize,
    work: impl Fn(Range<usize>) -> Result<T> + Sync,
) -> Result<Vec<T>> {
    let pieces = if threads <= 1 {
        1
    } else {
        (threads * SHARE).clamp(1, len.max(1))
    };
    map(pieces, threads, |i| {
        work(len * i / pieces..len * (i + 1) / pieces)
    })
}

/// Do `work` on consecutive pieces that together are all of `items`.
pub(crate) fn pieces<T: Send>(items: &mut [T], threads: usize, work: impl Fn(&mut [T]) + Sync) {
    if threads <= 1 || items.len() <= 1 {
        return work(items);
    }
    let size = items.len() / (threads * SHARE) + 1;
    let pieces = Mutex::new(items.chunks_mut(size));
    let run = || loop {
        let next = pieces.lock().unwrap_or_else(PoisonError::into_inner).next();
        match next {
            Some(piece) => work(piece),
            None => break,
        }
    };
    std::thread::scope(|scope| {
        for _ in 1..threads {
            if std::thread::Builder::new()
                .spawn_scoped(scope, run)
                .is_err()
            {
                break;
            }
        }
        run();
    });
}

#[cfg(test)]
mod tests {
    use super::{map, pieces, ranges};
    use crate::NarrativeGraphError::{Cancelled, InvalidPassage};

    #[test]
    fn ranges_cover_everything_once_and_in_order() {
        for len in [0, 1, 2, 7, 33, 1000] {
            for threads in [0, 1, 2, 3, 8, 64] {
                let parts = ranges(len, threads, |range| Ok(range.collect::<Vec<_>>())).unwrap();
                assert_eq!(
                    parts.concat(),
                    (0..len).collect::<Vec<_>>(),
                    "{len} {threads}"
                );
            }
        }
    }

    #[test]
    fn pieces_visit_every_item_once() {
        for len in [0, 1, 2, 7, 33, 1000] {
            for threads in [0, 1, 2, 3, 8, 64] {
                let mut items: Vec<_> = (0..len).collect();
                pieces(&mut items, threads, |piece| {
                    piece.iter_mut().for_each(|i| *i += 1);
                });
                assert_eq!(items, (1..=len).collect::<Vec<_>>(), "{len} {threads}");
            }
        }
    }

    #[test]
    fn the_earliest_failure_is_returned() {
        for threads in [1, 4] {
            let error = map(100, threads, |i| match i {
                3 => Err(Cancelled),
                4.. => Err(InvalidPassage(i)),
                _ => Ok(i),
            });
            assert!(matches!(error, Err(Cancelled)), "{threads} {error:?}");
        }
    }
}

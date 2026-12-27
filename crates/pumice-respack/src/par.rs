//! A bounded parallel map. Packs hold thousands of tiny files, so work is handed out in chunks.

use std::sync::atomic::{AtomicUsize, Ordering};

/// Threads used for reading. More than this only makes the disk and the rest of the PC slower.
pub fn readers() -> usize {
    cores().clamp(1, 8)
}

/// Threads used for heavy compression: half of the machine stays free.
pub fn workers() -> usize {
    (cores() / 2).clamp(1, 6)
}

fn cores() -> usize {
    std::thread::available_parallelism().map_or(2, |n| n.get())
}

/// Apply `f` to every item and keep the order.
pub fn map<T: Sync, R: Send>(items: &[T], threads: usize, chunk: usize, f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = threads.min(items.len().div_ceil(chunk.max(1)));
    if threads <= 1 {
        return items.iter().map(f).collect();
    }
    let next = AtomicUsize::new(0);
    let work = || {
        let mut done = Vec::new();
        loop {
            let start = next.fetch_add(chunk, Ordering::Relaxed);
            if start >= items.len() {
                return done;
            }
            let end = (start + chunk).min(items.len());
            done.push((start, items[start..end].iter().map(&f).collect::<Vec<R>>()));
        }
    };
    let mut parts: Vec<(usize, Vec<R>)> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
        handles.into_iter().flat_map(|h| h.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))).collect()
    });
    parts.sort_unstable_by_key(|(start, _)| *start);
    parts.into_iter().flat_map(|(_, v)| v).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn keeps_order() {
        let items: Vec<u32> = (0..10_000).collect();
        let out = super::map(&items, 8, 16, |n| n * 2);
        assert!(out.iter().enumerate().all(|(i, n)| *n == i as u32 * 2));
        assert_eq!(super::map(&[] as &[u32], 8, 16, |n| *n), [] as [u32; 0]);
    }
}

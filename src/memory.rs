//! Gives memory back to Linux. Its C library (glibc) keeps a pool for nearly every thread and only shrinks one from the
//! end, so the few names and ids that stay from an answer hold on to all the megabytes it was taken apart in. After some
//! minutes of use that came to about 380 MB.
use std::time::Duration;

const EVERY: Duration = Duration::from_secs(20);

/// Call it before other threads start.
pub fn give_back() {
    // Other C libraries have neither the problem nor the calls.
    #[cfg(target_env = "gnu")]
    {
        // SAFETY: plain settings, made while there is only one thread.
        unsafe {
            libc::mallopt(libc::M_ARENA_MAX, 4);
            // Pictures and the like get memory of their own, which goes back at once. Left alone, this grows up to 32 MB.
            libc::mallopt(libc::M_MMAP_THRESHOLD, 128 << 10);
        }
        std::thread::spawn(|| {
            loop {
                std::thread::sleep(EVERY);
                // SAFETY: may be called at any time. It returns the free pages in the middle too.
                unsafe { libc::malloc_trim(0) };
            }
        });
    }
}

#[cfg(all(test, target_env = "gnu"))]
mod tests {
    /// In kilobytes.
    fn used() -> usize {
        std::fs::read_to_string("/proc/self/statm").unwrap().split(' ').nth(1).unwrap().parse::<usize>().unwrap() * 4
    }

    #[test]
    fn a_few_small_pieces_do_not_hold_on_to_the_rest() {
        let pieces: Vec<Vec<u8>> = (0..400_000).map(|_| vec![1; 200]).collect();
        let full = used();
        let kept: Vec<Vec<u8>> = pieces.into_iter().step_by(500).collect();
        // SAFETY: may be called at any time.
        unsafe { libc::malloc_trim(0) };
        // Other tests run meanwhile, so not all 80 MB are asked for.
        assert!(used() + 30_000 < full, "{full} KB, then {}", used());
        drop(kept);
    }
}

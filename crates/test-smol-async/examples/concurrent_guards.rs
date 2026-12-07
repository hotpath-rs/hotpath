//! Guards built concurrently from many threads: exactly one wins, a build
//! while it is alive panics, and a build after it drops succeeds again.
//!
//! Run with:
//!   HOTPATH_METRICS_SERVER_OFF=true cargo run -p test-smol-async --example concurrent_guards --features hotpath

use std::panic::{self, AssertUnwindSafe};
use std::sync::{mpsc, Arc, Barrier};
use std::thread;

const THREADS: usize = 8;

fn try_build() -> Option<hotpath::HotpathGuard> {
    panic::catch_unwind(AssertUnwindSafe(|| {
        hotpath::HotpathGuardBuilder::new("concurrent_guards").build()
    }))
    .ok()
}

fn main() {
    let barrier = Arc::new(Barrier::new(THREADS));
    let (won_tx, won_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let release_rx = Arc::new(std::sync::Mutex::new(release_rx));

    let handles: Vec<_> = (0..THREADS)
        .map(|_| {
            let barrier = Arc::clone(&barrier);
            let won_tx = won_tx.clone();
            let release_rx = Arc::clone(&release_rx);
            thread::spawn(move || {
                barrier.wait();
                let guard = try_build();
                won_tx.send(guard.is_some()).unwrap();
                if guard.is_some() {
                    release_rx.lock().unwrap().recv().unwrap();
                }
            })
        })
        .collect();

    let winners = won_rx.iter().take(THREADS).filter(|won| *won).count();
    assert_eq!(winners, 1, "exactly one concurrent guard must be created");
    assert!(try_build().is_none(), "a second live guard must be refused");

    release_tx.send(()).unwrap();
    for handle in handles {
        handle.join().unwrap();
    }

    assert!(
        try_build().is_some(),
        "a guard must be creatable after drop"
    );
    println!("concurrent_guards ok");
}

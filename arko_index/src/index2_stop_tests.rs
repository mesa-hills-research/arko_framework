//! A build's stop between files, with a hook at the start of each file
//! that holds the workers at chosen points.

use super::*;
use std::sync::{Arc, Barrier, Condvar, Mutex};
use std::time::Duration;

/// Where the build of [`a_stopped_build_starts_no_other_file`] is held.
struct Hold {
    root: PathBuf,
    stop: StopSignal,
    first_and_second: Barrier,
    /// Whether `c.rs` started with the stop fired, once it starts.
    third: (Mutex<Option<bool>>, Condvar),
}

static HOLD: Mutex<Option<Arc<Hold>>> = Mutex::new(None);

/// A worker starts reading `item`.
pub(super) fn started(item: &files::Listed) {
    let hold = HOLD.lock().unwrap().clone();
    let Some(hold) = hold else {
        return;
    };
    if !item.path.starts_with(&hold.root) {
        return;
    }
    match item.key.as_slice() {
        // Keeps the files in order behind a.rs until c.rs starts, or for a
        // second, which gives a worker time to take c.rs.
        b"a.rs" => {
            hold.first_and_second.wait();
            let (third, started) = &hold.third;
            let _ = started
                .wait_timeout_while(third.lock().unwrap(), Duration::from_secs(1), |third| {
                    third.is_none()
                })
                .unwrap();
        }
        b"b.rs" => {
            hold.first_and_second.wait();
            hold.stop.stop("stopped at the second file");
        }
        b"c.rs" => {
            let (third, started) = &hold.third;
            *third.lock().unwrap() = Some(hold.stop.is_stopped());
            started.notify_all();
        }
        _ => {}
    }
}

/// Once the stop fires, no worker starts another file, even while a file
/// before it is still being read.
#[test]
fn a_stopped_build_starts_no_other_file() {
    let root = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    for (path, source) in [
        ("a.rs", "fn a() {}"),
        ("b.rs", "fn b() {}"),
        ("c.rs", "fn c() {}"),
    ] {
        std::fs::write(root.path().join(path), source).unwrap();
    }
    let hold = Arc::new(Hold {
        root: root.path().canonicalize().unwrap(),
        stop: StopSignal::new(),
        first_and_second: Barrier::new(2),
        third: (Mutex::new(None), Condvar::new()),
    });
    *HOLD.lock().unwrap() = Some(hold.clone());
    let settings = BuildOptions::default()
        .with_threads(2)
        .with_stop(&hold.stop);
    let built = build(root.path(), state.path(), &Options::default(), &settings);
    *HOLD.lock().unwrap() = None;
    let Err(error) = built else {
        panic!("a stopped build published");
    };
    assert_eq!(
        error.to_string(),
        "the build was stopped (stopped at the second file)"
    );
    let third = *hold.third.0.lock().unwrap();
    assert_ne!(third, Some(true), "c.rs started after the stop");
}

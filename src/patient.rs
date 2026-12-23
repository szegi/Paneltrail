//! Questions to the disk that must not hold up the window: a drive in the network that is gone
//! takes many seconds to say so, and one that sleeps has to spin up first.

use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

/// Long enough for any drive that is awake, and too short to be noticed.
pub const MOMENT: Duration = Duration::from_millis(150);

/// Finds something out on a thread of its own, and calls `done` when the answer is there.
pub fn ask<T: Send + 'static>(
    question: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce() + Send + 'static,
) -> Receiver<T> {
    let (sender, answer) = mpsc::channel();
    std::thread::spawn(move || {
        // Nobody may want to know it any more.
        let _ = sender.send(question());
        done();
    });
    answer
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn a_slow_answer_is_not_waited_for_but_still_comes() {
        let quick = ask(|| 1, || ());
        assert_eq!(quick.recv_timeout(Duration::from_secs(20)), Ok(1));

        let (go, wait) = mpsc::channel::<()>();
        let (told, finished) = mpsc::channel();
        let slow = ask(move || wait.recv().is_ok(), move || told.send(()).unwrap());
        let start = Instant::now();
        assert!(slow.recv_timeout(MOMENT).is_err());
        assert!(start.elapsed() < Duration::from_secs(10));
        go.send(()).unwrap();
        finished.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!(slow.try_recv(), Ok(true));
    }
}

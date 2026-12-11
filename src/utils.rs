use livekit::prelude::Participant;
use parking_lot::deadlock;
use std::{thread, time::Duration};

pub fn watch_for_deadlocks() {
    thread::spawn(move || {
        loop {
            thread::sleep(Duration::from_secs(10));
            let deadlocks = deadlock::check_deadlock();
            if deadlocks.is_empty() {
                continue;
            }

            log::error!("{} deadlocks detected", deadlocks.len());
            for (i, threads) in deadlocks.iter().enumerate() {
                log::error!("Deadlock #{}", i);
                for t in threads {
                    log::error!("Thread Id {:#?}: \n{:#?}", t.thread_id(), t.backtrace());
                }
            }
        }
    });
}

/// Display label for a participant: `Name (identity)`, or the identity alone
/// when no distinct name is set.
pub fn participant_label(participant: &Participant) -> String {
    format_participant_label(&participant.name(), participant.identity().as_str())
}

fn format_participant_label(name: &str, identity: &str) -> String {
    if name.is_empty() || name == identity {
        identity.to_owned()
    } else {
        format!("{name} ({identity})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_combines_name_and_identity() {
        assert_eq!(
            format_participant_label("Alice", "user-1"),
            "Alice (user-1)"
        );
    }

    #[test]
    fn label_falls_back_to_identity() {
        assert_eq!(format_participant_label("", "user-1"), "user-1");
        assert_eq!(format_participant_label("user-1", "user-1"), "user-1");
    }
}

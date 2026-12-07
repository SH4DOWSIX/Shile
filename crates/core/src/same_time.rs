//! When two modified dates count as the same: one rule for comparing folders, checking copies and
//! the "name already exists" question.

use std::time::{Duration, SystemTime};

/// How far apart two dates may be and still be the same: some drives (FAT, USB sticks) keep them
/// only to two seconds.
const SLACK: Duration = Duration::from_secs(2);

/// Whether `a` is really later than `b`.
pub fn is_later(a: SystemTime, b: SystemTime) -> bool {
    a.duration_since(b).is_ok_and(|by| by > SLACK)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_seconds_apart_is_the_same_time() {
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        assert!(!is_later(at, at));
        assert!(!is_later(at + SLACK, at));
        assert!(is_later(at + Duration::from_secs(3), at));
        assert!(!is_later(at, at + Duration::from_secs(3)));
    }
}

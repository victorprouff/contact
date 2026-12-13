//! Abstraction du temps, pour pouvoir le contrôler dans les tests.

use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub trait Clock: Send + Sync + 'static {
    /// Secondes depuis l'epoch Unix (horodatage des jetons).
    fn unix_secs(&self) -> u64;
    /// Instant monotone (fenêtres de limitation).
    fn instant(&self) -> Instant;
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn unix_secs(&self) -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
    }

    fn instant(&self) -> Instant {
        Instant::now()
    }
}

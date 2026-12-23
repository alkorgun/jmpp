//! Token buckets.

use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
    time::Instant,
};

use crate::error::{Error, Result};

const PRUNE_ABOVE: usize = 10_000;

pub struct Limiter {
    per_second: f64,
    burst: f64,
    buckets: Mutex<HashMap<String, (f64, Instant)>>,
}

impl Limiter {
    pub fn new(per_second: f64, burst: f64) -> Self {
        Self { per_second, burst: burst.max(1.0), buckets: Mutex::default() }
    }

    pub fn check(&self, key: &str) -> Result<()> {
        self.check_at(key, 1.0, Instant::now())
    }

    pub fn check_many(&self, key: &str, amount: usize) -> Result<()> {
        self.check_at(key, amount as f64, Instant::now())
    }

    fn check_at(&self, key: &str, amount: f64, now: Instant) -> Result<()> {
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        let refill = |level: f64, since: Instant| {
            (level + now.saturating_duration_since(since).as_secs_f64() * self.per_second)
                .min(self.burst)
        };
        if buckets.len() > PRUNE_ABOVE {
            buckets.retain(|_, (level, since)| refill(*level, *since) < self.burst);
        }
        let (level, since) = buckets.entry(key.to_owned()).or_insert((self.burst, now));
        let available = refill(*level, *since);
        if available < amount.min(self.burst) {
            return Err(Error::rate_limited("too many requests, slow down"));
        }
        *level = available - amount.min(self.burst);
        *since = now;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn refills_over_time() {
        let limiter = Limiter::new(1.0, 2.0);
        let start = Instant::now();
        assert!(limiter.check_at("a", 1.0, start).is_ok());
        assert!(limiter.check_at("a", 1.0, start).is_ok());
        assert!(limiter.check_at("a", 1.0, start).is_err());
        assert!(limiter.check_at("b", 1.0, start).is_ok());
        assert!(limiter.check_at("a", 1.0, start + Duration::from_secs(1)).is_ok());
    }
}

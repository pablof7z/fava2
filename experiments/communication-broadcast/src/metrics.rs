//! Counting and resource reading for the communication experiment.

/// Sub-buckets per power of two. 16 keeps every reported value within
/// 6.25% below the true value, which is far finer than the run-to-run
/// spread of the delays being measured.
const SUB_BITS: u32 = 4;
const SUB: u64 = 1 << SUB_BITS;
const BUCKETS: usize = ((64 - SUB_BITS as usize) + 1) * SUB as usize;

/// A log-bucketed count of values, so a thousand readers can each keep
/// their own delays in a kilobyte instead of a sample list.
pub struct Histogram {
    counts: Vec<u64>,
    total: u64,
    sum: u128,
    max: u64,
}

fn index(value: u64) -> usize {
    if value < SUB {
        return value as usize;
    }
    let level = u64::from(63 - value.leading_zeros());
    let sub = (value >> (level - u64::from(SUB_BITS))) & (SUB - 1);
    ((level - u64::from(SUB_BITS) + 1) * SUB + sub) as usize
}

fn lower_bound(index: usize) -> u64 {
    if (index as u64) < SUB {
        return index as u64;
    }
    let level = (index as u64) / SUB + u64::from(SUB_BITS) - 1;
    let sub = (index as u64) % SUB;
    (SUB + sub) << (level - u64::from(SUB_BITS))
}

impl Default for Histogram {
    fn default() -> Self {
        Self::new()
    }
}

impl Histogram {
    pub fn new() -> Self {
        Self {
            counts: vec![0; BUCKETS],
            total: 0,
            sum: 0,
            max: 0,
        }
    }

    pub fn record(&mut self, value: u64) {
        self.counts[index(value)] += 1;
        self.total += 1;
        self.sum += u128::from(value);
        self.max = self.max.max(value);
    }

    pub fn merge(&mut self, other: &Self) {
        for (slot, count) in self.counts.iter_mut().zip(&other.counts) {
            *slot += count;
        }
        self.total += other.total;
        self.sum += other.sum;
        self.max = self.max.max(other.max);
    }

    pub fn mean(&self) -> f64 {
        if self.total == 0 {
            return 0.0;
        }
        self.sum as f64 / self.total as f64
    }

    /// The lowest value at or above the given fraction of the counts.
    pub fn quantile(&self, fraction: f64) -> u64 {
        if self.total == 0 {
            return 0;
        }
        let wanted = (self.total as f64 * fraction).ceil().max(1.0) as u64;
        let mut seen = 0;
        for (slot, count) in self.counts.iter().enumerate() {
            seen += count;
            if seen >= wanted {
                return lower_bound(slot);
            }
        }
        self.max
    }

    pub fn summary(&self) -> serde_json::Value {
        serde_json::json!({
            "count": self.total,
            "mean": (self.mean() * 100.0).round() / 100.0,
            "p50": self.quantile(0.50),
            "p90": self.quantile(0.90),
            "p99": self.quantile(0.99),
            "p999": self.quantile(0.999),
            "max": self.max,
        })
    }
}

/// Process-wide processor time and peak resident size.
#[derive(Clone, Copy)]
pub struct Rusage {
    pub user: f64,
    pub system: f64,
    pub max_rss_bytes: u64,
}

pub fn rusage() -> Rusage {
    let mut usage = unsafe { std::mem::zeroed::<libc::rusage>() };
    let ok = unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) };
    assert_eq!(ok, 0, "getrusage failed");
    let seconds = |time: libc::timeval| time.tv_sec as f64 + time.tv_usec as f64 / 1e6;
    Rusage {
        user: seconds(usage.ru_utime),
        system: seconds(usage.ru_stime),
        // Darwin reports bytes; Linux reports kilobytes.
        max_rss_bytes: if cfg!(target_os = "macos") {
            usage.ru_maxrss as u64
        } else {
            usage.ru_maxrss as u64 * 1024
        },
    }
}

/// The host's one-minute load average, recorded with every run. This
/// machine runs other work, including other agents' benchmarks, and a
/// measurement taken under unrecorded load cannot be compared with one
/// taken under different load. Recording it does not remove the effect;
/// it makes the effect visible.
pub fn load_average() -> f64 {
    let mut samples = [0.0f64; 3];
    let filled = unsafe { libc::getloadavg(samples.as_mut_ptr(), 3) };
    if filled < 1 {
        return -1.0;
    }
    (samples[0] * 100.0).round() / 100.0
}

/// Processor time used by the calling thread alone, so the matcher's cost
/// is not confused with the load generator's pacing.
pub fn thread_cpu_seconds() -> f64 {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    let ok = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut time) };
    assert_eq!(ok, 0, "clock_gettime failed");
    time.tv_sec as f64 + time.tv_nsec as f64 / 1e9
}

/// This process' current resident size, read the only way that needs no
/// platform-specific crate: `ps`.
pub fn resident_bytes() -> u64 {
    let output = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output();
    output
        .ok()
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .and_then(|text| text.trim().parse::<u64>().ok())
        .map(|kilobytes| kilobytes * 1024)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buckets_are_monotone_and_recover_their_lower_bound() {
        let mut previous = 0;
        for value in 0..100_000u64 {
            let slot = index(value);
            assert!(slot >= previous);
            previous = slot;
            let bound = lower_bound(slot);
            assert!(bound <= value, "{bound} > {value}");
            assert!(
                value - bound <= value / 16 + 1,
                "{value} recovered as {bound}"
            );
        }
    }

    #[test]
    fn quantiles_land_in_the_right_bucket() {
        let mut histogram = Histogram::new();
        for value in 1..=1_000u64 {
            histogram.record(value);
        }
        assert!((histogram.quantile(0.50) as i64 - 500).abs() < 40);
        assert!((histogram.quantile(0.99) as i64 - 990).abs() < 70);
        assert_eq!(histogram.max, 1_000);
    }
}

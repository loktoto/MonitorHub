//! Memory latency and bandwidth benchmark (the classic "memory latency &
//! bandwidth" panel of stability suites): pointer-chase latency and
//! sequential-read bandwidth measured at working-set sizes that step through
//! the CPU caches into main memory. Pure local computation, no files touched.

use std::time::Instant;

#[derive(Clone, Debug, serde::Serialize)]
pub struct Sample {
    pub label: String,
    pub size_bytes: usize,
    /// Dependent-load latency in nanoseconds per access (best of several reps).
    pub latency_ns: f64,
    /// Sequential-read bandwidth in MiB/s (best of several reps).
    pub bandwidth_mib_s: f64,
}

const SIZES: [usize; 5] = [32 * 1024, 256 * 1024, 1024 * 1024, 8 * 1024 * 1024, 64 * 1024 * 1024];

fn size_label(size: usize) -> String {
    if size >= 1024 * 1024 {
        format!("{} MiB", size / (1024 * 1024))
    } else {
        format!("{} KiB", size / 1024)
    }
}

fn bandwidth_mib_s(size: usize, target_bytes: usize) -> f64 {
    let buf = vec![0xA5u8; size];
    let reps = (target_bytes / size).clamp(3, 1024);
    let mut best = f64::INFINITY;
    for _ in 0..3 {
        let started = Instant::now();
        let mut acc = 0u64;
        for _ in 0..reps {
            for chunk in buf.as_chunks::<8>().0 {
                acc = acc.wrapping_add(u64::from_le_bytes(*chunk));
            }
        }
        let elapsed = started.elapsed().as_secs_f64();
        std::hint::black_box(acc);
        best = best.min(elapsed);
    }
    (reps * size) as f64 / best / (1024.0 * 1024.0)
}

fn latency_ns(size: usize, accesses: usize) -> f64 {
    let n = (size / 4).max(16);
    // Deterministic Fisher-Yates shuffle (LCG) so the chase jumps all over
    // the buffer instead of streaming through the prefetcher.
    let mut order: Vec<u32> = (0..n as u32).collect();
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    for i in (1..n).rev() {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let j = (state >> 32) as usize % (i + 1);
        order.swap(i, j);
    }
    let mut best = f64::INFINITY;
    for _ in 0..3 {
        let started = Instant::now();
        let mut idx = order[0] as usize;
        let mut acc = 0u64;
        for _ in 0..accesses {
            idx = order[idx] as usize;
            acc = acc.wrapping_add(idx as u64);
        }
        let elapsed = started.elapsed().as_secs_f64();
        std::hint::black_box(acc);
        best = best.min(elapsed);
    }
    best * 1e9 / accesses as f64
}

fn measure_inner(sizes: &[usize], accesses: usize, bw_target_bytes: usize) -> Vec<Sample> {
    sizes
        .iter()
        .map(|&size| Sample {
            label: size_label(size),
            size_bytes: size,
            latency_ns: latency_ns(size, accesses),
            bandwidth_mib_s: bandwidth_mib_s(size, bw_target_bytes),
        })
        .collect()
}

/// Measure every size class. Takes well under a second on a desktop CPU.
pub fn measure() -> Vec<Sample> {
    measure_inner(&SIZES, 500_000, 64 * 1024 * 1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measure_reports_every_size_class_with_finite_positive_values() {
        // Small sizes/access counts keep the debug test fast; the release
        // `measure()` path uses the full size classes.
        let sizes = [32 * 1024, 1024 * 1024];
        let samples = measure_inner(&sizes, 50_000, 8 * 1024 * 1024);
        assert_eq!(samples.len(), sizes.len());
        for (sample, &size) in samples.iter().zip(&sizes) {
            assert_eq!(sample.size_bytes, size);
            assert!(sample.latency_ns.is_finite() && sample.latency_ns > 0.0, "{sample:?}");
            assert!(sample.bandwidth_mib_s.is_finite() && sample.bandwidth_mib_s > 0.0, "{sample:?}");
        }
    }
}

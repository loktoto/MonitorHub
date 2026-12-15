use std::{
    fs::{self, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

mod gpu_worker;
pub use gpu_worker::{run_gpu_worker, GPU_WORKER_FLAG};

/// Maximum duration for timed runs (24 hours). Continuous mode has no timer cutoff.
pub const MAX_TIMED_SECONDS: u64 = 86_400;
/// Maximum supported CPU worker threads.
pub const MAX_WORKERS: usize = 256;
/// Hard ceiling for memory stress working set (16 GiB); further guarded by OS reserve.
pub const MAX_MEMORY_MIB: usize = 16_384;
/// Minimum memory left untouched for the OS so stress checks stay responsive.
pub const OS_MEMORY_RESERVE_BYTES: u64 = 512 * 1024 * 1024;
/// Maximum scratch file size for disk verification (1 GiB).
pub const MAX_DISK_FILE_MIB: usize = 1_024;
/// Maximum cumulative disk writes per run (64 GiB).
pub const MAX_DISK_WRITE_CAP_MIB: u64 = 65_536;
/// Maximum GPU-memory working set for the VRAM sweep check (MiB). The sweep
/// allocates this much pattern buffer (in fixed chunks held simultaneously),
/// so the cap is a sanity bound; the adapter's dedicated VRAM is checked too.
pub const MAX_VRAM_MIB: usize = 16_384;
/// Maximum delayed-start wait before a check begins (seconds): up to 24 h.
pub const MAX_DELAY_START_SECS: u64 = 86_400;
const CPU_ROUNDS_PER_PASS: u64 = 256;
const GPU_DISPATCHES_PER_PASS: u64 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    Cpu,
    Gpu,
    Memory,
    Disk,
    /// CPU and memory checks running at the same time, in the style of a
    /// combined system stability load.
    Combined,
    /// Dedicated GPU-memory pattern write/read verification (VRAM check).
    Vram,
    /// CPU and GPU loaded at the same time to draw maximum system power.
    Power,
    /// Any combination (at least two) of CPU, memory, GPU and VRAM
    /// subsystems running at the same time.
    Custom,
}
impl Kind {
    pub fn unit(self) -> &'static str {
        match self {
            Self::Cpu => "compute rounds",
            Self::Gpu => "compute dispatches",
            Self::Memory => "memory passes",
            Self::Disk => "file passes",
            Self::Combined | Self::Power | Self::Custom => "work units",
            Self::Vram => "vram passes",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Cpu => "CPU compute",
            Self::Gpu => "GPU check",
            Self::Memory => "Memory patterns",
            Self::Disk => "File I/O",
            Self::Combined => "Combined CPU + memory",
            Self::Vram => "VRAM memory",
            Self::Power => "Power supply (CPU + GPU)",
            Self::Custom => "Combined (custom)",
        }
    }
}

/// How a stress run decides when to finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum RunMode {
    /// Stop after `Config::seconds` elapses (up to 24 hours).
    #[default]
    Timed,
    /// Run continuously until the user clicks Stop, presses Esc, or thermal auto-stop fires.
    Continuous,
    /// Run until `Config::target_passes` verified passes/cycles complete.
    Passes,
}

impl RunMode {
    pub const ALL: [Self; 3] = [Self::Timed, Self::Continuous, Self::Passes];
    pub fn label(self) -> &'static str {
        match self {
            Self::Timed => "Timed",
            Self::Continuous => "Continuous",
            Self::Passes => "Pass count",
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Timed => "timed",
            Self::Continuous => "continuous",
            Self::Passes => "passes",
        }
    }
    pub fn from_str_lossy(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "continuous" | "infinite" | "until_stopped" => Self::Continuous,
            "passes" | "pass" => Self::Passes,
            _ => Self::Timed,
        }
    }
}

/// Selectable CPU stability workloads (ALU integer, FP64 FMA, cache-stride
/// blend, dense FP64 matrix "Linpack-style" load, and a vector FMA load).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize)]
pub enum CpuWorkload {
    /// Deterministic 64-bit integer LCG verified against a fixed known answer.
    #[default]
    IntegerVerify,
    /// Heavy deterministic FP64 multiply-add loop verifying floating-point units.
    FloatFma,
    /// Blended integer + L2/L3 cache stride verification.
    Blend,
    /// Dense FP64 matrix multiply (Linpack-style): maximum power/heat load,
    /// every output element checked against a golden checksum.
    Linpack,
    /// Wide vector FMA loop (AVX2/FMA where the CPU supports it, scalar
    /// multi-chain otherwise), verified against a golden checksum.
    VectorFma,
}

impl CpuWorkload {
    pub const ALL: [Self; 5] = [Self::IntegerVerify, Self::FloatFma, Self::Blend, Self::Linpack, Self::VectorFma];
    pub fn label(self) -> &'static str {
        match self {
            Self::IntegerVerify => "Integer verify (ALU)",
            Self::FloatFma => "Floating-point FMA",
            Self::Blend => "Blend (CPU + cache)",
            Self::Linpack => "Linpack (FP64 matrix)",
            Self::VectorFma => "Vector FMA (AVX2/AVX-512 if available)",
        }
    }
}

/// Working-set size for the cache/matrix CPU workloads, mirroring the
/// Small/Medium/Large data-set choice in classic stability tools.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum DatasetSize {
    Small,
    #[default]
    Medium,
    Large,
}
impl DatasetSize {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];
    pub fn label(self) -> &'static str {
        match self {
            Self::Small => "Small",
            Self::Medium => "Medium (Default)",
            Self::Large => "Large",
        }
    }
    /// Linpack matrix dimension (n×n FP64).
    pub fn linpack_n(self) -> usize {
        match self {
            Self::Small => 64,
            Self::Medium => 128,
            Self::Large => 256,
        }
    }
    /// Blend working-buffer elements (u64 slots per worker).
    pub fn blend_elems(self) -> usize {
        match self {
            Self::Small => 2_048,
            Self::Medium => 8_192,
            Self::Large => 32_768,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub enum MemPattern {
    /// 0x55 / 0xAA alternating, one pattern per 1 MiB block.
    Alternating,
    /// 0x0F / 0xF0 checkerboard, one pattern per 1 MiB block.
    Checkerboard,
    /// A single zero bit walks across each byte. Catches adjacent-bit faults.
    WalkingZero,
    /// A single one bit walks across each byte (complement of WalkingZero).
    WalkingOne,
    /// Whole 1 MiB blocks filled 0x00 / 0xFF alternately (stuck-at faults).
    SolidBlocks,
    /// Each 64-bit word holds its own word index (address-decoding faults).
    AddressWords,
    /// Deterministic per-byte hash. Exercises address decoding and data lines.
    PseudoRandom,
    /// Cumulative ones march across each byte (01, 03, 07, ... FF).
    MarchingOnes,
    /// Cumulative zeros march across each byte (80, C0, E0, ... FF).
    MarchingZeros,
    /// 0x55 / 0xAA alternating per byte position.
    AlternatingBytes,
    /// Incrementing byte ramp offset per 1 MiB block.
    RampBytes,
    /// Decrementing byte ramp (complement direction of RampBytes).
    DescendingRamp,
    /// Each 64-bit word holds the inverse of its own word index.
    AddressInverse,
    /// Each 64-bit word holds twice its index plus one (odd stride).
    StrideWords,
    /// Splitmix hash of a permuted word index (distinct stream from PseudoRandom).
    HashedWords,
    /// A single zero bit walks across each 16-bit word.
    WalkingZero16,
}
impl MemPattern {
    pub const ALL: [Self; 16] = [
        Self::Alternating,
        Self::Checkerboard,
        Self::WalkingZero,
        Self::WalkingOne,
        Self::SolidBlocks,
        Self::AddressWords,
        Self::PseudoRandom,
        Self::MarchingOnes,
        Self::MarchingZeros,
        Self::AlternatingBytes,
        Self::RampBytes,
        Self::DescendingRamp,
        Self::AddressInverse,
        Self::StrideWords,
        Self::HashedWords,
        Self::WalkingZero16,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Alternating => "Alternating 55/AA",
            Self::Checkerboard => "Checkerboard 0F/F0",
            Self::WalkingZero => "Walking zero bit",
            Self::WalkingOne => "Walking one bit",
            Self::SolidBlocks => "Solid 00/FF blocks",
            Self::AddressWords => "Address words",
            Self::PseudoRandom => "Pseudo-random bytes",
            Self::MarchingOnes => "Marching ones",
            Self::MarchingZeros => "Marching zeros",
            Self::AlternatingBytes => "Alternating bytes",
            Self::RampBytes => "Ramp bytes",
            Self::DescendingRamp => "Descending ramp",
            Self::AddressInverse => "Address inverse",
            Self::StrideWords => "Stride words",
            Self::HashedWords => "Hashed words",
            Self::WalkingZero16 => "Walking zero 16-bit",
        }
    }
    /// Lookup by variant name (used for the persisted memory preset).
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| format!("{p:?}") == name.trim())
    }
    fn pseudo_word(word_index: u64) -> u64 {
        let mut x = word_index.wrapping_add(0x9e37_79b9_7f4a_7c15);
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^ (x >> 31)
    }

    /// Fill one 1 MiB block (the unit the memory check iterates) with this
    /// pattern at the block's absolute position. Slice fills/memcpy-speed
    /// stores replace per-byte regeneration.
    pub(crate) fn fill_block(self, block_index: usize, dst: &mut [u8]) {
        const WALK: [u8; 8] = [0xFE, 0xFD, 0xFB, 0xF7, 0xEF, 0xDF, 0xBF, 0x7F];
        match self {
            Self::Alternating => dst.fill(if block_index.is_multiple_of(2) { 0x55 } else { 0xAA }),
            Self::Checkerboard => dst.fill(if block_index.is_multiple_of(2) { 0x0F } else { 0xF0 }),
            Self::WalkingZero | Self::WalkingOne | Self::MarchingOnes | Self::MarchingZeros | Self::AlternatingBytes => {
                const WALK_ONE: [u8; 8] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80];
                const MARCH_ONE: [u8; 8] = [0x01, 0x03, 0x07, 0x0F, 0x1F, 0x3F, 0x7F, 0xFF];
                const MARCH_ZERO: [u8; 8] = [0x80, 0xC0, 0xE0, 0xF0, 0xF8, 0xFC, 0xFE, 0xFF];
                const ALT_BYTES: [u8; 8] = [0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA];
                let table: &[u8; 8] = match self {
                    Self::WalkingZero => &WALK,
                    Self::WalkingOne => &WALK_ONE,
                    Self::MarchingOnes => &MARCH_ONE,
                    Self::MarchingZeros => &MARCH_ZERO,
                    _ => &ALT_BYTES,
                };
                // Block bases are 1 MiB multiples (phase-aligned to the
                // 8-byte cycle): seed one cycle, then double with memmove.
                if dst.len() >= 8 {
                    dst[..8].copy_from_slice(table);
                    let mut filled = 8;
                    while filled < dst.len() {
                        let n = filled.min(dst.len() - filled);
                        dst.copy_within(0..n, filled);
                        filled += n;
                    }
                } else {
                    for (j, byte) in dst.iter_mut().enumerate() {
                        *byte = table[j % 8];
                    }
                }
            }
            Self::SolidBlocks => dst.fill(if block_index.is_multiple_of(2) { 0x00 } else { 0xFF }),
            Self::AddressWords | Self::AddressInverse | Self::StrideWords | Self::HashedWords => {
                let first_word = (block_index * 1024 * 1024 / 8) as u64;
                let word_at = |wi: u64| match self {
                    Self::AddressInverse => !wi,
                    Self::StrideWords => wi.wrapping_mul(2).wrapping_add(1),
                    Self::HashedWords => Self::pseudo_word(wi.wrapping_add(0xA076_1D64_78BD_642F)),
                    _ => wi,
                };
                let (word_chunks, tail) = dst.as_chunks_mut::<8>();
                for (wi, chunk) in word_chunks.iter_mut().enumerate() {
                    chunk.copy_from_slice(&word_at(first_word + wi as u64).to_le_bytes());
                }
                let tail_base = block_index * 1024 * 1024 + word_chunks.len() * 8;
                for (j, byte) in tail.iter_mut().enumerate() {
                    *byte = self.byte(tail_base + j);
                }
            }
            Self::RampBytes | Self::DescendingRamp => {
                let base = block_index * 1024 * 1024;
                for (j, byte) in dst.iter_mut().enumerate() {
                    *byte = self.byte(base + j);
                }
            }
            Self::WalkingZero16 => {
                let base = block_index * 1024 * 1024;
                if dst.len() >= 32 {
                    for (j, byte) in dst.iter_mut().enumerate().take(32) {
                        *byte = self.byte(base + j);
                    }
                    let mut filled = 32;
                    while filled < dst.len() {
                        let n = filled.min(dst.len() - filled);
                        dst.copy_within(0..n, filled);
                        filled += n;
                    }
                } else {
                    for (j, byte) in dst.iter_mut().enumerate() {
                        *byte = self.byte(base + j);
                    }
                }
            }
            Self::PseudoRandom => {
                let first_word = (block_index * 1024 * 1024 / 8) as u64;
                let total = dst.len();
                let (chunks, rem) = dst.as_chunks_mut::<32>();
                for (wi, chunk) in chunks.iter_mut().enumerate() {
                    for j in 0..4 {
                        chunk[j * 8..j * 8 + 8].copy_from_slice(&Self::pseudo_word(first_word + (wi * 4 + j) as u64).to_le_bytes());
                    }
                }
                let rem_len = rem.len();
                let rem_base = block_index * 1024 * 1024 + total - rem_len;
                let rem_words = ((total - rem_len) / 8) as u64;
                let (word_chunks, tail) = rem.as_chunks_mut::<8>();
                for (wi, chunk) in word_chunks.iter_mut().enumerate() {
                    chunk.copy_from_slice(&Self::pseudo_word(first_word + rem_words + wi as u64).to_le_bytes());
                }
                let tail_base = rem_base + rem_len - tail.len();
                for (j, byte) in tail.iter_mut().enumerate() {
                    *byte = self.byte(tail_base + j);
                }
            }
        }
    }

    /// First mismatch in one block as `(absolute offset, expected, actual)`,
    /// compared at word/slice speed rather than byte by byte.
    pub(crate) fn mismatch_block(self, block_index: usize, src: &[u8]) -> Option<(usize, u8, u8)> {
        const WALK: [u8; 8] = [0xFE, 0xFD, 0xFB, 0xF7, 0xEF, 0xDF, 0xBF, 0x7F];
        const WALK_ONE: [u8; 8] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80];
        const MARCH_ONE: [u8; 8] = [0x01, 0x03, 0x07, 0x0F, 0x1F, 0x3F, 0x7F, 0xFF];
        const MARCH_ZERO: [u8; 8] = [0x80, 0xC0, 0xE0, 0xF0, 0xF8, 0xFC, 0xFE, 0xFF];
        const ALT_BYTES: [u8; 8] = [0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA];
        let base = block_index * 1024 * 1024;
        let byte_at = |offset: usize| -> Option<(u8, u8)> {
            let expected = self.byte(base + offset);
            (src[offset] != expected).then_some((expected, src[offset]))
        };
        // Clean-path scan XOR-folds every word (auto-vectorizes, no per-word
        // branch); only an actual mismatch pays for a locating rescan. The
        // fixed-pattern word is hoisted out of the loop (computing it per
        // word would repeat a division for every 8 bytes).
        let fixed_word: Option<u64> = match self {
            Self::Alternating | Self::Checkerboard | Self::SolidBlocks => Some(u64::from_le_bytes([self.byte(base); 8])),
            Self::WalkingZero => Some(u64::from_le_bytes(WALK)),
            Self::WalkingOne => Some(u64::from_le_bytes(WALK_ONE)),
            Self::MarchingOnes => Some(u64::from_le_bytes(MARCH_ONE)),
            Self::MarchingZeros => Some(u64::from_le_bytes(MARCH_ZERO)),
            Self::AlternatingBytes => Some(u64::from_le_bytes(ALT_BYTES)),
            Self::AddressWords
            | Self::AddressInverse
            | Self::StrideWords
            | Self::HashedWords
            | Self::RampBytes
            | Self::DescendingRamp
            | Self::WalkingZero16
            | Self::PseudoRandom => None,
        };
        let first_word = (base / 8) as u64;
        let expected_word = |wi: usize| -> u64 {
            match self {
                Self::AddressWords => first_word + wi as u64,
                Self::AddressInverse => !(first_word + wi as u64),
                Self::StrideWords => (first_word + wi as u64).wrapping_mul(2).wrapping_add(1),
                Self::HashedWords => Self::pseudo_word((first_word + wi as u64).wrapping_add(0xA076_1D64_78BD_642F)),
                Self::RampBytes | Self::DescendingRamp | Self::WalkingZero16 => u64::from_le_bytes(std::array::from_fn(|j| self.byte(base + wi * 8 + j))),
                _ => match fixed_word {
                    Some(word) => word,
                    None => Self::pseudo_word(first_word + wi as u64),
                },
            }
        };
        let mut acc = 0u64;
        if matches!(self, Self::PseudoRandom) {
            // PseudoRandom: unroll four independent splitmix words per step.
            let (chunks, rem) = src.as_chunks::<32>();
            for (wi, chunk) in chunks.iter().enumerate() {
                for j in 0..4 {
                    let got = u64::from_le_bytes(chunk[j * 8..j * 8 + 8].try_into().unwrap());
                    acc |= got ^ Self::pseudo_word(first_word + (wi * 4 + j) as u64);
                }
            }
            let rem_words = (src.len() - rem.len()) / 8;
            for (j, chunk) in rem.as_chunks::<8>().0.iter().enumerate() {
                acc |= u64::from_le_bytes(*chunk) ^ Self::pseudo_word(first_word + (rem_words + j) as u64);
            }
        } else {
            for (wi, chunk) in src.as_chunks::<8>().0.iter().enumerate() {
                acc |= u64::from_le_bytes(*chunk) ^ expected_word(wi);
            }
        }
        let rem_start = src.len() - src.len() % 8;
        let rem_clean = (rem_start..src.len()).all(|off| byte_at(off).is_none());
        if acc == 0 && rem_clean {
            return None;
        }
        for (wi, chunk) in src.as_chunks::<8>().0.iter().enumerate() {
            let got = u64::from_le_bytes(*chunk);
            let want = expected_word(wi);
            if got != want {
                let off = wi * 8 + (0..8).find(|&j| (got >> (j * 8)) & 0xff != (want >> (j * 8)) & 0xff).unwrap_or(0);
                return byte_at(off).map(|(e, a)| (base + off, e, a));
            }
        }
        (rem_start..src.len()).find_map(|off| byte_at(off).map(|(e, a)| (base + off, e, a)))
    }

    /// Byte written at a given absolute offset. Kept deterministic so the
    /// verifier can regenerate it without storing a full copy of the buffer.
    pub fn byte(self, index: usize) -> u8 {
        match self {
            Self::Alternating => {
                if (index / (1024 * 1024)).is_multiple_of(2) {
                    0x55
                } else {
                    0xAA
                }
            }
            Self::Checkerboard => {
                if (index / (1024 * 1024)).is_multiple_of(2) {
                    0x0F
                } else {
                    0xF0
                }
            }
            Self::WalkingZero => !(1u8 << (index % 8)),
            Self::WalkingOne => 1u8 << (index % 8),
            Self::SolidBlocks => {
                if (index / (1024 * 1024)).is_multiple_of(2) {
                    0x00
                } else {
                    0xFF
                }
            }
            Self::AddressWords => (((index / 8) >> ((index % 8) * 8)) & 0xff) as u8,
            // One splitmix64 word per 8 bytes (little-endian); the block
            // fast paths below generate a whole word per step.
            Self::MarchingOnes => [0x01, 0x03, 0x07, 0x0F, 0x1F, 0x3F, 0x7F, 0xFF][index % 8],
            Self::MarchingZeros => [0x80, 0xC0, 0xE0, 0xF0, 0xF8, 0xFC, 0xFE, 0xFF][index % 8],
            Self::AlternatingBytes => {
                if index.is_multiple_of(2) {
                    0x55
                } else {
                    0xAA
                }
            }
            Self::RampBytes => (index + (index / (1024 * 1024)) * 16) as u8,
            Self::DescendingRamp => 255 - (index + (index / (1024 * 1024)) * 16) as u8,
            Self::AddressInverse => ((!(index / 8) as u64) >> ((index % 8) * 8)) as u8,
            Self::StrideWords => ((((index / 8) as u64).wrapping_mul(2).wrapping_add(1)) >> ((index % 8) * 8)) as u8,
            Self::HashedWords => (Self::pseudo_word(((index / 8) as u64).wrapping_add(0xA076_1D64_78BD_642F)) >> ((index % 8) * 8)) as u8,
            Self::WalkingZero16 => {
                let v = !(1u16 << ((index / 2) % 16));
                if index.is_multiple_of(2) {
                    (v & 0xff) as u8
                } else {
                    (v >> 8) as u8
                }
            }
            Self::PseudoRandom => (Self::pseudo_word((index / 8) as u64) >> ((index % 8) * 8)) as u8,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub enum DiskPattern {
    /// Single repeated byte, the historical default.
    Constant,
    /// Alternating bytes, closer to a worst-case write pattern.
    Alternating,
    /// Deterministic per-byte hash.
    PseudoRandom,
}
impl DiskPattern {
    pub const ALL: [Self; 3] = [Self::Constant, Self::Alternating, Self::PseudoRandom];
    pub fn label(self) -> &'static str {
        match self {
            Self::Constant => "Constant A5",
            Self::Alternating => "Alternating 55/AA",
            Self::PseudoRandom => "Pseudo-random bytes",
        }
    }
    pub fn byte(self, index: usize) -> u8 {
        match self {
            Self::Constant => 0xA5,
            Self::Alternating => {
                if (index / 4096).is_multiple_of(2) {
                    0x55
                } else {
                    0xAA
                }
            }
            Self::PseudoRandom => MemPattern::PseudoRandom.byte(index),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum GpuIntensity {
    /// 1024 words, 64 LCG steps — a quick sanity check.
    Light,
    /// 4096 words, 256 steps — the historical default.
    Standard,
    /// 8192 words, 1024 steps — a heavier shader load.
    Heavy,
    /// 16384 words, 2048 steps — sustained compute stress.
    Extreme,
    /// Standard size with a dynamically varying load: the dispatch size
    /// cycles (full → quarter → half → triple-dispatch transient spikes)
    /// while every dispatch is still read back and verified exactly.
    Adaptive,
    /// Pixel-shader render-to-texture at 1024×1024 with adaptive complexity
    /// phases; every pixel of every frame is read back and verified exactly.
    Render3d,
}
impl GpuIntensity {
    pub const ALL: [Self; 6] = [Self::Light, Self::Standard, Self::Heavy, Self::Extreme, Self::Adaptive, Self::Render3d];
    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "Light · 1K × 64",
            Self::Standard => "Standard · 4K × 256",
            Self::Heavy => "Heavy · 8K × 1024",
            Self::Extreme => "Extreme · 16K × 2048",
            Self::Adaptive => "Adaptive · dynamic load",
            Self::Render3d => "3D Render · adaptive",
        }
    }
    pub fn params(self) -> (usize, u32) {
        match self {
            Self::Light => (1024, 64),
            Self::Standard => (4096, 256),
            Self::Heavy => (8192, 1024),
            Self::Extreme => (16384, 2048),
            Self::Adaptive => (4096, 256),
            Self::Render3d => (4096, 256),
        }
    }
    /// Whether the backend should vary the dispatch load over time.
    pub const fn is_adaptive(self) -> bool {
        matches!(self, Self::Adaptive)
    }
    /// Whether this intensity runs the render-to-texture path instead of
    /// compute dispatches.
    pub const fn is_render(self) -> bool {
        matches!(self, Self::Render3d)
    }
}

/// Safe maximum memory (in MiB) that can be allocated for a memory check
/// without starving the OS.
pub fn safe_max_memory_mib(available_bytes: u64) -> usize {
    let usable = available_bytes.saturating_sub(OS_MEMORY_RESERVE_BYTES);
    let seventy_five_pct = available_bytes.saturating_mul(3) / 4;
    let cap = usable.min(seventy_five_pct) / (1024 * 1024);
    (cap as usize).clamp(1, MAX_MEMORY_MIB)
}

/// Parse an `HH:MM` clock time (24 h) from user input; `None` when invalid.
pub fn parse_clock(text: &str) -> Option<(u32, u32)> {
    let (hour, minute) = text.trim().split_once(':')?;
    let hour: u32 = hour.trim().parse().ok()?;
    let minute: u32 = minute.trim().parse().ok()?;
    (hour <= 23 && minute <= 59).then_some((hour, minute))
}

/// Seconds from `now_secs_of_day` until the next occurrence of `hour:minute`
/// (0 when that clock time is now, up to just under 24 h).
pub fn seconds_until_clock(now_secs_of_day: u64, hour: u32, minute: u32) -> Option<u64> {
    if hour > 23 || minute > 59 {
        return None;
    }
    let target = u64::from(hour) * 3600 + u64::from(minute) * 60;
    let now = now_secs_of_day % 86_400;
    Some(if target >= now { target - now } else { target + 86_400 - now })
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Hinnant's algorithm).
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * i64::from(mp) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Inverse of [`days_from_civil`].
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { y + 1 } else { y }, month, day)
}

/// Parse and validate a `YYYY-MM-DD HH:MM` calendar datetime.
pub fn parse_schedule_datetime(text: &str) -> Option<(i64, u32, u32, u32, u32)> {
    let (date, time) = text.trim().split_once(' ')?;
    let mut date_parts = date.split('-');
    let year: i64 = date_parts.next()?.parse().ok()?;
    let month: u32 = date_parts.next()?.parse().ok()?;
    let day: u32 = date_parts.next()?.parse().ok()?;
    if date_parts.next().is_some() || !(1970..=9999).contains(&year) {
        return None;
    }
    let (hour, minute) = parse_clock(time)?;
    // Round-trip rejects impossible dates such as Feb 30.
    (civil_from_days(days_from_civil(year, month, day)) == (year, month, day)).then_some((year, month, day, hour, minute))
}

/// Seconds from `now` (y/m/d/h/m/s) until the `YYYY-MM-DD HH:MM` target.
/// `None` when invalid, already past, or further than the 24 h delay cap.
pub fn seconds_until_datetime(text: &str, now: (i64, u32, u32, u32, u32, u32)) -> Option<u64> {
    let (year, month, day, hour, minute) = parse_schedule_datetime(text)?;
    let target = days_from_civil(year, month, day) * 86_400 + i64::from(hour) * 3600 + i64::from(minute) * 60;
    let (ny, nm, nd, nh, nmi, ns) = now;
    let from = days_from_civil(ny, nm, nd) * 86_400 + i64::from(nh) * 3600 + i64::from(nmi) * 60 + i64::from(ns);
    let diff = target - from;
    (0..=MAX_DELAY_START_SECS as i64).contains(&diff).then_some(diff as u64)
}

/// Format a duration in seconds into a readable label (e.g., `15s`, `30m`, `4h`, `1h 30m`).
pub fn format_duration(seconds: u64) -> String {
    let h = seconds / 3600;
    let m = (seconds % 3600) / 60;
    let s = seconds % 60;
    if h > 0 && m > 0 {
        format!("{h}h {m}m")
    } else if h > 0 {
        format!("{h}h")
    } else if m > 0 && s > 0 {
        format!("{m}m {s}s")
    } else if m > 0 {
        format!("{m}m")
    } else {
        format!("{s}s")
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub kind: Kind,
    pub run_mode: RunMode,
    pub seconds: u64,
    pub target_passes: u64,
    pub workers: usize,
    pub cpu_workload: CpuWorkload,
    pub dataset: DatasetSize,
    pub mib: usize,
    pub directory: PathBuf,
    pub gpu_adapter: Option<String>,
    pub disk_write_limit_mib: u64,
    pub mem_pattern: MemPattern,
    pub disk_pattern: DiskPattern,
    pub gpu_intensity: GpuIntensity,
    /// Stop the whole check at the first verified mismatch (default on).
    pub stop_on_error: bool,
    /// VRAM check only: sweep (nearly) all dedicated GPU memory instead of
    /// the fixed `mib` allocation.
    pub vram_full: bool,
    /// Pin each CPU worker to its own logical core (worker index modulo the
    /// logical core count) where the platform supports thread affinity.
    pub pin_workers: bool,
    /// Run the GPU/VRAM/Power load on every discovered hardware adapter in
    /// parallel instead of only the selected one.
    pub gpu_all_adapters: bool,
    /// Custom memory preset: pattern sequence for the memory subsystem
    /// (empty = the single `mem_pattern`).
    pub mem_patterns: Vec<MemPattern>,
    /// Custom-combination subsystem selection (`Kind::Custom` only).
    pub combined_cpu: bool,
    pub combined_memory: bool,
    pub combined_gpu: bool,
    pub combined_vram: bool,
    /// Wait this long after Start before any load is applied (0 = immediate).
    pub delay_start_secs: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            kind: Kind::Cpu,
            run_mode: RunMode::Timed,
            seconds: 1800,
            target_passes: 4,
            workers: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
            cpu_workload: CpuWorkload::IntegerVerify,
            dataset: DatasetSize::Medium,
            mib: 256,
            directory: std::env::temp_dir(),
            gpu_adapter: None,
            disk_write_limit_mib: 256,
            mem_pattern: MemPattern::Alternating,
            disk_pattern: DiskPattern::Constant,
            gpu_intensity: GpuIntensity::Standard,
            stop_on_error: true,
            vram_full: false,
            pin_workers: false,
            gpu_all_adapters: false,
            mem_patterns: Vec::new(),
            combined_cpu: false,
            combined_memory: false,
            combined_gpu: false,
            combined_vram: false,
            delay_start_secs: 0,
        }
    }
}

impl Config {
    pub fn pass_target_units(&self) -> Option<u64> {
        (self.run_mode == RunMode::Passes).then(|| {
            let cpu = CPU_ROUNDS_PER_PASS.saturating_mul(self.workers as u64);
            let per_pass = match self.kind {
                Kind::Cpu => cpu,
                Kind::Gpu | Kind::Vram => {
                    if self.kind == Kind::Vram {
                        1
                    } else {
                        GPU_DISPATCHES_PER_PASS
                    }
                }
                Kind::Memory | Kind::Disk => 1,
                Kind::Combined => cpu.saturating_add(1),
                Kind::Custom => {
                    let n = u64::from(self.combined_memory) + u64::from(self.combined_vram);
                    cpu.saturating_mul(u64::from(self.combined_cpu)).saturating_add((GPU_DISPATCHES_PER_PASS * u64::from(self.combined_gpu)).saturating_add(n))
                }
                Kind::Power => cpu.saturating_add(GPU_DISPATCHES_PER_PASS),
            };
            self.target_passes.saturating_mul(per_pass)
        })
    }
}

// Export only fields that actually influence this test kind.
impl serde::Serialize for Config {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut out = serializer.serialize_struct("Config", 6)?;
        out.serialize_field("kind", &self.kind)?;
        out.serialize_field("run_mode", &self.run_mode)?;
        match self.run_mode {
            RunMode::Timed => out.serialize_field("duration_seconds", &self.seconds)?,
            RunMode::Continuous => {}
            RunMode::Passes => out.serialize_field("target_passes", &self.target_passes)?,
        }
        match self.kind {
            Kind::Cpu => {
                out.serialize_field("workers", &self.workers)?;
                out.serialize_field("cpu_workload", &self.cpu_workload)?;
                out.serialize_field("dataset", &self.dataset)?;
            }
            Kind::Gpu => {
                out.serialize_field("gpu_adapter", &self.gpu_adapter)?;
                out.serialize_field("intensity", &self.gpu_intensity)?;
            }
            Kind::Memory => {
                out.serialize_field("memory_mib", &self.mib)?;
                out.serialize_field("pattern", &self.mem_pattern)?;
                if !self.mem_patterns.is_empty() {
                    out.serialize_field("memory_patterns", &self.mem_patterns)?;
                }
            }
            Kind::Disk => {
                out.serialize_field("file_mib", &self.mib)?;
                out.serialize_field("directory", &self.directory)?;
                out.serialize_field("write_limit_mib", &self.disk_write_limit_mib)?;
                out.serialize_field("pattern", &self.disk_pattern)?;
            }
            Kind::Combined => {
                out.serialize_field("workers", &self.workers)?;
                out.serialize_field("cpu_workload", &self.cpu_workload)?;
                out.serialize_field("dataset", &self.dataset)?;
                out.serialize_field("memory_mib", &self.mib)?;
                out.serialize_field("pattern", &self.mem_pattern)?;
                if !self.mem_patterns.is_empty() {
                    out.serialize_field("memory_patterns", &self.mem_patterns)?;
                }
            }
            Kind::Vram => {
                out.serialize_field("vram_mib", &self.mib)?;
                out.serialize_field("gpu_adapter", &self.gpu_adapter)?;
                if self.vram_full {
                    out.serialize_field("vram_full", &true)?;
                }
            }
            Kind::Power => {
                out.serialize_field("workers", &self.workers)?;
                out.serialize_field("cpu_workload", &self.cpu_workload)?;
                out.serialize_field("dataset", &self.dataset)?;
                out.serialize_field("gpu_adapter", &self.gpu_adapter)?;
                out.serialize_field("intensity", &self.gpu_intensity)?;
            }
            Kind::Custom => {
                out.serialize_field("combined_cpu", &self.combined_cpu)?;
                out.serialize_field("combined_memory", &self.combined_memory)?;
                out.serialize_field("combined_gpu", &self.combined_gpu)?;
                out.serialize_field("combined_vram", &self.combined_vram)?;
                if self.combined_cpu {
                    out.serialize_field("workers", &self.workers)?;
                    out.serialize_field("cpu_workload", &self.cpu_workload)?;
                    out.serialize_field("dataset", &self.dataset)?;
                }
                if self.combined_memory || self.combined_vram {
                    out.serialize_field("mib", &self.mib)?;
                }
                if self.combined_memory {
                    out.serialize_field("pattern", &self.mem_pattern)?;
                    if !self.mem_patterns.is_empty() {
                        out.serialize_field("memory_patterns", &self.mem_patterns)?;
                    }
                }
                if self.combined_gpu || self.combined_vram {
                    out.serialize_field("gpu_adapter", &self.gpu_adapter)?;
                }
                if self.combined_gpu {
                    out.serialize_field("intensity", &self.gpu_intensity)?;
                }
                if self.combined_vram && self.vram_full {
                    out.serialize_field("vram_full", &true)?;
                }
            }
        }
        if self.delay_start_secs > 0 {
            out.serialize_field("delay_start_secs", &self.delay_start_secs)?;
        }
        if !self.stop_on_error {
            out.serialize_field("stop_on_error", &false)?;
        }
        if self.pin_workers {
            out.serialize_field("pin_workers", &true)?;
        }
        if self.gpu_all_adapters {
            out.serialize_field("gpu_all_adapters", &true)?;
        }
        out.end()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub enum Status {
    Completed,
    Stopped,
    Failed,
    Inconclusive,
    Unavailable,
}
impl std::fmt::Display for Status {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self)
    }
}
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct ReportContext {
    pub cpu: String,
    pub logical_cpus: usize,
    pub memory_total: u64,
    pub adapters: Vec<String>,
    pub os: String,
    pub snapshot_age_seconds: Option<f64>,
}
/// One recorded mismatch, in the style of memory-diagnostic tools: where it
/// happened, what was expected and what was read back. Bounded per run.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ErrorDetail {
    pub location: String,
    pub expected: String,
    pub actual: String,
}
impl ErrorDetail {
    fn new(location: impl Into<String>, expected: impl Into<String>, actual: impl Into<String>) -> Self {
        Self { location: location.into(), expected: expected.into(), actual: actual.into() }
    }
}

/// Work-in-progress counters published by the worker thread for the live UI.
#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub units: u64,
    pub unit_label: &'static str,
    pub errors: u64,
    pub phase: String,
    /// Per-worker health status (true = healthy, false = mismatch observed).
    pub worker_ok: Vec<bool>,
}

/// Why a stopped run was cancelled. Missing means no cause was recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StopCause {
    User,
    Thermal,
    WindowClose,
}

impl StopCause {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::User => "STOPPED BY USER",
            Self::Thermal => "STOPPED AUTOMATICALLY (THERMAL LIMIT)",
            Self::WindowClose => "STOPPED ON WINDOW CLOSE",
        }
    }
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct ResultRecord {
    pub kind: Kind,
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_cause: Option<StopCause>,
    pub detail: String,
    pub verified_units: Option<u64>,
    pub verified_unit: &'static str,
    pub elapsed: f64,
    pub timestamp: u64,
    pub config: Config,
    pub context: ReportContext,
    /// Total mismatches detected (may exceed the number stored in `errors`).
    pub error_count: u64,
    /// First few mismatches, kept for diagnosis.
    pub errors: Vec<ErrorDetail>,
}
#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct Outcome {
    verified: u64,
    detail: String,
    errors: Vec<ErrorDetail>,
    error_count: u64,
}
impl Outcome {
    fn new(verified: u64, detail: String) -> Self {
        Self { verified, detail, errors: Vec::new(), error_count: 0 }
    }
}
#[derive(Debug, serde::Serialize, serde::Deserialize)]
enum TestError {
    Failed(String),
    Unavailable(String),
}
impl From<String> for TestError {
    fn from(s: String) -> Self {
        Self::Failed(s)
    }
}
impl From<&str> for TestError {
    fn from(s: &str) -> Self {
        Self::Failed(s.into())
    }
}
#[derive(Default)]
pub struct State {
    pub running: bool,
    pub progress: String,
    pub started: Option<Instant>,
    pub active_config: Option<Config>,
    pub results: Vec<ResultRecord>,
    /// Live work counters, updated by the worker and read by the UI each frame.
    pub live: Progress,
    pending_stop: Option<(StopCause, Option<String>)>,
}

impl State {
    pub fn request_user_stop(&mut self, cancel: &AtomicBool) {
        self.request_stop(cancel, StopCause::User, None);
    }

    pub fn request_window_close_stop(&mut self, cancel: &AtomicBool) {
        self.request_stop(cancel, StopCause::WindowClose, None);
    }

    pub fn request_thermal_stop(&mut self, cancel: &AtomicBool, reason: String) {
        self.request_stop(cancel, StopCause::Thermal, Some(reason));
    }

    /// The state lock serializes active-run attribution and completion.
    /// The first cancellation wins; later requests cannot relabel it.
    fn request_stop(&mut self, cancel: &AtomicBool, cause: StopCause, detail: Option<String>) {
        if self.running && !cancel.swap(true, Ordering::Relaxed) {
            self.pending_stop = Some((cause, detail));
        }
    }
}

const MAX_STORED_ERRORS: usize = 8;

/// Record a mismatch, keeping only the first few details but counting all.
fn note_error(errors: &mut Vec<ErrorDetail>, count: &mut u64, detail: ErrorDetail) {
    *count += 1;
    if errors.len() < MAX_STORED_ERRORS {
        errors.push(detail);
    }
}

/// Publish a progress snapshot from the worker at a throttled cadence.
fn publish(live: &Mutex<State>, units: u64, errors: u64, phase: &str) {
    if let Ok(mut s) = live.lock() {
        s.live.units = units;
        s.live.errors = errors;
        s.live.phase = phase.to_owned();
    }
}

fn publish_workers(live: &Mutex<State>, units: u64, errors: u64, phase: &str, worker_ok: Vec<bool>) {
    if let Ok(mut s) = live.lock() {
        s.live.units = units;
        s.live.errors = errors;
        s.live.phase = phase.to_owned();
        s.live.worker_ok = worker_ok;
    }
}

fn reached_deadline(deadline: Option<Instant>) -> bool {
    deadline.is_some_and(|d| Instant::now() >= d)
}

pub fn start(
    config: Config,
    state: Arc<Mutex<State>>,
    cancel: Arc<AtomicBool>,
    adapter: Option<crate::gpu_backend::AdapterHandle>,
    context: ReportContext,
) -> Result<(), String> {
    let gpu_adapter = adapter.clone();
    start_with(config, state, cancel, context, adapter, move |config, cancel, deadline, state| gpu(config, gpu_adapter.as_ref(), cancel, deadline, state))
}

pub fn start_gpu_in_worker(
    config: Config,
    state: Arc<Mutex<State>>,
    cancel: Arc<AtomicBool>,
    adapter: Option<crate::gpu_backend::AdapterHandle>,
    context: ReportContext,
    executable: PathBuf,
) -> Result<(), String> {
    if !matches!(config.kind, Kind::Gpu | Kind::Vram) {
        return Err("The GPU worker can only run a GPU or VRAM check.".into());
    }
    let adapter = adapter.as_ref().map(gpu_worker::AdapterKey::from);
    start_with(config, state, cancel, context, None, move |config, cancel, deadline, state| {
        gpu_worker::supervise(&executable, config, adapter, cancel, deadline, state)
    })
}

fn start_with(
    config: Config,
    state: Arc<Mutex<State>>,
    cancel: Arc<AtomicBool>,
    context: ReportContext,
    adapter: Option<crate::gpu_backend::AdapterHandle>,
    run_gpu: impl FnOnce(&Config, &AtomicBool, Option<Instant>, &Mutex<State>) -> Result<Outcome, TestError> + Send + 'static,
) -> Result<(), String> {
    let mode_valid = match config.run_mode {
        RunMode::Timed => (1..=MAX_TIMED_SECONDS).contains(&config.seconds),
        RunMode::Continuous => true,
        RunMode::Passes => (1..=10_000).contains(&config.target_passes),
    };
    let kind_valid = match config.kind {
        Kind::Cpu => (1..=MAX_WORKERS).contains(&config.workers),
        Kind::Gpu => true,
        Kind::Memory => (1..=MAX_MEMORY_MIB).contains(&config.mib),
        Kind::Disk => {
            (1..=MAX_DISK_FILE_MIB).contains(&config.mib)
                && (1..=MAX_DISK_WRITE_CAP_MIB).contains(&config.disk_write_limit_mib)
                && config.disk_write_limit_mib >= config.mib as u64
        }
        Kind::Combined => (1..=MAX_WORKERS).contains(&config.workers) && (1..=MAX_MEMORY_MIB).contains(&config.mib),
        Kind::Vram => (1..=MAX_VRAM_MIB).contains(&config.mib),
        Kind::Power => (1..=MAX_WORKERS).contains(&config.workers),
        Kind::Custom => {
            let subsystems = [config.combined_cpu, config.combined_memory, config.combined_gpu, config.combined_vram].iter().filter(|b| **b).count();
            subsystems >= 2
                && (!config.combined_cpu || (1..=MAX_WORKERS).contains(&config.workers))
                && (!config.combined_memory && !config.combined_vram || (1..=MAX_VRAM_MIB).contains(&config.mib))
        }
    };
    let delay_valid = config.delay_start_secs <= MAX_DELAY_START_SECS;
    if !(mode_valid && kind_valid && delay_valid) {
        return Err(format!(
            "Limits: timed 1–{MAX_TIMED_SECONDS}s (24h) or Continuous/Passes; CPU 1–{MAX_WORKERS} workers; memory 1–{MAX_MEMORY_MIB} MiB; disk file 1–{MAX_DISK_FILE_MIB} MiB (cap >= file size, max {MAX_DISK_WRITE_CAP_MIB} MiB); VRAM 1–{MAX_VRAM_MIB} MiB; delayed start 0–{MAX_DELAY_START_SECS}s."
        ));
    }
    if config.kind == Kind::Disk && config.run_mode == RunMode::Passes && config.target_passes * config.mib as u64 > config.disk_write_limit_mib {
        return Err(format!(
            "{} passes of {} MiB require a write cap of at least {} MiB.",
            config.target_passes,
            config.mib,
            config.target_passes * config.mib as u64,
        ));
    }
    {
        let mut s = state.lock().map_err(|_| "Test state unavailable")?;
        if s.running {
            return Err("A test is already running.".into());
        }
        cancel.store(false, Ordering::Relaxed);
        s.running = true;
        s.pending_stop = None;
        s.progress = "Starting…".into();
        s.started = Some(Instant::now());
        s.active_config = Some(config.clone());
        let worker_count = match config.kind {
            Kind::Cpu | Kind::Combined | Kind::Power => config.workers,
            Kind::Custom if config.combined_cpu => config.workers,
            _ => 1,
        };
        s.live = Progress { units: 0, unit_label: config.kind.unit(), errors: 0, phase: "Preparing…".into(), worker_ok: vec![true; worker_count] };
    }
    thread::spawn(move || {
        // Delayed start: wait (cancellably) before any load or timer begins.
        let mut stopped_during_delay = false;
        if config.delay_start_secs > 0 {
            publish(&state, 0, 0, "Delayed start");
            let delay_end = Instant::now() + Duration::from_secs(config.delay_start_secs);
            while Instant::now() < delay_end {
                if cancel.load(Ordering::Relaxed) {
                    stopped_during_delay = true;
                    break;
                }
                thread::sleep(Duration::from_millis(100).min(delay_end - Instant::now()));
            }
        }
        let started = Instant::now();
        let deadline = match config.run_mode {
            RunMode::Timed => Some(started + Duration::from_secs(config.seconds)),
            RunMode::Continuous | RunMode::Passes => None,
        };
        let result = if stopped_during_delay {
            Ok(Outcome::new(0, "Stopped during delayed start.".into()))
        } else {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match config.kind {
                Kind::Cpu => cpu(&config, &cancel, deadline, &state),
                Kind::Gpu | Kind::Vram => run_gpu(&config, &cancel, deadline, &state),
                Kind::Memory => memory(&config, &cancel, deadline, &state),
                Kind::Disk => disk(&config, &cancel, deadline, &state),
                Kind::Combined => combined(&config, &cancel, deadline, &state),
                Kind::Power => power(&config, adapter.as_ref(), &cancel, deadline, &state),
                Kind::Custom => custom(&config, adapter.as_ref(), &cancel, deadline, &state),
            }))
            .unwrap_or_else(|_| Err(TestError::Failed("Test worker panicked; no result was verified".into())))
        };
        if let Ok(mut s) = state.lock() {
            let (status, mut outcome) = classify(result, cancel.load(Ordering::Relaxed));
            let mut stop_cause = None;
            if let Some((cause, detail)) = s.pending_stop.take() {
                if status == Status::Stopped {
                    stop_cause = Some(cause);
                    if let Some(detail) = detail {
                        outcome.detail = format!("{detail} {}", outcome.detail);
                    }
                }
            }
            let record = ResultRecord {
                kind: config.kind,
                status,
                stop_cause,
                detail: outcome.detail,
                verified_units: Some(outcome.verified),
                verified_unit: config.kind.unit(),
                elapsed: started.elapsed().as_secs_f64(),
                timestamp: SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs(),
                config,
                context,
                error_count: outcome.error_count,
                errors: outcome.errors,
            };
            s.running = false;
            s.progress = "Idle".into();
            s.started = None;
            s.active_config = None;
            s.results.push(record);
        }
    });
    Ok(())
}

fn classify(result: Result<Outcome, TestError>, cancelled: bool) -> (Status, Outcome) {
    fn empty(detail: String) -> Outcome {
        Outcome::new(0, detail)
    }
    match result {
        Ok(outcome) if outcome.error_count > 0 => (Status::Failed, outcome),
        Ok(outcome) if cancelled => (Status::Stopped, outcome),
        Ok(outcome) if outcome.verified == 0 => (Status::Inconclusive, outcome),
        Ok(outcome) => (Status::Completed, outcome),
        Err(TestError::Failed(message)) => (Status::Failed, empty(message)),
        Err(TestError::Unavailable(message)) => (Status::Unavailable, empty(message)),
    }
}

const CPU_EXPECTED: u64 = 0x5841_d5d6_522f_e380;
fn cpu_result_is_correct(actual: u64) -> bool {
    actual == CPU_EXPECTED
}

fn fold_lanes(lanes: &[u32; 32]) -> u64 {
    let mut acc = 0u64;
    for (i, &value) in lanes.iter().enumerate() {
        acc = acc.wrapping_mul(6364136223846793005).wrapping_add(u64::from(value) ^ (i as u64));
    }
    std::hint::black_box(acc)
}

/// 100k 32-bit LCG steps spread over 32 independent lanes (100k multiply-add
/// operations per round) so AVX2 can execute eight lanes per vector op while
/// scalar fallback remains deterministic. The folded result is verified
/// against [`CPU_EXPECTED`].
fn calculation(seed: u64) -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        if is_x86_feature_detected!("avx2") {
            // SAFETY: AVX2 was just detected on this CPU.
            return unsafe { calculation_avx2(seed) };
        }
    }
    calculation_scalar(seed)
}

fn lane_seeds(seed: u64) -> [u32; 32] {
    let base = (seed as u32) ^ ((seed >> 32) as u32);
    let mut lanes = [0u32; 32];
    for (i, slot) in lanes.iter_mut().enumerate() {
        *slot = base.wrapping_add((i as u32 + 1).wrapping_mul(0x9e37_79b9));
    }
    lanes
}

fn calculation_scalar(seed: u64) -> u64 {
    let mut lanes = lane_seeds(seed);
    for _ in 0..3_125 {
        for slot in &mut lanes {
            *slot = slot.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        }
    }
    fold_lanes(&lanes)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn calculation_avx2(seed: u64) -> u64 {
    use std::arch::x86_64::*;
    let lanes = lane_seeds(seed);
    let init = |offset: usize| -> __m256i { _mm256_loadu_si256(lanes.as_ptr().add(offset) as *const __m256i) };
    let mut v = [init(0), init(8), init(16), init(24)];
    let mul = _mm256_set1_epi32(1_664_525);
    let add = _mm256_set1_epi32(1_013_904_223);
    for _ in 0..3_125 {
        for x in &mut v {
            *x = _mm256_add_epi32(_mm256_mullo_epi32(*x, mul), add);
        }
    }
    let mut out = [0u32; 32];
    for (i, x) in v.iter().enumerate() {
        _mm256_storeu_si256(out.as_mut_ptr().add(i * 8) as *mut __m256i, *x);
    }
    fold_lanes(&out)
}

/// Deterministic FP64 multiply-add workload verified against a golden reference
/// computed once on a clean path (exercises FPU/SIMD pipelines). Four
/// independent accumulator chains keep the FMA units busy instead of waiting
/// on one serial dependency chain. On AVX2/FMA CPUs the same 100k FMA
/// operations run as a wide vector loop (runtime-detected), which is several
/// times faster than the latency-bound scalar chains.
fn fma_calculation() -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
            // SAFETY: both features were just detected on this CPU.
            return unsafe { fma_avx2() };
        }
    }
    let (mut a0, mut b0) = (1.000_001_f64, 0.999_997_f64);
    let (mut a1, mut b1) = (1.000_001_f64, 0.999_997_f64);
    let (mut a2, mut b2) = (1.000_001_f64, 0.999_997_f64);
    let (mut a3, mut b3) = (1.000_001_f64, 0.999_997_f64);
    for i in 0..12_500u32 {
        let k = (((i & 255) as f64) * 0.000_125 + 0.5) * 1e-6;
        a0 = a0.mul_add(0.999_999, k);
        b0 = b0.mul_add(1.000_001, -k);
        a1 = a1.mul_add(0.999_999, k);
        b1 = b1.mul_add(1.000001, -k);
        a2 = a2.mul_add(0.999_999, k);
        b2 = b2.mul_add(1.000001, -k);
        a3 = a3.mul_add(0.999_999, k);
        b3 = b3.mul_add(1.000001, -k);
    }
    let c = (a0 + b0) * 0.5 + (a1 + b1) * 0.5 + (a2 + b2) * 0.5 + (a3 + b3) * 0.5;
    std::hint::black_box(c).to_bits()
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn fma_avx2() -> u64 {
    // Two FMAs per slot per step (3125 × 16 × 2 = 100k ops, same work as the
    // scalar path) keeps the vector units saturated better than one per slot.
    let mut buf = [0.0f64; 16];
    for (i, slot) in buf.iter_mut().enumerate() {
        *slot = if i < 8 { 1.000_001 } else { 0.999_997 };
    }
    for step in 0..3_125u32 {
        let k = (((step & 255) as f64) * 0.000_125 + 0.5) * 1e-6;
        for slot in &mut buf[..8] {
            *slot = slot.mul_add(0.999_999, k).mul_add(0.999_999, k);
        }
        for slot in &mut buf[8..] {
            *slot = slot.mul_add(1.000_001, -k).mul_add(1.000_001, -k);
        }
    }
    let c = (buf[..8].iter().sum::<f64>() + buf[8..].iter().sum::<f64>()) * 0.5;
    std::hint::black_box(c).to_bits()
}

macro_rules! vector_fma_body {
    () => {{
        let mut buf = [0.0f64; 32];
        for (i, slot) in buf.iter_mut().enumerate() {
            *slot = 1.0 + i as f64 * 1e-6;
        }
        for _ in 0..2_000 {
            for slot in &mut buf {
                *slot = slot.mul_add(0.999_999, 1e-6);
                *slot = slot.mul_add(1.000_001, -1e-6);
            }
        }
        let acc = buf.iter().fold(0u64, |acc, v| acc.wrapping_add(v.to_bits().rotate_left(1)));
        std::hint::black_box(acc)
    }};
}

/// Wide vector FMA workload: AVX-512 (8×f64) or AVX2/FMA codegen where the
/// CPU advertises it (runtime-detected), otherwise the identical scalar math.
fn vector_fma_calculation() -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        if is_x86_feature_detected!("avx512f") {
            // SAFETY: AVX-512F was just detected on this CPU.
            return unsafe { vector_fma_avx512() };
        }
        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
            // SAFETY: both features were just detected on this CPU.
            return unsafe { vector_fma_avx2() };
        }
    }
    vector_fma_body!()
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f")]
unsafe fn vector_fma_avx512() -> u64 {
    use std::arch::x86_64::*;
    unsafe {
        // Same per-lane math and lane count as the scalar body (32 f64
        // lanes = 4 AVX-512 registers), so the folded checksum is identical.
        let mut v = [_mm512_setzero_pd(), _mm512_setzero_pd(), _mm512_setzero_pd(), _mm512_setzero_pd()];
        let mut init = [0.0f64; 32];
        for (i, slot) in init.iter_mut().enumerate() {
            *slot = 1.0 + i as f64 * 1e-6;
        }
        for (lane, x) in v.iter_mut().enumerate() {
            *x = _mm512_loadu_pd(init.as_ptr().add(lane * 8));
        }
        let ca = _mm512_set1_pd(0.999_999);
        let cb = _mm512_set1_pd(1.000_001);
        let ba = _mm512_set1_pd(1e-6);
        let bb = _mm512_set1_pd(-1e-6);
        for _ in 0..2_000 {
            for x in &mut v {
                *x = _mm512_fmadd_pd(*x, ca, ba);
                *x = _mm512_fmadd_pd(*x, cb, bb);
            }
        }
        let mut buf = [0.0f64; 32];
        for (i, x) in v.iter().enumerate() {
            _mm512_storeu_pd(buf.as_mut_ptr().add(i * 8), *x);
        }
        let acc = buf.iter().fold(0u64, |acc, v| acc.wrapping_add(v.to_bits().rotate_left(1)));
        std::hint::black_box(acc)
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn vector_fma_avx2() -> u64 {
    vector_fma_body!()
}

/// Deterministic Linpack-style inputs: exact binary fractions (multiples of
/// 1/128) so every run reproduces bit-identical products/sums.
fn linpack_inputs(n: usize) -> (Vec<f64>, Vec<f64>) {
    let mut a = vec![0.0; n * n];
    let mut b = vec![0.0; n * n];
    for i in 0..n {
        for j in 0..n {
            a[i * n + j] = (((i * 31 + j * 17) % 97) as f64 - 48.0) * 0.007_812_5;
            b[i * n + j] = (((i * 13 + j * 29) % 89) as f64 - 44.0) * 0.007_812_5;
        }
    }
    (a, b)
}

fn linpack_round(a: &[f64], b: &[f64], c: &mut [f64], n: usize) -> u64 {
    c.fill(0.0);
    for i in 0..n {
        for k in 0..n {
            let aik = a[i * n + k];
            let brow = &b[k * n..k * n + n];
            let crow = &mut c[i * n..i * n + n];
            for j in 0..n {
                crow[j] = crow[j].mul_add(aik, brow[j]);
            }
        }
    }
    let acc = c.iter().fold(0u64, |acc, v| acc.wrapping_add(v.to_bits().rotate_left(1)));
    std::hint::black_box(acc)
}

/// Blended CPU + cache stripe verification. Four independent accumulator
/// chains (stride 4) replace the single serial chain; fill and verify use
/// the identical recurrence, so every slot is still fully checked.
fn blend_calculation(buf: &mut [u64]) -> bool {
    const MUL: u64 = 6364136223846793005;
    const INC: u64 = 1442695040888963407;
    let seed = 0x9e37_79b9_7f4a_7c15u64.wrapping_mul(MUL).wrapping_add(0x243f_6a88_85a3_08d3);
    let (mut a0, mut a1, mut a2, mut a3) = (seed, seed, seed, seed);
    let (mut o0, mut o1, mut o2, mut o3) = (0u64, INC, INC.wrapping_mul(2), INC.wrapping_mul(3));
    let step4 = INC.wrapping_mul(4);
    let rem_start = buf.len() - buf.len() % 4;
    let (groups, rem) = buf.as_chunks_mut::<4>();
    for group in groups.iter_mut() {
        a0 = a0.wrapping_mul(MUL).wrapping_add(o0);
        a1 = a1.wrapping_mul(MUL).wrapping_add(o1);
        a2 = a2.wrapping_mul(MUL).wrapping_add(o2);
        a3 = a3.wrapping_mul(MUL).wrapping_add(o3);
        o0 = o0.wrapping_add(step4);
        o1 = o1.wrapping_add(step4);
        o2 = o2.wrapping_add(step4);
        o3 = o3.wrapping_add(step4);
        group[0] = a0;
        group[1] = a1;
        group[2] = a2;
        group[3] = a3;
    }
    let mut tail = a0;
    let mut tail_off = (rem_start as u64).wrapping_mul(INC);
    for slot in rem.iter_mut() {
        tail = tail.wrapping_mul(MUL).wrapping_add(tail_off);
        tail_off = tail_off.wrapping_add(INC);
        *slot = tail;
    }
    std::hint::black_box(&*buf);
    let (groups, rem) = buf.as_chunks::<4>();
    // Verify each slot against the recurrence from the previous slot in
    // its lane (the stored values), needing no offset accumulators.
    let mut off = 0u64;
    for (gi, group) in groups.iter().enumerate() {
        let prev = if gi == 0 { [seed; 4] } else { groups[gi - 1] };
        if group[0] != prev[0].wrapping_mul(MUL).wrapping_add(off)
            || group[1] != prev[1].wrapping_mul(MUL).wrapping_add(off.wrapping_add(INC))
            || group[2] != prev[2].wrapping_mul(MUL).wrapping_add(off.wrapping_add(INC.wrapping_mul(2)))
            || group[3] != prev[3].wrapping_mul(MUL).wrapping_add(off.wrapping_add(INC.wrapping_mul(3)))
        {
            return false;
        }
        off = off.wrapping_add(step4);
    }
    let mut tail_v = groups.last().map(|g| g[0]).unwrap_or(seed);
    let mut tail_verify_off = (rem_start as u64).wrapping_mul(INC);
    for slot in rem.iter() {
        tail_v = tail_v.wrapping_mul(MUL).wrapping_add(tail_verify_off);
        tail_verify_off = tail_verify_off.wrapping_add(INC);
        if *slot != tail_v {
            return false;
        }
    }
    cpu_result_is_correct(calculation(0))
}

/// Best-effort pinning of the current worker thread to one logical core
/// (worker index modulo the core count). Windows uses thread affinity;
/// other platforms keep the default scheduling.
fn pin_current_thread(worker: usize, cores: usize) {
    #[cfg(target_os = "windows")]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentThread() -> *mut std::ffi::c_void;
            fn SetThreadAffinityMask(thread: *mut std::ffi::c_void, mask: usize) -> usize;
        }
        let core = worker % cores.clamp(1, 64);
        unsafe {
            let _ = SetThreadAffinityMask(GetCurrentThread(), 1usize << core);
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (worker, cores);
    }
}

fn cpu(c: &Config, cancel: &AtomicBool, deadline: Option<Instant>, live: &Mutex<State>) -> Result<Outcome, TestError> {
    let mut rounds = 0u64;
    let mut failures = 0u64;
    let next_publish = Mutex::new(Instant::now());
    let published_rounds = AtomicU64::new(0);
    let published_errors = AtomicU64::new(0);
    let worker_health: Vec<AtomicBool> = (0..c.workers).map(|_| AtomicBool::new(true)).collect();
    let halt = AtomicBool::new(false);
    let fma_expected = if c.cpu_workload == CpuWorkload::FloatFma { fma_calculation() } else { 0 };
    let vector_expected = if c.cpu_workload == CpuWorkload::VectorFma { vector_fma_calculation() } else { 0 };
    let linpack_n = c.dataset.linpack_n();
    let (linpack_a, linpack_b, linpack_expected) = if c.cpu_workload == CpuWorkload::Linpack {
        let (a, b) = linpack_inputs(linpack_n);
        let mut golden = vec![0.0; linpack_n * linpack_n];
        let expected = linpack_round(&a, &b, &mut golden, linpack_n);
        (a, b, expected)
    } else {
        (Vec::new(), Vec::new(), 0)
    };
    // In Pass-count mode, each pass equals 256 verified rounds per worker.
    let target_per_worker = if c.run_mode == RunMode::Passes { Some(c.target_passes.saturating_mul(CPU_ROUNDS_PER_PASS)) } else { None };
    let phase_label = c.cpu_workload.label();
    let pin_cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    thread::scope(|scope| {
        let mut tasks = Vec::new();
        for worker_idx in 0..c.workers {
            let next_publish = &next_publish;
            let live = &live;
            let published_rounds = &published_rounds;
            let published_errors = &published_errors;
            let worker_health = &worker_health;
            let halt = &halt;
            let workload = c.cpu_workload;
            let dataset = c.dataset;
            let stop_on_error = c.stop_on_error;
            let pin_workers = c.pin_workers;
            let linpack_a = &linpack_a;
            let linpack_b = &linpack_b;
            tasks.push(scope.spawn(move || {
                if pin_workers {
                    pin_current_thread(worker_idx, pin_cores);
                }
                let mut blend_buf = if workload == CpuWorkload::Blend { vec![0u64; dataset.blend_elems()] } else { Vec::new() };
                let mut linpack_c = if workload == CpuWorkload::Linpack { vec![0.0f64; linpack_n * linpack_n] } else { Vec::new() };
                let mut n = 0u64;
                let mut bad = 0u64;
                while !reached_deadline(deadline) && !cancel.load(Ordering::Relaxed) && !halt.load(Ordering::Relaxed) && target_per_worker.is_none_or(|t| n < t)
                {
                    let ok = match workload {
                        CpuWorkload::IntegerVerify => cpu_result_is_correct(calculation(0)),
                        CpuWorkload::FloatFma => fma_calculation() == fma_expected,
                        CpuWorkload::Blend => blend_calculation(&mut blend_buf),
                        CpuWorkload::Linpack => linpack_round(linpack_a, linpack_b, &mut linpack_c, linpack_n) == linpack_expected,
                        CpuWorkload::VectorFma => vector_fma_calculation() == vector_expected,
                    };
                    if !ok {
                        bad += 1;
                        worker_health[worker_idx].store(false, Ordering::Relaxed);
                        published_errors.fetch_add(1, Ordering::Relaxed);
                        if stop_on_error {
                            halt.store(true, Ordering::Relaxed);
                        }
                    }
                    n += 1;
                    if n.is_multiple_of(64) {
                        published_rounds.fetch_add(64, Ordering::Relaxed);
                        // Publish at most ~5 times a second across all workers.
                        if let Ok(mut next) = next_publish.lock() {
                            if Instant::now() >= *next {
                                *next = Instant::now() + Duration::from_millis(200);
                                drop(next);
                                let health: Vec<bool> = worker_health.iter().map(|f| f.load(Ordering::Relaxed)).collect();
                                publish_workers(live, published_rounds.load(Ordering::Relaxed), published_errors.load(Ordering::Relaxed), phase_label, health);
                            }
                        }
                    }
                }
                (n, bad)
            }));
        }
        for task in tasks {
            match task.join() {
                Ok((n, bad)) => {
                    rounds += n;
                    failures += bad;
                    published_rounds.fetch_add(n % 64, Ordering::Relaxed);
                }
                Err(_) => failures += 1,
            }
        }
    });
    let health: Vec<bool> = worker_health.iter().map(|f| f.load(Ordering::Relaxed)).collect();
    publish_workers(live, rounds, failures, phase_label, health);
    if failures > 0 {
        Ok(Outcome {
            verified: rounds.saturating_sub(failures),
            detail: format!("{failures} computation mismatches or worker failures after {rounds} checked rounds"),
            errors: Vec::new(),
            error_count: failures,
        })
    } else {
        Ok(Outcome::new(rounds, format!("{rounds} checked {} rounds across {} workers; no mismatches detected", phase_label, c.workers)))
    }
}

fn memory(c: &Config, cancel: &AtomicBool, deadline: Option<Instant>, live: &Mutex<State>) -> Result<Outcome, TestError> {
    let mut sys = sysinfo::System::new();
    sys.refresh_memory();
    let requested = c.mib as u64 * 1024 * 1024;
    let allowed_mib = safe_max_memory_mib(sys.available_memory());
    if c.mib > allowed_mib {
        return Err(format!("Requested {} MiB exceeds safe available memory limit ({allowed_mib} MiB, preserving OS headroom).", c.mib,).into());
    }
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(requested as usize).map_err(|e| format!("Allocation failed: {e}"))?;
    bytes.resize(requested as usize, 0u8);
    let patterns: Vec<MemPattern> = if c.mem_patterns.is_empty() { vec![c.mem_pattern] } else { c.mem_patterns.clone() };
    let pattern_desc = if patterns.len() == 1 {
        patterns[0].label().to_owned()
    } else {
        format!("custom sequence [{}]", patterns.iter().map(|p| p.label()).collect::<Vec<_>>().join(" + "))
    };
    let mut seq = 0usize;
    let target_passes = (c.run_mode == RunMode::Passes).then_some(c.target_passes);
    let mut passes = 0u64;
    let mut errors: Vec<ErrorDetail> = Vec::new();
    let mut error_count = 0u64;
    let mut last_publish = Instant::now();
    while !reached_deadline(deadline) && !cancel.load(Ordering::Relaxed) && target_passes.is_none_or(|t| passes < t) {
        let pattern = patterns[seq % patterns.len()];
        seq += 1;
        // Fill with the deterministic per-byte pattern for this pass. Check
        // cancellation per 1 MiB block so Stop stays responsive on large regions.
        for (block, chunk) in bytes.chunks_mut(1024 * 1024).enumerate() {
            if cancel.load(Ordering::Relaxed) || reached_deadline(deadline) {
                publish(live, passes, error_count, pattern_desc.as_str());
                return Ok(Outcome {
                    verified: passes,
                    detail: format!("{passes} complete write/read passes over {} MiB with {}", c.mib, pattern_desc.as_str()),
                    errors,
                    error_count,
                });
            }
            pattern.fill_block(block, chunk);
        }
        std::hint::black_box(&mut bytes);
        let errors_before = error_count;
        // Verify at slice/word speed; on mismatch keep an address-style
        // record (first mismatching byte per 1 MiB block) like a memory diagnostic.
        'verify: for (block, chunk) in bytes.chunks(1024 * 1024).enumerate() {
            if cancel.load(Ordering::Relaxed) || reached_deadline(deadline) {
                publish(live, passes, error_count, pattern_desc.as_str());
                return Ok(Outcome {
                    verified: passes,
                    detail: format!("{passes} complete write/read passes over {} MiB with {}", c.mib, pattern_desc.as_str()),
                    errors,
                    error_count,
                });
            }
            if let Some((index, expected, actual)) = pattern.mismatch_block(block, chunk) {
                note_error(
                    &mut errors,
                    &mut error_count,
                    ErrorDetail::new(format!("pass {} · offset {index} ({:#x})", passes + 1, index), format!("{expected:#04x}"), format!("{actual:#04x}")),
                );
                if error_count >= MAX_STORED_ERRORS as u64 {
                    break 'verify;
                }
            }
        }
        if error_count > errors_before {
            if !c.stop_on_error {
                publish(live, passes, error_count, "Memory patterns");
                continue;
            }
            let detail = format!("{error_count} byte mismatch(es) in pass {} with {}", passes + 1, pattern_desc.as_str());
            publish(live, passes, error_count, "Memory patterns");
            return Ok(Outcome { verified: passes, detail, errors, error_count });
        }
        passes += 1;
        if last_publish.elapsed() >= Duration::from_millis(200) {
            last_publish = Instant::now();
            publish(live, passes, error_count, pattern_desc.as_str());
        }
    }
    publish(live, passes, error_count, pattern_desc.as_str());
    if error_count > 0 {
        return Ok(Outcome {
            verified: passes,
            detail: format!("{passes} complete write/read passes over {} MiB with {}; {error_count} mismatch(es) recorded", c.mib, pattern_desc.as_str()),
            errors,
            error_count,
        });
    }
    Ok(Outcome::new(passes, format!("{passes} complete write/read passes over {} MiB with {}; no mismatches detected", c.mib, pattern_desc.as_str())))
}

pub(crate) struct Scratch(PathBuf);
#[cfg(unix)]
impl Scratch {
    pub(crate) fn unlink(&self) -> std::io::Result<()> {
        fs::remove_file(&self.0)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn scratch(dir: &Path) -> Result<(Scratch, fs::File), String> {
    scratch_with_options(dir, OpenOptions::new().read(true).write(true).create_new(true))
}

pub(crate) fn scratch_with_options(dir: &Path, options: &OpenOptions) -> Result<(Scratch, fs::File), String> {
    for attempt in 0..100 {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let path = dir.join(format!("monitor-hub-{}-{nonce}-{attempt}.tmp", std::process::id()));
        match options.open(&path) {
            Ok(file) => return Ok((Scratch(path), file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Cannot create test file: {e}")),
        }
    }
    Err("Could not create a unique test file".into())
}
fn disk(c: &Config, cancel: &AtomicBool, deadline: Option<Instant>, live: &Mutex<State>) -> Result<Outcome, TestError> {
    disk_with_cap(c, cancel, deadline, c.disk_write_limit_mib, live)
}
fn disk_with_cap(c: &Config, cancel: &AtomicBool, deadline: Option<Instant>, cap_mib: u64, live: &Mutex<State>) -> Result<Outcome, TestError> {
    let (_scratch, mut file) = scratch(&c.directory)?;
    let pattern = c.disk_pattern;
    let block: Vec<u8> = (0..1024 * 1024).map(|i| pattern.byte(i)).collect();
    let target_passes = (c.run_mode == RunMode::Passes).then_some(c.target_passes);
    let mut passes = 0u64;
    let mut written = 0u64;
    let mut errors: Vec<ErrorDetail> = Vec::new();
    let mut error_count = 0u64;
    while !reached_deadline(deadline) && !cancel.load(Ordering::Relaxed) && written + c.mib as u64 <= cap_mib && target_passes.is_none_or(|t| passes < t) {
        let errors_before = error_count;
        file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
        for _ in 0..c.mib {
            if cancel.load(Ordering::Relaxed) || reached_deadline(deadline) {
                publish(live, passes, error_count, pattern.label());
                return Ok(Outcome::new(passes, format!("{passes} verified passes; {written} MiB written")));
            }
            file.write_all(&block).map_err(|e| format!("Write failed: {e}"))?;
            written += 1;
        }
        file.sync_all().map_err(|e| format!("Flush failed: {e}"))?;
        file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
        let mut read = vec![0; block.len()];
        for chunk_index in 0..c.mib {
            if cancel.load(Ordering::Relaxed) || reached_deadline(deadline) {
                publish(live, passes, error_count, pattern.label());
                return Ok(Outcome { verified: passes, detail: format!("{passes} verified passes; {written} MiB written"), errors, error_count });
            }
            file.read_exact(&mut read).map_err(|e| format!("Read failed: {e}"))?;
            if read != block {
                let offset = read.iter().zip(block.iter()).position(|(a, b)| a != b).unwrap_or(0);
                note_error(
                    &mut errors,
                    &mut error_count,
                    ErrorDetail::new(
                        format!("pass {} · chunk {chunk_index} · offset {offset}", passes + 1),
                        format!("{:#04x}", block[offset]),
                        format!("{:#04x}", read[offset]),
                    ),
                );
            }
        }
        if error_count > errors_before {
            if !c.stop_on_error {
                publish(live, passes, error_count, pattern.label());
                continue;
            }
            let detail = format!("{error_count} readback mismatch(es) with {}", pattern.label());
            publish(live, passes, error_count, pattern.label());
            return Ok(Outcome { verified: passes, detail, errors, error_count });
        }
        passes += 1;
        publish(live, passes, error_count, pattern.label());
    }
    publish(live, passes, error_count, pattern.label());
    if error_count > 0 {
        return Ok(Outcome {
            verified: passes,
            detail: format!("{passes} verified passes; {written} MiB written with {}; {error_count} mismatch(es) recorded", pattern.label()),
            errors,
            error_count,
        });
    }
    Ok(Outcome::new(passes, format!("{passes} verified passes; {written} MiB written with {}", pattern.label())))
}

/// Merge two sub-check outcomes (combined / power): sums verified work and
/// errors, keeps the first mismatch details, preserves Unavailable, and
/// joins any hard failures.
fn merge_pair(prefix: &str, phase: &str, parts: [(&str, Result<Outcome, TestError>); 2], live: &Mutex<State>) -> Result<Outcome, TestError> {
    merge_parts(prefix, phase, parts.into_iter().map(|(n, r)| (n.to_owned(), r)).collect(), live)
}

fn merge_parts(prefix: &str, phase: &str, parts: Vec<(String, Result<Outcome, TestError>)>, live: &Mutex<State>) -> Result<Outcome, TestError> {
    let (mut verified, mut errors, mut error_count) = (0u64, Vec::new(), 0u64);
    let (mut details, mut failures) = (Vec::new(), Vec::new());
    for (name, result) in parts {
        match result {
            Ok(outcome) => {
                verified += outcome.verified;
                error_count += outcome.error_count;
                for detail in outcome.errors {
                    if errors.len() < MAX_STORED_ERRORS {
                        errors.push(detail);
                    }
                }
                details.push(format!("{name}: {}", outcome.detail));
            }
            Err(TestError::Failed(message)) => failures.push(format!("{name}: {message}")),
            Err(TestError::Unavailable(message)) => {
                return Err(TestError::Unavailable(format!("{name}: {message}")));
            }
        }
    }
    publish(live, verified, error_count, phase);
    if !failures.is_empty() {
        return Err(TestError::Failed(failures.join(" · ")));
    }
    Ok(Outcome { verified, detail: format!("{prefix}; {} · {} mismatch(es)", details.join(" · "), error_count), errors, error_count })
}

/// Run the CPU and memory correctness checks at the same time and present one
/// combined result. Each subsystem keeps its own safety limits and publishes
/// into a private state; this function merges their counters for the live UI
/// and keeps the first mismatches from either worker.
fn combined(c: &Config, cancel: &AtomicBool, deadline: Option<Instant>, live: &Mutex<State>) -> Result<Outcome, TestError> {
    let mut cpu_config = c.clone();
    cpu_config.kind = Kind::Cpu;
    let mut mem_config = c.clone();
    mem_config.kind = Kind::Memory;

    let cpu_live = Mutex::new(State::default());
    let mem_live = Mutex::new(State::default());
    let done = AtomicBool::new(false);
    let merge = || {
        let cpu = cpu_live.lock().map(|s| s.live.clone()).unwrap_or_default();
        let mem = mem_live.lock().map(|s| s.live.clone()).unwrap_or_default();
        publish_workers(live, cpu.units + mem.units, cpu.errors + mem.errors, "CPU + memory", cpu.worker_ok);
    };

    let (cpu_result, mem_result) = thread::scope(|scope| {
        let cpu_handle = scope.spawn(|| cpu(&cpu_config, cancel, deadline, &cpu_live));
        let mem_handle = scope.spawn(|| memory(&mem_config, cancel, deadline, &mem_live));
        let merger = scope.spawn(|| {
            while !done.load(Ordering::Relaxed) && !reached_deadline(deadline) {
                merge();
                thread::sleep(Duration::from_millis(200));
            }
        });
        let cpu_result = cpu_handle.join().unwrap_or_else(|_| Err(TestError::Failed("CPU worker panicked during combined check".into())));
        let mem_result = mem_handle.join().unwrap_or_else(|_| Err(TestError::Failed("Memory worker panicked during combined check".into())));
        done.store(true, Ordering::Relaxed);
        let _ = merger.join();
        (cpu_result, mem_result)
    });
    merge();

    merge_pair("Combined CPU + memory load", "CPU + memory", [("CPU", cpu_result), ("Memory", mem_result)], live)
}

fn gpu_dispatch(
    config: &Config,
    adapter: Option<&crate::gpu_backend::AdapterHandle>,
    cancel: &AtomicBool,
    deadline: Option<Instant>,
    on_progress: &mut dyn FnMut(u64, u64, &str),
) -> Result<crate::gpu_backend::ComputeOutcome, crate::gpu_backend::ComputeError> {
    let intensity = config.gpu_intensity;
    let target_dispatches = config.pass_target_units();
    if config.kind == Kind::Vram {
        // VRAM sweep: pattern buffers totalling the requested (or, with
        // `vram_full`, nearly all dedicated) GPU memory are held
        // simultaneously in fixed chunks; every sweep rewrites each chunk
        // and reads it back word-for-word. One staging chunk is extra.
        const CHUNK: u64 = crate::gpu_backend::VRAM_CHUNK_BYTES;
        let dedicated = adapter.and_then(|a| a.info().dedicated_video_memory).filter(|d| *d > 0);
        let total = if config.vram_full {
            let Some(dedicated) = dedicated else {
                return Err(crate::gpu_backend::ComputeError::Unavailable(
                    "Full VRAM sweep needs an adapter that reports dedicated video memory (DXGI); pick a VRAM size instead.".into(),
                ));
            };
            // Keep headroom for the staging chunk, the display/compositor
            // and driver allocations so the sweep never starves the desktop.
            let reserve = (dedicated / 16).clamp(256 * 1024 * 1024, 1024 * 1024 * 1024);
            if dedicated <= reserve + CHUNK * 2 {
                return Err(crate::gpu_backend::ComputeError::Unavailable(format!(
                    "Dedicated video memory ({dedicated} bytes) is too small for a full sweep with staging headroom."
                )));
            }
            (dedicated - reserve - CHUNK) / CHUNK * CHUNK
        } else {
            let mib_bytes = config.mib as u64 * 1024 * 1024;
            mib_bytes.div_ceil(CHUNK) * CHUNK
        };
        if let Some(dedicated) = dedicated {
            if total + CHUNK > dedicated {
                return Err(crate::gpu_backend::ComputeError::Unavailable(format!(
                    "VRAM sweep needs {} bytes for pattern buffers plus one staging chunk but the adapter reports {dedicated} bytes of dedicated video memory; lower the VRAM size.",
                    total + CHUNK
                )));
            }
        }
        crate::gpu_backend::run_vram_sweep(
            adapter,
            total,
            if config.vram_full { "Full VRAM sweep" } else { "VRAM sweep" },
            target_dispatches,
            config.stop_on_error,
            cancel,
            deadline,
            on_progress,
        )
    } else if intensity.is_render() {
        crate::gpu_backend::run_render_stress(adapter, intensity.label(), target_dispatches, config.stop_on_error, cancel, deadline, on_progress)
    } else {
        let (words, steps) = intensity.params();
        crate::gpu_backend::run_compute_stress(
            adapter,
            words,
            steps,
            intensity.is_adaptive(),
            intensity.label(),
            target_dispatches,
            config.stop_on_error,
            cancel,
            deadline,
            on_progress,
        )
    }
}

fn map_compute_outcome(result: Result<crate::gpu_backend::ComputeOutcome, crate::gpu_backend::ComputeError>) -> Result<Outcome, TestError> {
    match result {
        Ok(outcome) => {
            if let Some((index, expected, actual)) = outcome.mismatch {
                Ok(Outcome {
                    verified: outcome.verified,
                    detail: outcome.detail,
                    errors: vec![ErrorDetail::new(format!("word {index}"), format!("{expected:#010x}"), format!("{actual:#010x}"))],
                    error_count: outcome.error_count.max(1),
                })
            } else if outcome.error_count > 0 {
                Ok(Outcome { verified: outcome.verified, detail: outcome.detail, errors: Vec::new(), error_count: outcome.error_count })
            } else {
                Ok(Outcome::new(outcome.verified, outcome.detail))
            }
        }
        Err(crate::gpu_backend::ComputeError::Unavailable(msg)) => Err(TestError::Unavailable(msg)),
        Err(crate::gpu_backend::ComputeError::Failed(msg)) => Err(TestError::Failed(msg)),
    }
}

/// Merge per-adapter outcomes from a multi-GPU run: verified units and error
/// counts sum, the first mismatch wins, per-adapter details are joined. If
/// every adapter failed, the first error is returned unchanged.
fn merge_compute_outcomes(
    results: Vec<Result<crate::gpu_backend::ComputeOutcome, crate::gpu_backend::ComputeError>>,
) -> Result<crate::gpu_backend::ComputeOutcome, crate::gpu_backend::ComputeError> {
    let mut verified = 0u64;
    let mut error_count = 0u64;
    let mut first_mismatch = None;
    let mut details: Vec<String> = Vec::new();
    let mut failures: Vec<String> = Vec::new();
    let mut first_error: Option<crate::gpu_backend::ComputeError> = None;
    for result in results {
        match result {
            Ok(outcome) => {
                verified += outcome.verified;
                error_count += outcome.error_count;
                if first_mismatch.is_none() {
                    first_mismatch = outcome.mismatch;
                }
                details.push(outcome.detail);
            }
            Err(err) => {
                let message = match &err {
                    crate::gpu_backend::ComputeError::Unavailable(m) | crate::gpu_backend::ComputeError::Failed(m) => m.clone(),
                };
                failures.push(message);
                if first_error.is_none() {
                    first_error = Some(err);
                }
            }
        }
    }
    if details.is_empty() {
        return Err(first_error.expect("a failure was recorded"));
    }
    let mut detail = details.join(" · ");
    if !failures.is_empty() {
        error_count += failures.len() as u64;
        detail.push_str(&format!("; {} adapter(s) failed: {}", failures.len(), failures.join("; ")));
    }
    Ok(crate::gpu_backend::ComputeOutcome { verified, detail, mismatch: first_mismatch, error_count })
}

/// Parallel multi-adapter run. Returns `None` when fewer than two hardware
/// adapters are discovered (the caller then uses the single-adapter path).
fn gpu_multi(
    config: &Config,
    adapter: Option<&crate::gpu_backend::AdapterHandle>,
    cancel: &AtomicBool,
    deadline: Option<Instant>,
    live: &Mutex<State>,
) -> Option<Result<Outcome, TestError>> {
    adapter?;
    let adapters: Vec<crate::gpu_backend::AdapterHandle> =
        crate::telemetry::discover_adapters().into_iter().filter(|a| !a.software).map(|a| a.handle).collect();
    if adapters.len() < 2 {
        return None;
    }
    let total_units = Arc::new(AtomicU64::new(0));
    let total_errors = Arc::new(AtomicU64::new(0));
    let results: Vec<Result<crate::gpu_backend::ComputeOutcome, crate::gpu_backend::ComputeError>> = thread::scope(|scope| {
        let mut handles = Vec::new();
        for handle in &adapters {
            let total_units = Arc::clone(&total_units);
            let total_errors = Arc::clone(&total_errors);
            handles.push(scope.spawn(move || {
                let mut last_units = 0u64;
                let mut last_errors = 0u64;
                let mut progress = |units: u64, errors: u64, phase: &str| {
                    total_units.fetch_add(units.saturating_sub(last_units), Ordering::Relaxed);
                    last_units = units;
                    total_errors.fetch_add(errors.saturating_sub(last_errors), Ordering::Relaxed);
                    last_errors = errors;
                    publish(live, total_units.load(Ordering::Relaxed), total_errors.load(Ordering::Relaxed), phase);
                };
                gpu_dispatch(config, Some(handle), cancel, deadline, &mut progress)
            }));
        }
        handles.into_iter().map(|h| h.join().unwrap_or_else(|_| Err(crate::gpu_backend::ComputeError::Failed("multi-GPU worker panicked".into())))).collect()
    });
    Some(map_compute_outcome(merge_compute_outcomes(results)))
}

fn gpu(
    config: &Config,
    adapter: Option<&crate::gpu_backend::AdapterHandle>,
    cancel: &AtomicBool,
    deadline: Option<Instant>,
    live: &Mutex<State>,
) -> Result<Outcome, TestError> {
    if config.gpu_all_adapters {
        if let Some(result) = gpu_multi(config, adapter, cancel, deadline, live) {
            return result;
        }
    }
    let mut on_progress = |units: u64, errors: u64, phase: &str| {
        publish(live, units, errors, phase);
    };
    map_compute_outcome(gpu_dispatch(config, adapter, cancel, deadline, &mut on_progress))
}

/// Maximum-power check: CPU and GPU loads run at the same time so the power
/// supply sees its worst-case draw. Sub-results merge like [`combined`].
fn power(
    c: &Config,
    adapter: Option<&crate::gpu_backend::AdapterHandle>,
    cancel: &AtomicBool,
    deadline: Option<Instant>,
    live: &Mutex<State>,
) -> Result<Outcome, TestError> {
    if adapter.is_none() {
        return Err(TestError::Unavailable("Power supply check needs a GPU adapter; none was selected or discovered.".into()));
    }
    let mut cpu_config = c.clone();
    cpu_config.kind = Kind::Cpu;
    let mut gpu_config = c.clone();
    gpu_config.kind = Kind::Gpu;

    let cpu_live = Mutex::new(State::default());
    let gpu_live = Mutex::new(State::default());
    let done = AtomicBool::new(false);
    let merge = |cpu_live: &Mutex<State>, gpu_live: &Mutex<State>| {
        let cpu = cpu_live.lock().map(|s| s.live.clone()).unwrap_or_default();
        let gpu = gpu_live.lock().map(|s| s.live.clone()).unwrap_or_default();
        publish_workers(live, cpu.units + gpu.units, cpu.errors + gpu.errors, "CPU + GPU (power)", cpu.worker_ok);
    };

    let (cpu_result, gpu_result) = thread::scope(|scope| {
        let cpu_handle = scope.spawn(|| cpu(&cpu_config, cancel, deadline, &cpu_live));
        let gpu_handle = scope.spawn(|| gpu(&gpu_config, adapter, cancel, deadline, &gpu_live));
        let merger = scope.spawn(|| {
            while !done.load(Ordering::Relaxed) && !reached_deadline(deadline) {
                merge(&cpu_live, &gpu_live);
                thread::sleep(Duration::from_millis(200));
            }
        });
        let cpu_result = cpu_handle.join().unwrap_or_else(|_| Err(TestError::Failed("CPU worker panicked during power check".into())));
        let gpu_result = gpu_handle.join().unwrap_or_else(|_| Err(TestError::Failed("GPU worker panicked during power check".into())));
        done.store(true, Ordering::Relaxed);
        let _ = merger.join();
        (cpu_result, gpu_result)
    });
    merge(&cpu_live, &gpu_live);

    merge_pair("Power supply load (CPU + GPU)", "CPU + GPU (power)", [("CPU", cpu_result), ("GPU", gpu_result)], live)
}

/// Custom combination: any at-least-two subset of CPU / memory / GPU /
/// VRAM subsystems running at the same time (the fixed Combined and Power
/// checks are the two-subsystem special cases). Each subsystem keeps its
/// own safety limits and a private live state that is merged for display.
fn custom(
    c: &Config,
    adapter: Option<&crate::gpu_backend::AdapterHandle>,
    cancel: &AtomicBool,
    deadline: Option<Instant>,
    live: &Mutex<State>,
) -> Result<Outcome, TestError> {
    let mut subsystems: Vec<(&'static str, Config)> = Vec::new();
    if c.combined_cpu {
        let mut cfg = c.clone();
        cfg.kind = Kind::Cpu;
        subsystems.push(("CPU", cfg));
    }
    if c.combined_memory {
        let mut cfg = c.clone();
        cfg.kind = Kind::Memory;
        subsystems.push(("Memory", cfg));
    }
    if c.combined_gpu {
        let mut cfg = c.clone();
        cfg.kind = Kind::Gpu;
        subsystems.push(("GPU", cfg));
    }
    if c.combined_vram {
        let mut cfg = c.clone();
        cfg.kind = Kind::Vram;
        subsystems.push(("VRAM", cfg));
    }
    if subsystems.len() < 2 {
        return Err(TestError::Failed("Custom combination needs at least two subsystems.".into()));
    }
    let cpu_at = subsystems.iter().position(|(name, _)| *name == "CPU");
    let lives: Vec<Mutex<State>> = subsystems.iter().map(|_| Mutex::new(State::default())).collect();
    let done = AtomicBool::new(false);
    let merge_live = |lives: &[Mutex<State>]| {
        let (mut units, mut errors) = (0u64, 0u64);
        for sub in lives {
            let state = sub.lock().map(|s| s.live.clone()).unwrap_or_default();
            units += state.units;
            errors += state.errors;
        }
        let worker_ok = cpu_at.and_then(|i| lives[i].lock().ok().map(|s| s.live.worker_ok.clone())).unwrap_or_else(|| vec![true]);
        publish_workers(live, units, errors, "Custom combined", worker_ok);
    };
    let results: Vec<(String, Result<Outcome, TestError>)> = thread::scope(|scope| {
        let mut handles = Vec::new();
        for ((name, cfg), sub_live) in subsystems.iter().zip(lives.iter()) {
            let name = *name;
            handles.push((
                name,
                scope.spawn(move || match name {
                    "CPU" => cpu(cfg, cancel, deadline, sub_live),
                    "Memory" => memory(cfg, cancel, deadline, sub_live),
                    _ => gpu(cfg, adapter, cancel, deadline, sub_live),
                }),
            ));
        }
        let merger = scope.spawn(|| {
            while !done.load(Ordering::Relaxed) && !reached_deadline(deadline) {
                merge_live(&lives);
                thread::sleep(Duration::from_millis(200));
            }
        });
        let collected: Vec<(String, Result<Outcome, TestError>)> = handles
            .into_iter()
            .map(|(name, handle)| {
                let result = handle.join().unwrap_or_else(|_| Err(TestError::Failed(format!("{name} worker panicked during custom combination"))));
                (name.to_owned(), result)
            })
            .collect();
        done.store(true, Ordering::Relaxed);
        let _ = merger.join();
        collected
    });
    merge_live(&lives);
    merge_parts("Custom combination load", "Custom combined", results, live)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn dummy_live() -> Mutex<State> {
        Mutex::new(State::default())
    }
    fn test_config(kind: Kind) -> Config {
        Config { kind, seconds: 2, target_passes: 1, workers: 1, mib: 1, disk_write_limit_mib: 1, ..Config::default() }
    }
    fn wait_until(mut done: impl FnMut() -> bool, timeout: Duration) {
        let until = Instant::now() + timeout;
        while !done() && Instant::now() < until {
            thread::sleep(Duration::from_millis(10));
        }
    }
    #[test]
    fn disk_writes_verifies_and_cleans_up_without_touching_existing_files() {
        let dir =
            std::env::temp_dir().join(format!("monitor-hub-test-{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let sentinel = dir.join("keep.txt");
        fs::write(&sentinel, b"keep").unwrap();
        let mut config = test_config(Kind::Disk);
        config.directory = dir.clone();
        let result = disk_with_cap(&config, &AtomicBool::new(false), Some(Instant::now() + Duration::from_secs(10)), 1, &dummy_live()).unwrap();
        assert!(result.detail.starts_with("1 verified passes"), "{result:?}");
        assert_eq!(fs::read(&sentinel).unwrap(), b"keep");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn memory_completes_a_pattern_pass() {
        let result = memory(&test_config(Kind::Memory), &AtomicBool::new(false), Some(Instant::now() + Duration::from_secs(2)), &dummy_live()).unwrap();
        assert!(!result.detail.starts_with("0 "), "{result:?}");
    }
    #[test]
    fn memory_custom_sequence_completes_passes() {
        let mut cfg = test_config(Kind::Memory);
        cfg.run_mode = RunMode::Passes;
        cfg.target_passes = 2;
        cfg.mib = 1;
        cfg.mem_patterns = vec![MemPattern::WalkingOne, MemPattern::AddressWords];
        let result = memory(&cfg, &AtomicBool::new(false), None, &dummy_live()).unwrap();
        assert_eq!(result.verified, 2, "{result:?}");
        assert_eq!(result.error_count, 0, "{result:?}");
        assert!(result.detail.contains("custom sequence"), "{}", result.detail);
    }
    #[test]
    fn custom_combination_runs_cpu_and_memory_together() {
        let mut cfg = test_config(Kind::Custom);
        cfg.combined_cpu = true;
        cfg.combined_memory = true;
        let result = custom(&cfg, None, &AtomicBool::new(false), Some(Instant::now() + Duration::from_secs(2)), &dummy_live()).unwrap();
        assert!(result.verified > 0, "{result:?}");
        assert_eq!(result.error_count, 0, "{result:?}");
        assert!(result.detail.contains("CPU:") && result.detail.contains("Memory:"), "{}", result.detail);
        let mut single = test_config(Kind::Custom);
        single.combined_cpu = true;
        assert!(matches!(custom(&single, None, &AtomicBool::new(false), None, &dummy_live()), Err(TestError::Failed(m)) if m.contains("at least two")));
    }
    #[test]
    fn memory_pass_count_mode_stops_after_exact_passes() {
        let mut cfg = test_config(Kind::Memory);
        cfg.run_mode = RunMode::Passes;
        cfg.target_passes = 2;
        cfg.mib = 1;
        let result = memory(&cfg, &AtomicBool::new(false), None, &dummy_live()).unwrap();
        assert_eq!(result.verified, 2);
    }
    #[test]
    fn block_fill_and_mismatch_agree_for_every_pattern() {
        for pattern in MemPattern::ALL {
            for block_index in [0usize, 1, 3] {
                let mut block = vec![0u8; 1024 * 1024];
                pattern.fill_block(block_index, &mut block);
                assert_eq!(pattern.mismatch_block(block_index, &block), None, "{pattern:?} clean block {block_index} flagged");
                block[12345] ^= 0xFF;
                let hit = pattern.mismatch_block(block_index, &block).expect("corruption missed");
                assert_eq!(hit.0, block_index * 1024 * 1024 + 12345, "{pattern:?}");
                assert_ne!(hit.1, hit.2);
            }
        }
        assert!(DatasetSize::Small.linpack_n() < DatasetSize::Medium.linpack_n());
        assert!(DatasetSize::Medium.linpack_n() < DatasetSize::Large.linpack_n());
        assert!(DatasetSize::Small.blend_elems() < DatasetSize::Medium.blend_elems());
    }
    #[test]
    fn vram_and_power_without_adapter_are_unavailable() {
        let deadline = Some(Instant::now() + Duration::from_secs(1));
        for result in [
            gpu(&test_config(Kind::Vram), None, &AtomicBool::new(false), deadline, &dummy_live()),
            power(&test_config(Kind::Power), None, &AtomicBool::new(false), deadline, &dummy_live()),
        ] {
            assert!(matches!(result, Err(TestError::Unavailable(_))));
        }
        // Full sweep without an adapter that reports dedicated VRAM is also
        // unavailable, and the size cap now accepts multi-GiB sweeps.
        let mut full = test_config(Kind::Vram);
        full.vram_full = true;
        full.mib = 4096;
        assert!(matches!(gpu(&full, None, &AtomicBool::new(false), deadline, &dummy_live()), Err(TestError::Unavailable(_))));
        assert!(full.pass_target_units().is_none());
        let mut delayed = test_config(Kind::Cpu);
        delayed.delay_start_secs = MAX_DELAY_START_SECS + 1;
        let state = Arc::new(Mutex::new(State::default()));
        assert!(start(delayed, state.clone(), Arc::new(AtomicBool::new(false)), None, ReportContext::default()).is_err());
    }
    #[test]
    fn power_runs_cpu_and_gpu_together_when_adapter_exists() {
        let Some(adapter) = crate::telemetry::discover_adapters().into_iter().find(|a| !a.software) else {
            return; // CI runners without a GPU.
        };
        let mut cfg = test_config(Kind::Power);
        cfg.cpu_workload = CpuWorkload::Linpack;
        cfg.dataset = DatasetSize::Small;
        cfg.gpu_intensity = GpuIntensity::Light;
        cfg.seconds = 2;
        let result = power(&cfg, Some(&adapter.handle), &AtomicBool::new(false), Some(Instant::now() + Duration::from_secs(3)), &dummy_live());
        match result {
            Ok(outcome) => {
                assert!(outcome.verified > 0, "{}", outcome.detail);
                assert_eq!(outcome.error_count, 0, "{}", outcome.detail);
            }
            Err(TestError::Unavailable(reason)) => assert!(!reason.is_empty()),
            Err(TestError::Failed(reason)) => panic!("power check failed: {reason}"),
        }
    }
    #[test]
    fn delayed_start_can_be_cancelled_before_any_load() {
        let state = Arc::new(Mutex::new(State::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let mut cfg = test_config(Kind::Cpu);
        cfg.delay_start_secs = 3600;
        start(cfg, state.clone(), stop.clone(), None, ReportContext::default()).unwrap();
        state.lock().unwrap().request_user_stop(&stop);
        wait_until(|| !state.lock().unwrap().running, Duration::from_secs(10));
        let guard = state.lock().unwrap();
        assert!(!guard.running);
        assert_eq!(guard.results[0].status, Status::Stopped);
        assert_eq!(guard.results[0].verified_units, Some(0));
    }
    #[test]
    fn cpu_supports_fma_and_blend_workloads_and_continuous_cancel() {
        for workload in CpuWorkload::ALL {
            let mut cfg = test_config(Kind::Cpu);
            cfg.cpu_workload = workload;
            cfg.workers = 2;
            // Generous window: in debug builds under full-suite parallel load
            // a single round (esp. Linpack/AVX2) can take a large fraction of
            // a short deadline before the first verified unit is published.
            let result = cpu(&cfg, &AtomicBool::new(false), Some(Instant::now() + Duration::from_secs(1)), &dummy_live()).unwrap();
            assert!(result.verified > 0, "{workload:?} verified 0 rounds");
            assert_eq!(result.error_count, 0, "{workload:?} reported mismatches");
        }
        // Continuous mode runs until cancelled.
        let state = Arc::new(Mutex::new(State::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let mut cfg = test_config(Kind::Cpu);
        cfg.run_mode = RunMode::Continuous;
        cfg.workers = 2;
        start(cfg, state.clone(), stop.clone(), None, ReportContext::default()).unwrap();
        wait_until(|| state.lock().unwrap().live.units > 0, Duration::from_secs(5));
        stop.store(true, Ordering::Relaxed);
        wait_until(|| !state.lock().unwrap().running, Duration::from_secs(10));
        let guard = state.lock().unwrap();
        assert!(!guard.running);
        assert_eq!(guard.results[0].status, Status::Stopped);
        assert!(guard.results[0].verified_units.unwrap_or(0) > 0);
    }
    #[test]
    fn cancelled_disk_test_does_not_write() {
        let result = disk_with_cap(&test_config(Kind::Disk), &AtomicBool::new(true), Some(Instant::now() + Duration::from_secs(1)), 1, &dummy_live()).unwrap();
        assert!(result.detail.contains("0 MiB written"));
    }
    #[test]
    fn status_reflects_verified_work_and_unavailable_devices() {
        for (result, expected) in [
            (classify(Ok(Outcome::new(0, "nothing".into())), false), Status::Inconclusive),
            (classify(Ok(Outcome::new(1, "ok".into())), false), Status::Completed),
            (classify(Ok(Outcome::new(1, "ok".into())), true), Status::Stopped),
            (classify(Err(TestError::Unavailable("no device".into())), false), Status::Unavailable),
            (classify(Err(TestError::Failed("error".into())), true), Status::Failed),
        ] {
            assert_eq!(result.0, expected);
        }
        let gpu_result = gpu(&test_config(Kind::Gpu), None, &AtomicBool::new(false), Some(Instant::now() + Duration::from_secs(1)), &dummy_live());
        assert!(matches!(gpu_result, Err(TestError::Unavailable(_))));
    }

    #[test]
    fn mismatch_evidence_survives_cancellation_and_report_classification() {
        let evidence = ErrorDetail::new("offset 7", "0x55", "0x54");
        let (status, result) = classify(Ok(Outcome { verified: 3, detail: "Readback mismatch".into(), errors: vec![evidence.clone()], error_count: 1 }), true);
        assert_eq!(status, Status::Failed);
        assert_eq!(result.verified, 3);
        assert_eq!(result.error_count, 1);
        assert_eq!(result.errors, vec![evidence]);
    }

    #[test]
    fn disk_pass_count_must_fit_the_write_cap() {
        let mut config = test_config(Kind::Disk);
        config.run_mode = RunMode::Passes;
        config.target_passes = 2;
        config.mib = 1;
        config.disk_write_limit_mib = 1;
        let state = Arc::new(Mutex::new(State::default()));
        let error = start(config, Arc::clone(&state), Arc::new(AtomicBool::new(false)), None, ReportContext::default()).unwrap_err();
        assert!(error.contains("at least 2 MiB"));
        assert!(!state.lock().unwrap().running);
    }
    #[test]
    fn stop_cause_survives_worker_and_report_without_relabeling() {
        for (cause, label, json_cause) in [
            (Some(StopCause::Thermal), "STOPPED AUTOMATICALLY (THERMAL LIMIT)", Some("thermal")),
            (Some(StopCause::User), "STOPPED BY USER", Some("user")),
            (Some(StopCause::WindowClose), "STOPPED ON WINDOW CLOSE", Some("window_close")),
            (None, "STOPPED (CAUSE NOT RECORDED)", None),
        ] {
            let state = Arc::new(Mutex::new(State::default()));
            let cancel = Arc::new(AtomicBool::new(false));
            let (finish, worker) = std::sync::mpsc::channel();
            start_with(test_config(Kind::Gpu), Arc::clone(&state), Arc::clone(&cancel), ReportContext::default(), None, move |_, _, _, _| {
                worker.recv_timeout(Duration::from_secs(2)).map_err(|_| TestError::Failed("mock worker wait timed out".into()))?;
                Ok(Outcome::new(0, "Fixture finished.".into()))
            })
            .unwrap();
            {
                let mut run = state.lock().unwrap();
                match cause {
                    Some(StopCause::Thermal) => {
                        run.request_thermal_stop(&cancel, "Simulated thermal threshold.".into());
                    }
                    Some(StopCause::User) => run.request_user_stop(&cancel),
                    Some(StopCause::WindowClose) => run.request_window_close_stop(&cancel),
                    None => cancel.store(true, Ordering::Relaxed),
                }
                run.request_window_close_stop(&cancel);
            }
            finish.send(()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                {
                    let run = state.lock().unwrap();
                    if let Some(result) = run.results.last() {
                        assert_eq!(result.status, Status::Stopped);
                        assert_eq!(result.stop_cause, cause);
                        assert_eq!(result.detail.contains("Simulated thermal threshold."), cause == Some(StopCause::Thermal));
                        let report = crate::report::render_certificate(result, None);
                        assert!(report.contains(&format!("Result:      {label}")));
                        let value = serde_json::to_value(result).unwrap();
                        assert_eq!(value.get("stop_cause").and_then(serde_json::Value::as_str), json_cause);
                        break;
                    }
                }
                assert!(Instant::now() < deadline, "mock worker did not complete");
                thread::sleep(Duration::from_millis(5));
            }
        }
    }

    #[test]
    fn worker_cancellation_and_restart_clear_running_state() {
        let state = Arc::new(Mutex::new(State::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let mut config = test_config(Kind::Cpu);
        config.seconds = 1;
        start(config.clone(), state.clone(), stop.clone(), None, ReportContext::default()).unwrap();
        assert!(start(config.clone(), state.clone(), stop.clone(), None, ReportContext::default()).is_err());
        stop.store(true, Ordering::Relaxed);
        wait_until(|| !state.lock().unwrap().running, Duration::from_secs(15));
        assert!(!state.lock().unwrap().running);
        assert_eq!(state.lock().unwrap().results[0].status, Status::Stopped);
        start(config, state.clone(), stop.clone(), None, ReportContext::default()).unwrap();
        wait_until(|| !state.lock().unwrap().running, Duration::from_secs(15));
        let state = state.lock().unwrap();
        assert!(!state.running);
        assert_eq!(state.results.len(), 2);
        assert_eq!(state.results[1].status, Status::Completed);
        assert!(state.results[1].verified_units.unwrap_or(0) > 0);
    }
    #[test]
    fn disk_invalid_directory_is_an_error() {
        let mut c = test_config(Kind::Disk);
        c.directory = std::env::temp_dir().join(format!(
            "monitor-hub-missing-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        assert!(matches!(disk(&c, &AtomicBool::new(false), Some(Instant::now() + Duration::from_secs(1)), &dummy_live(),), Err(TestError::Failed(_))));
    }
    #[test]
    fn patterns_are_deterministic_and_distinct() {
        use std::collections::HashSet;
        fn assert_deterministic(label: &str, byte: impl Fn(usize) -> u8) {
            let first: Vec<u8> = (0..4096).map(&byte).collect();
            let second: Vec<u8> = (0..4096).map(byte).collect();
            assert_eq!(first, second, "{label} must be deterministic");
        }
        for pattern in MemPattern::ALL {
            assert_deterministic(pattern.label(), |i| pattern.byte(i));
        }
        for pattern in DiskPattern::ALL {
            assert_deterministic(pattern.label(), |i| pattern.byte(i));
        }
        let bits: HashSet<u8> = (0..8).map(|i| MemPattern::WalkingZero.byte(i)).collect();
        assert_eq!(bits.len(), 8);
        let randoms: HashSet<u8> = (0..256).map(|i| MemPattern::PseudoRandom.byte(i)).collect();
        assert!(randoms.len() > 32);
        let (lw, ls) = GpuIntensity::Light.params();
        let (sw, ss) = GpuIntensity::Standard.params();
        let (hw, hs) = GpuIntensity::Heavy.params();
        let (ew, es) = GpuIntensity::Extreme.params();
        assert!(lw < sw && sw < hw && hw < ew);
        assert!(ls < ss && ss < hs && hs < es);
        assert_eq!(GpuIntensity::Adaptive.params(), GpuIntensity::Standard.params());
        assert!(GpuIntensity::Adaptive.is_adaptive() && !GpuIntensity::Standard.is_adaptive());
        assert!(GpuIntensity::Render3d.is_render() && !GpuIntensity::Adaptive.is_render());
    }
    #[test]
    fn pinned_cpu_workers_complete_and_serialize() {
        let mut cfg = test_config(Kind::Cpu);
        cfg.workers = 2;
        cfg.pin_workers = true;
        let result = cpu(&cfg, &AtomicBool::new(false), Some(Instant::now() + Duration::from_secs(2)), &dummy_live()).unwrap();
        assert!(result.verified > 0, "pinned workers verified 0 rounds");
        assert_eq!(result.error_count, 0);
        assert!(serde_json::to_string(&cfg).unwrap().contains("\"pin_workers\":true"));
    }
    #[test]
    fn clock_schedule_helpers_compute_next_occurrence() {
        assert_eq!(parse_clock("09:30"), Some((9, 30)));
        assert_eq!(parse_clock(" 23:59 "), Some((23, 59)));
        assert_eq!(parse_clock("24:00"), None);
        assert_eq!(parse_clock("12:60"), None);
        assert_eq!(parse_clock("noon"), None);
        assert_eq!(seconds_until_clock(9 * 3600, 9, 30), Some(1800));
        assert_eq!(seconds_until_clock(9 * 3600, 9, 0), Some(0));
        assert_eq!(seconds_until_clock(23 * 3600, 1, 0), Some(7200));
        assert_eq!(seconds_until_clock(0, 24, 0), None);
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 1, 1), 10957);
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(days_from_civil(2024, 2, 29)), (2024, 2, 29));
        assert_eq!(parse_schedule_datetime("2026-12-17 01:00"), Some((2026, 12, 17, 1, 0)));
        assert_eq!(parse_schedule_datetime("2026-02-30 01:00"), None);
        assert_eq!(seconds_until_datetime("2026-12-17 01:00", (2026, 12, 16, 23, 0, 0)), Some(7200));
        assert_eq!(seconds_until_datetime("2026-12-16 22:00", (2026, 12, 16, 23, 0, 0)), None);
        assert_eq!(seconds_until_datetime("2027-01-01 00:00", (2026, 12, 16, 23, 0, 0)), None);
    }
    #[test]
    fn small_fill_matches_byte_prefix_for_every_pattern() {
        for pattern in MemPattern::ALL {
            let mut dst = vec![0u8; 5];
            pattern.fill_block(2, &mut dst);
            for (j, byte) in dst.iter().enumerate() {
                assert_eq!(*byte, pattern.byte(2 * 1024 * 1024 + j), "{pattern:?} byte {j}");
            }
        }
    }
    #[test]
    fn custom_single_subsystem_is_rejected_before_launch() {
        let mut cfg = test_config(Kind::Custom);
        cfg.combined_cpu = true;
        let state = Arc::new(Mutex::new(State::default()));
        assert!(start(cfg, state.clone(), Arc::new(AtomicBool::new(false)), None, ReportContext::default()).is_err());
        assert!(!state.lock().unwrap().running);
    }
    #[test]
    fn pin_current_thread_tolerates_edge_arguments() {
        pin_current_thread(0, 0);
        pin_current_thread(999, 4);
        pin_current_thread(usize::MAX, 64);
    }
    #[test]
    fn multi_gpu_outcomes_merge_units_and_keep_first_mismatch() {
        use crate::gpu_backend::{ComputeError, ComputeOutcome};
        let ok = |verified, detail: &str| Ok(ComputeOutcome { verified, detail: detail.to_owned(), mismatch: None, error_count: 0 });
        let merged = merge_compute_outcomes(vec![ok(10, "gpu A"), ok(5, "gpu B")]).unwrap();
        assert_eq!(merged.verified, 15);
        assert_eq!(merged.error_count, 0);
        assert!(merged.detail.contains("gpu A") && merged.detail.contains("gpu B"));
        let bad = Ok(ComputeOutcome { verified: 3, detail: "gpu C".into(), mismatch: Some((7, 42, 43)), error_count: 2 });
        let merged = merge_compute_outcomes(vec![bad, ok(1, "gpu D"), Err(ComputeError::Unavailable("no device".into()))]).unwrap();
        assert_eq!(merged.verified, 4);
        assert_eq!(merged.mismatch, Some((7, 42, 43)));
        assert_eq!(merged.error_count, 3);
        assert!(merged.detail.contains("1 adapter(s) failed"));
        assert!(matches!(merge_compute_outcomes(vec![Err(ComputeError::Unavailable("x".into()))]), Err(ComputeError::Unavailable(_))));
    }
    #[test]
    fn memory_all_patterns_complete_a_pass() {
        for pattern in MemPattern::ALL {
            let mut config = test_config(Kind::Memory);
            config.mem_pattern = pattern;
            config.run_mode = RunMode::Passes;
            config.target_passes = 1;
            let result = memory(&config, &AtomicBool::new(false), None, &dummy_live()).unwrap_or_else(|e| panic!("{} failed: {e:?}", pattern.label()));
            assert_eq!(result.verified, 1, "{result:?}");
            assert_eq!(result.error_count, 0, "{result:?}");
            assert!(result.detail.contains(pattern.label()));
        }
    }
    #[test]
    fn note_error_caps_stored_details_but_counts_all() {
        let mut errors = Vec::new();
        let mut count = 0u64;
        for i in 0..20 {
            note_error(&mut errors, &mut count, ErrorDetail::new(format!("offset {i}"), "0x55", "0xaa"));
        }
        assert_eq!(count, 20);
        assert_eq!(errors.len(), MAX_STORED_ERRORS);
        assert_eq!(errors[0].location, "offset 0");
        assert_eq!(errors[7].location, "offset 7");
    }
    #[test]
    fn live_progress_is_published() {
        let live = Arc::new(Mutex::new(State::default()));
        let mut config = test_config(Kind::Disk);
        config.mib = 1;
        config.directory = std::env::temp_dir();
        let result = disk_with_cap(&config, &AtomicBool::new(false), Some(Instant::now() + Duration::from_secs(10)), 1, &live).unwrap();
        let guard = live.lock().unwrap();
        assert_eq!(guard.live.units, 1);
        assert_eq!(guard.live.errors, 0);
        assert!(!guard.live.phase.is_empty());
        assert!(result.error_count == 0);
    }
    #[test]
    fn combined_runs_cpu_and_memory_with_merged_progress() {
        let live = Arc::new(Mutex::new(State::default()));
        let mut config = test_config(Kind::Combined);
        config.workers = 2;
        config.mib = 1;
        let result = combined(&config, &AtomicBool::new(false), Some(Instant::now() + Duration::from_millis(400)), &live).unwrap();
        assert!(result.detail.contains("CPU:"), "{result:?}");
        assert!(result.detail.contains("Memory:"), "{result:?}");
        assert!(result.verified > 0, "{result:?}");
        assert_eq!(result.error_count, 0);
        let guard = live.lock().unwrap();
        assert_eq!(guard.live.units, result.verified);
        assert_eq!(guard.live.phase, "CPU + memory");
    }
    #[test]
    fn combined_stops_when_cancelled() {
        let cancel = Arc::new(AtomicBool::new(false));
        cancel.store(true, Ordering::Relaxed);
        let result = combined(&test_config(Kind::Combined), &cancel, Some(Instant::now() + Duration::from_secs(1)), &dummy_live()).unwrap();
        assert!(result.verified < 1000, "{result:?}");
    }
    #[test]
    fn vector_fma_matches_scalar_body_on_this_cpu() {
        // Whichever path runtime detection picks here (AVX-512, AVX2 or
        // scalar), the folded checksum must equal the scalar body's. The
        // detected features are printed so CI logs show which path ran.
        #[cfg(target_arch = "x86_64")]
        println!(
            "vector_fma path probe: avx512f={} avx2={} fma={}",
            is_x86_feature_detected!("avx512f"),
            is_x86_feature_detected!("avx2"),
            is_x86_feature_detected!("fma")
        );
        let expected = vector_fma_body!();
        assert_eq!(vector_fma_calculation(), expected);
    }
    #[test]
    fn deterministic_cpu() {
        // Independent closed form per 32-bit lane: x_n = seed*M^n + C*(M^(n-1)+...+1).
        let (mut base_pow, mut base_sum) = (1_664_525u32, 1u32);
        let (mut accum_pow, mut accum_sum) = (1u32, 0u32);
        let mut count = 3_125u32;
        while count > 0 {
            if count & 1 != 0 {
                accum_sum = accum_sum.wrapping_add(accum_pow.wrapping_mul(base_sum));
                accum_pow = accum_pow.wrapping_mul(base_pow);
            }
            base_sum = base_sum.wrapping_mul(1u32.wrapping_add(base_pow));
            base_pow = base_pow.wrapping_mul(base_pow);
            count >>= 1;
        }
        let series = 1_013_904_223u32.wrapping_mul(accum_sum);
        let mut independent = 0u64;
        for (i, seed) in lane_seeds(0).into_iter().enumerate() {
            let value = seed.wrapping_mul(accum_pow).wrapping_add(series);
            independent = independent.wrapping_mul(6364136223846793005).wrapping_add(u64::from(value) ^ (i as u64));
        }
        assert_eq!(independent, CPU_EXPECTED);
        assert!(cpu_result_is_correct(calculation(0)));
        assert!(!cpu_result_is_correct(calculation(0) ^ 1));
    }
    #[test]
    fn disk_owns_and_removes_file() {
        let d = std::env::temp_dir();
        let (scratch, mut file) = scratch(&d).unwrap();
        let p = scratch.0.clone();
        file.write_all(b"test").unwrap();
        assert!(p.exists());
        drop(file);
        drop(scratch);
        assert!(!p.exists());
    }
    #[test]
    fn rejects_out_of_bounds_before_launch() {
        let s = Arc::new(Mutex::new(State::default()));
        let c = Config { kind: Kind::Disk, seconds: 1, mib: MAX_DISK_FILE_MIB + 1, disk_write_limit_mib: 1, ..Config::default() };
        assert!(start(c, s.clone(), Arc::new(AtomicBool::new(false)), None, ReportContext::default()).is_err());
        assert!(!s.lock().unwrap().running);
    }
    #[test]
    fn safe_memory_limit_preserves_os_headroom() {
        // 16 GiB available -> 75% is 12 GiB, minus 512 MiB reserve -> 12288 MiB
        let sixteen_gib = 16 * 1024 * 1024 * 1024u64;
        assert_eq!(safe_max_memory_mib(sixteen_gib), 12_288);
        // Low memory -> clamped to at least 1 MiB
        assert_eq!(safe_max_memory_mib(128 * 1024 * 1024), 1);
        for (seconds, expected) in [(15, "15s"), (1800, "30m"), (3600, "1h"), (5400, "1h 30m"), (86400, "24h")] {
            assert_eq!(format_duration(seconds), expected);
        }
    }
}

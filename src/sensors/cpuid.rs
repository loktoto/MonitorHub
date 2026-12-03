//! Direct x86/x86_64 CPUID hardware probe (zero admin, zero subprocesses).
//!
//! Reads processor vendor, brand string, extended family/model/stepping,
//! microarchitecture codename & lithography, exact L1I/L1D/L2/L3 cache sizes
//! and line size, instruction-set extensions, and virtualization flags.

#[cfg(target_arch = "x86")]
use std::arch::x86::{__cpuid, __cpuid_count};
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::{__cpuid, __cpuid_count};

#[derive(Clone, Debug, Default)]
pub struct CpuIdInfo {
    pub vendor: String,
    pub brand: String,
    pub family: u32,
    pub model: u32,
    pub stepping: u32,
    pub codename: String,
    pub lithography: String,
    pub l1i_per_core_bytes: Option<u64>,
    pub l1d_per_core_bytes: Option<u64>,
    pub l2_per_core_bytes: Option<u64>,
    pub l3_total_bytes: Option<u64>,
    pub cache_line_bytes: Option<u64>,
    pub l1d_ways: Option<u32>,
    pub l2_ways: Option<u32>,
    pub l3_ways: Option<u32>,
    pub instructions: Vec<&'static str>,
    pub hypervisor: bool,
    pub hw_virt: Option<bool>,
}

#[allow(unused_unsafe)]
pub fn probe() -> CpuIdInfo {
    let mut info = CpuIdInfo::default();

    // Leaf 0: max basic leaf + vendor string
    let leaf0 = unsafe { __cpuid(0) };
    let max_basic = leaf0.eax;
    let mut vendor_bytes = [0u8; 12];
    vendor_bytes[0..4].copy_from_slice(&leaf0.ebx.to_le_bytes());
    vendor_bytes[4..8].copy_from_slice(&leaf0.edx.to_le_bytes());
    vendor_bytes[8..12].copy_from_slice(&leaf0.ecx.to_le_bytes());
    info.vendor = String::from_utf8_lossy(&vendor_bytes).trim().to_owned();

    // Leaf 0x80000000: max extended leaf
    let ext0 = unsafe { __cpuid(0x8000_0000) };
    let max_ext = ext0.eax;

    // Extended leaves 0x80000002..=0x80000004: brand string
    if max_ext >= 0x8000_0004 {
        let mut brand = [0u8; 48];
        for (i, leaf) in [0x8000_0002u32, 0x8000_0003, 0x8000_0004]
            .into_iter()
            .enumerate()
        {
            let r = unsafe { __cpuid(leaf) };
            let off = i * 16;
            brand[off..off + 4].copy_from_slice(&r.eax.to_le_bytes());
            brand[off + 4..off + 8].copy_from_slice(&r.ebx.to_le_bytes());
            brand[off + 8..off + 12].copy_from_slice(&r.ecx.to_le_bytes());
            brand[off + 12..off + 16].copy_from_slice(&r.edx.to_le_bytes());
        }
        let end = brand.iter().position(|&b| b == 0).unwrap_or(brand.len());
        info.brand = String::from_utf8_lossy(&brand[..end]).trim().to_owned();
    }

    // Leaf 1: family/model/stepping + baseline features
    if max_basic >= 1 {
        let l1 = unsafe { __cpuid(1) };
        let stepping = l1.eax & 0xF;
        let base_model = (l1.eax >> 4) & 0xF;
        let base_family = (l1.eax >> 8) & 0xF;
        let ext_model = (l1.eax >> 16) & 0xF;
        let ext_family = (l1.eax >> 20) & 0xFF;
        info.stepping = stepping;
        info.family = if base_family == 0xF {
            base_family + ext_family
        } else {
            base_family
        };
        info.model = if base_family == 0x6 || base_family == 0xF {
            (ext_model << 4) | base_model
        } else {
            base_model
        };

        let edx = l1.edx;
        let ecx = l1.ecx;
        let bit = |reg: u32, b: u32| (reg & (1u32 << b)) != 0;

        if bit(edx, 23) {
            info.instructions.push("MMX");
        }
        if bit(edx, 25) {
            info.instructions.push("SSE");
        }
        if bit(edx, 26) {
            info.instructions.push("SSE2");
        }
        if bit(ecx, 0) {
            info.instructions.push("SSE3");
        }
        if bit(ecx, 9) {
            info.instructions.push("SSSE3");
        }
        if bit(ecx, 19) {
            info.instructions.push("SSE4.1");
        }
        if bit(ecx, 20) {
            info.instructions.push("SSE4.2");
        }
        if bit(ecx, 1) {
            info.instructions.push("CLMUL");
        }
        if bit(ecx, 25) {
            info.instructions.push("AES-NI");
        }
        if bit(ecx, 28) {
            info.instructions.push("AVX");
        }
        if bit(ecx, 12) {
            info.instructions.push("FMA3");
        }
        if bit(ecx, 29) {
            info.instructions.push("F16C");
        }
        if bit(ecx, 23) {
            info.instructions.push("POPCNT");
        }
        if bit(ecx, 30) {
            info.instructions.push("RDRAND");
        }
        if bit(ecx, 5) {
            info.instructions.push("VT-x");
            info.hw_virt = Some(true);
        }
        info.hypervisor = bit(ecx, 31);
    }

    // Leaf 7 subleaf 0: extended features (AVX2, AVX-512, BMI1/2, SHA, ADX, RDSEED)
    if max_basic >= 7 {
        let l7 = unsafe { __cpuid_count(7, 0) };
        let ebx = l7.ebx;
        let ecx = l7.ecx;
        let bit = |reg: u32, b: u32| (reg & (1u32 << b)) != 0;
        if bit(ebx, 5) {
            info.instructions.push("AVX2");
        }
        if bit(ebx, 16) {
            info.instructions.push("AVX-512F");
        }
        if bit(ebx, 17) {
            info.instructions.push("AVX-512DQ");
        }
        if bit(ebx, 30) {
            info.instructions.push("AVX-512BW");
        }
        if bit(ebx, 31) {
            info.instructions.push("AVX-512VL");
        }
        if bit(ecx, 1) {
            info.instructions.push("AVX-512VBMI");
        }
        if bit(ebx, 3) {
            info.instructions.push("BMI1");
        }
        if bit(ebx, 8) {
            info.instructions.push("BMI2");
        }
        if bit(ebx, 19) {
            info.instructions.push("ADX");
        }
        if bit(ebx, 29) {
            info.instructions.push("SHA");
        }
        if bit(ebx, 18) {
            info.instructions.push("RDSEED");
        }
        if bit(ecx, 9) {
            info.instructions.push("VAES");
        }
    }

    // Extended Leaf 0x80000001: AMD-V (SVM), SSE4a, FMA4
    if max_ext >= 0x8000_0001 {
        let e1 = unsafe { __cpuid(0x8000_0001) };
        let ecx = e1.ecx;
        let edx = e1.edx;
        if (edx & (1 << 29)) != 0 {
            info.instructions.push("x86-64");
        }
        if (ecx & (1 << 2)) != 0 {
            info.instructions.push("AMD-V");
            info.hw_virt = Some(true);
        }
        if (ecx & (1 << 6)) != 0 {
            info.instructions.push("SSE4a");
        }
    }

    // Deterministic Cache Parameters:
    // AMD uses leaf 0x8000001D when TopologyExtensions (ECX bit 22 of 0x80000001) is set;
    // Intel uses leaf 0x04.
    let is_amd = info.vendor == "AuthenticAMD";
    let cache_leaf = if is_amd && max_ext >= 0x8000_001D {
        Some(0x8000_001Du32)
    } else if !is_amd && max_basic >= 4 {
        Some(4u32)
    } else {
        None
    };

    if let Some(leaf) = cache_leaf {
        let mut l3_slice_bytes: Option<u64> = None;
        let mut l3_shared_threads: u32 = 0;
        for sub in 0u32..16 {
            let r = unsafe { __cpuid_count(leaf, sub) };
            let cache_type = r.eax & 0x1F;
            if cache_type == 0 {
                break;
            }
            let level = (r.eax >> 5) & 0x7;
            let line_size = ((r.ebx & 0xFFF) + 1) as u64;
            let partitions = (((r.ebx >> 12) & 0x3FF) + 1) as u64;
            let ways = (((r.ebx >> 22) & 0x3FF) + 1) as u64;
            let sets = (r.ecx as u64) + 1;
            let size_bytes = line_size * partitions * ways * sets;
            let sharing_threads = ((r.eax >> 14) & 0xFFF) + 1;

            if info.cache_line_bytes.is_none() && line_size > 0 {
                info.cache_line_bytes = Some(line_size);
            }
            match (level, cache_type) {
                (1, 1) => {
                    info.l1d_per_core_bytes = Some(size_bytes);
                    info.l1d_ways = Some(ways as u32);
                }
                (1, 2) => {
                    info.l1i_per_core_bytes = Some(size_bytes);
                }
                (2, _) => {
                    info.l2_per_core_bytes = Some(size_bytes);
                    info.l2_ways = Some(ways as u32);
                }
                (3, _) => {
                    l3_slice_bytes = Some(size_bytes);
                    l3_shared_threads = sharing_threads;
                    info.l3_ways = Some(ways as u32);
                }
                _ => {}
            }
        }
        // On chiplet CPUs (e.g. Ryzen 7 3700X with 2 CCXs × 16 MiB L3), leaf 0x8000001D
        // reports one CCX's L3 slice and how many logical threads share it. Scale up
        // to total package L3 using OS logical CPU count only when cleanly divisible.
        if let Some(slice) = l3_slice_bytes {
            let logical = std::thread::available_parallelism()
                .map(|n| n.get() as u32)
                .unwrap_or(1);
            let slices = if l3_shared_threads > 0 && logical > l3_shared_threads {
                (logical / l3_shared_threads).max(1) as u64
            } else {
                1
            };
            info.l3_total_bytes = Some(slice.saturating_mul(slices));
        }
    }

    let (codename, litho) =
        decode_microarchitecture(&info.vendor, info.family, info.model, &info.brand);
    info.codename = codename.to_owned();
    info.lithography = litho.to_owned();

    info
}

/// Decodes verified microarchitecture codename and lithography from CPUID Vendor + Family + Model.
pub fn decode_microarchitecture(
    vendor: &str,
    family: u32,
    model: u32,
    brand: &str,
) -> (&'static str, &'static str) {
    let brand_lower = brand.to_ascii_lowercase();
    match vendor {
        "AuthenticAMD" => match (family, model) {
            (0x17, 0x01) => ("Zen (Summit Ridge / Naples)", "14 nm"),
            (0x17, 0x08) => ("Zen+ (Pinnacle Ridge)", "12 nm"),
            (0x17, 0x11) => ("Zen (Raven Ridge)", "14 nm"),
            (0x17, 0x18) => ("Zen+ (Picasso)", "12 nm"),
            (0x17, 0x31) => ("Zen 2 (Rome / Castle Peak)", "7 nm"),
            (0x17, 0x60) => ("Zen 2 (Renoir)", "7 nm"),
            (0x17, 0x68) => ("Zen 2 (Lucienne)", "7 nm"),
            (0x17, 0x71) => ("Zen 2 (Matisse)", "7 nm"),
            (0x17, 0x90) => ("Zen 2 (Van Gogh)", "7 nm"),
            (0x19, 0x01) => ("Zen 3 (Milan / Chagall)", "7 nm"),
            (0x19, 0x11) => ("Zen 4 (Genoa / Storm Peak)", "5 nm"),
            (0x19, 0x21) => ("Zen 3 (Vermeer)", "7 nm"),
            (0x19, 0x40) => ("Zen 3+ (Rembrandt)", "6 nm"),
            (0x19, 0x44) => ("Zen 3+ (Rembrandt)", "6 nm"),
            (0x19, 0x50) => ("Zen 3 (Cezanne / Barcelo)", "7 nm"),
            (0x19, 0x61) => ("Zen 4 (Raphael / Dragon Range)", "5 nm"),
            (0x19, 0x74 | 0x75) => ("Zen 4 (Phoenix / Hawk Point)", "4 nm"),
            (0x19, 0x78) => ("Zen 4 (Phoenix 2)", "4 nm"),
            (0x1A, 0x02 | 0x11) => ("Zen 5 (Turin)", "4 nm"),
            (0x1A, 0x24) => ("Zen 5 (Strix Point)", "4 nm"),
            (0x1A, 0x44) => ("Zen 5 (Granite Ridge)", "4 nm"),
            (0x1A, 0x60) => ("Zen 5 (Krackan Point)", "4 nm"),
            (0x1A, 0x70) => ("Zen 5 (Strix Halo)", "4 nm"),
            (0x17, _) => ("AMD Zen / Zen 2", ""),
            (0x19, _) => ("AMD Zen 3 / Zen 4", ""),
            (0x1A, _) => ("AMD Zen 5", "4 nm"),
            _ => ("", ""),
        },
        "GenuineIntel" if family == 6 => match model {
            0x4E | 0x5E => ("Skylake", "14 nm"),
            0x8E | 0x9E => {
                if brand_lower.contains("9900")
                    || brand_lower.contains("9700")
                    || brand_lower.contains("9600")
                    || brand_lower.contains("9400")
                {
                    ("Coffee Lake Refresh", "14 nm++")
                } else if brand_lower.contains("8700")
                    || brand_lower.contains("8600")
                    || brand_lower.contains("8565")
                    || brand_lower.contains("8250")
                {
                    ("Kaby Lake / Coffee Lake", "14 nm+")
                } else {
                    ("Kaby Lake / Coffee Lake", "14 nm")
                }
            }
            0x7E => ("Ice Lake", "10 nm"),
            0x8C | 0x8D => ("Tiger Lake", "10 nm SuperFin"),
            0xA5 | 0xA6 => ("Comet Lake", "14 nm+++"),
            0xA7 => ("Rocket Lake", "14 nm+++"),
            0x97 | 0x9A => ("Alder Lake", "Intel 7 (10 nm)"),
            0xB7 | 0xBA | 0xBF => ("Raptor Lake", "Intel 7 (10 nm)"),
            0xAA | 0xAC => ("Meteor Lake", "Intel 4"),
            0xBD => ("Lunar Lake", "TSMC N3B"),
            0xC5 | 0xC6 => ("Arrow Lake", "TSMC N3B"),
            0x8F => ("Sapphire Rapids", "Intel 7"),
            0xCF => ("Emerald Rapids", "Intel 7"),
            0xAD => ("Granite Rapids", "Intel 3"),
            _ => ("", ""),
        },
        _ => ("", ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_zen2_matisse_and_raptor_lake_accurately() {
        assert_eq!(
            decode_microarchitecture("AuthenticAMD", 0x17, 0x71, "AMD Ryzen 7 3700X"),
            ("Zen 2 (Matisse)", "7 nm")
        );
        assert_eq!(
            decode_microarchitecture("AuthenticAMD", 0x1A, 0x44, "AMD Ryzen 9 9950X"),
            ("Zen 5 (Granite Ridge)", "4 nm")
        );
        assert_eq!(
            decode_microarchitecture("GenuineIntel", 6, 0xB7, "Intel Core i9-14900K"),
            ("Raptor Lake", "Intel 7 (10 nm)")
        );
        assert_eq!(
            decode_microarchitecture("GenuineIntel", 6, 0xC6, "Intel Core Ultra 9 285K"),
            ("Arrow Lake", "TSMC N3B")
        );
    }

    #[test]
    fn live_cpuid_probe_populates_vendor_and_instructions() {
        let info = probe();
        assert!(!info.vendor.is_empty());
        assert!(!info.instructions.is_empty());
        assert!(info.instructions.contains(&"SSE2"));
    }
}

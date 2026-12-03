//! Verified hardware reference tables for Storage (Brand, NAND Flash type
//! SLC/MLC/TLC/QLC, Controller, DRAM Cache, Form Factor), JEDEC Memory
//! Manufacturer IDs, EDID Monitor Vendor Codes, Motherboard Chipsets, and
//! SMBIOS placeholder sanitization.
//!
//! Strict honesty policy: model-derived attributes (such as NAND flash type)
//! are populated only when a drive model matches a verified specification entry;
//! unrecognised drives leave those fields empty so the UI displays "Not reported".

/// Verified storage device hardware specification inferred from model identity.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StorageCatalogMatch {
    pub brand: &'static str,
    pub nand_type: &'static str,
    pub controller: &'static str,
    pub dram_cache: &'static str,
    pub form_factor: &'static str,
}

/// Sanitize bogus SMBIOS / firmware placeholder strings so the UI never displays
/// junk like `"Default string"` or `"To Be Filled By O.E.M."`.
pub fn clean_firmware_string(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let lower = trimmed.to_ascii_lowercase();
    const PLACEHOLDERS: &[&str] = &[
        "default string",
        "to be filled by o.e.m.",
        "to be filled by oem",
        "system product name",
        "system manufacturer",
        "system version",
        "system serial number",
        "base board product name",
        "not specified",
        "not applicable",
        "none",
        "n/a",
        "unknown",
        "undefined",
        "o.e.m.",
        "oem",
        "invalid",
        "chassis serial number",
        "asset-1234567890",
    ];
    if PLACEHOLDERS.contains(&lower.as_str()) {
        return String::new();
    }
    if trimmed
        .chars()
        .all(|c| c == '0' || c == 'F' || c == 'f' || c == '-' || c == ' ')
        && trimmed.len() >= 4
    {
        return String::new();
    }
    trimmed.to_owned()
}

/// Decode JEDEC / SMBIOS memory manufacturer strings (including raw 4-hex JEDEC IDs).
pub fn decode_ram_manufacturer(raw: &str) -> String {
    let clean = clean_firmware_string(raw);
    if clean.is_empty() {
        return String::new();
    }
    let upper = clean.to_ascii_uppercase();
    let hex = upper.trim_start_matches("0X").trim_end_matches('H');
    match hex {
        "029E" | "9E02" => return "Corsair".into(),
        "04CD" | "CD04" => return "G.Skill".into(),
        "80AD" | "AD00" | "AD80" | "00AD" => return "SK Hynix".into(),
        "80CE" | "CE00" | "CE80" | "00CE" => return "Samsung".into(),
        "802C" | "2C00" | "2C80" | "002C" => return "Micron".into(),
        "0198" | "9801" | "7F98" => return "Kingston".into(),
        "04CB" | "CB04" => return "ADATA".into(),
        "059B" | "859B" | "9B05" => return "Crucial (Micron)".into(),
        "04EF" | "EF04" => return "TeamGroup".into(),
        "014F" | "4F01" => return "Transcend".into(),
        "800B" | "0B80" | "030B" => return "Nanya".into(),
        "0707" => return "KLEVV (Essencore)".into(),
        "03DA" => return "Apacer".into(),
        "0502" | "0205" => return "Patriot".into(),
        "06F1" => return "Mushkin".into(),
        "01BA" => return "PNY".into(),
        "06C1" => return "ASint".into(),
        "02FE" | "FE02" => return "Elpida".into(),
        "0420" => return "Smart Modular".into(),
        "0551" => return "Qimonda".into(),
        "0383" => return "Buffalo".into(),
        "0194" => return "Smart".into(),
        "08A1" | "09FE" => return "Lexar".into(),
        "0B15" => return "Gloway / Asgard".into(),
        _ => {}
    }
    // Normalize common vendor spellings while preserving readability
    if upper.contains("A-DATA") || upper == "ADATA" {
        return "ADATA".into();
    }
    if upper.contains("HYNIX") || upper.contains("HYUNDAI") {
        return "SK Hynix".into();
    }
    if upper.contains("MICRON") {
        return "Micron".into();
    }
    if upper.contains("CRUCIAL") {
        return "Crucial".into();
    }
    if upper.contains("SAMSUNG") {
        return "Samsung".into();
    }
    if upper.contains("KINGSTON") {
        return "Kingston".into();
    }
    if upper.contains("CORSAIR") {
        return "Corsair".into();
    }
    if upper.contains("G.SKILL") || upper.contains("GSKILL") {
        return "G.Skill".into();
    }
    if upper.contains("TEAM") {
        return "TeamGroup".into();
    }
    clean
}

/// Decode 3-letter PNP / EDID monitor manufacturer codes to human-readable brand names.
pub fn decode_monitor_manufacturer(code: &str) -> String {
    let trimmed = code.trim();
    match trimmed.to_ascii_uppercase().as_str() {
        "XMI" => "Xiaomi".into(),
        "DEL" => "Dell".into(),
        "SAM" => "Samsung".into(),
        "GSM" | "LGD" => "LG".into(),
        "ACI" | "AUS" | "ASU" => "ASUS".into(),
        "AOC" => "AOC".into(),
        "BNQ" => "BenQ".into(),
        "MSI" => "MSI".into(),
        "GBT" => "Gigabyte".into(),
        "ACR" => "Acer".into(),
        "HPN" | "HWP" | "HPQ" => "HP".into(),
        "LEN" | "LNV" => "Lenovo".into(),
        "PHL" => "Philips".into(),
        "VSC" => "ViewSonic".into(),
        "APP" => "Apple".into(),
        "SNY" => "Sony".into(),
        "ENC" => "EIZO".into(),
        "NEC" => "NEC".into(),
        "IVM" => "iiyama".into(),
        "KTC" => "KTC".into(),
        "HKC" => "HKC".into(),
        "SHP" => "Sharp".into(),
        "AUO" => "AU Optronics".into(),
        "BOE" => "BOE".into(),
        "CMN" | "CMO" => "Innolux".into(),
        "SEC" => "Samsung Display".into(),
        "RZR" => "Razer".into(),
        "COR" => "Corsair".into(),
        "HUA" | "HWE" => "Huawei".into(),
        _ => trimmed.to_owned(),
    }
}

/// Infer motherboard chipset from board product model when SMBIOS omits a chipset field.
pub fn infer_chipset(board_model: &str) -> String {
    let upper = board_model.to_ascii_uppercase();
    const CHIPSETS: &[(&str, &str)] = &[
        // AMD AM5
        ("X870E", "AMD X870E"),
        ("X870", "AMD X870"),
        ("B850", "AMD B850"),
        ("B840", "AMD B840"),
        ("X670E", "AMD X670E"),
        ("X670", "AMD X670"),
        ("B650E", "AMD B650E"),
        ("B650", "AMD B650"),
        ("A620", "AMD A620"),
        // AMD AM4
        ("X570S", "AMD X570S"),
        ("X570", "AMD X570"),
        ("B550", "AMD B550"),
        ("A520", "AMD A520"),
        ("X470", "AMD X470"),
        ("B450", "AMD B450"),
        ("X370", "AMD X370"),
        ("B350", "AMD B350"),
        ("A320", "AMD A320"),
        // AMD HEDT
        ("TRX50", "AMD TRX50"),
        ("WRX90", "AMD WRX90"),
        ("TRX40", "AMD TRX40"),
        ("WRX80", "AMD WRX80"),
        ("X399", "AMD X399"),
        // Intel 800 / 700 / 600 / 500 / 400 / 300
        ("Z890", "Intel Z890"),
        ("B860", "Intel B860"),
        ("H810", "Intel H810"),
        ("Z790", "Intel Z790"),
        ("B760", "Intel B760"),
        ("H770", "Intel H770"),
        ("Z690", "Intel Z690"),
        ("B660", "Intel B660"),
        ("H670", "Intel H670"),
        ("H610", "Intel H610"),
        ("Z590", "Intel Z590"),
        ("B560", "Intel B560"),
        ("H570", "Intel H570"),
        ("Z490", "Intel Z490"),
        ("B460", "Intel B460"),
        ("Z390", "Intel Z390"),
        ("Z370", "Intel Z370"),
        ("B365", "Intel B365"),
        ("B360", "Intel B360"),
        ("W680", "Intel W680"),
        ("W790", "Intel W790"),
    ];
    for &(token, label) in CHIPSETS {
        if upper.contains(token) {
            return label.to_owned();
        }
    }
    String::new()
}

/// Identify Storage Brand, verified NAND Flash type (SLC/MLC/TLC/QLC), Controller,
/// DRAM cache, and Form Factor from a drive model string and OS vendor/protocol.
pub fn lookup_storage(
    model: &str,
    os_vendor: &str,
    protocol: &str,
    media: &str,
) -> StorageCatalogMatch {
    let u = model.trim().to_ascii_uppercase();
    let v = os_vendor.trim().to_ascii_uppercase();
    let is_nvme = protocol.eq_ignore_ascii_case("nvme");
    let is_hdd = media.eq_ignore_ascii_case("hdd");

    // 1. Verified exact / family SSD & HDD hardware specifications
    let spec: Option<StorageCatalogMatch> =
        // --- Crucial / Micron ---
        if u.contains("MX500") {
            Some(StorageCatalogMatch {
                brand: "Crucial (Micron)",
                nand_type: "3D TLC NAND (Dynamic SLC Cache)",
                controller: "Silicon Motion SM2258 / SM2259",
                dram_cache: "Dedicated DDR3L DRAM",
                form_factor: if u.contains("SSD4") { "M.2 2280 SATA" } else { "2.5\" SATA" },
            })
        } else if u.contains("BX500") {
            Some(StorageCatalogMatch {
                brand: "Crucial (Micron)",
                nand_type: "3D TLC / 3D QLC NAND (SLC Cache)",
                controller: "Silicon Motion SM2259XT",
                dram_cache: "DRAM-less",
                form_factor: "2.5\" SATA",
            })
        } else if u.contains("T705") || u.contains("T700") {
            Some(StorageCatalogMatch {
                brand: "Crucial (Micron)",
                nand_type: "232-Layer 3D TLC NAND (SLC Cache)",
                controller: "Phison E26",
                dram_cache: "Dedicated LPDDR4 DRAM",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("T500") {
            Some(StorageCatalogMatch {
                brand: "Crucial (Micron)",
                nand_type: "232-Layer 3D TLC NAND (SLC Cache)",
                controller: "Phison E25",
                dram_cache: "Dedicated LPDDR4 DRAM",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("P5 PLUS") || u.contains("P5PLUS") {
            Some(StorageCatalogMatch {
                brand: "Crucial (Micron)",
                nand_type: "176-Layer 3D TLC NAND (SLC Cache)",
                controller: "Micron DM02A1",
                dram_cache: "Dedicated LPDDR4 DRAM",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("P3 PLUS") || u.contains("P3PLUS") || u.contains("CT") && (u.contains("P3SSD") || u.contains("P3PSSD")) {
            Some(StorageCatalogMatch {
                brand: "Crucial (Micron)",
                nand_type: "176-Layer 3D QLC NAND (SLC Cache)",
                controller: "Phison E21T",
                dram_cache: "DRAM-less (HMB)",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("CT") && u.contains("P2SSD") {
            Some(StorageCatalogMatch {
                brand: "Crucial (Micron)",
                nand_type: "3D QLC / TLC NAND (SLC Cache)",
                controller: "Phison E13T",
                dram_cache: "DRAM-less (HMB)",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("CT") && u.contains("P1SSD") {
            Some(StorageCatalogMatch {
                brand: "Crucial (Micron)",
                nand_type: "64-Layer 3D QLC NAND (SLC Cache)",
                controller: "Silicon Motion SM2263",
                dram_cache: "Dedicated DDR3L DRAM",
                form_factor: "M.2 2280 NVMe",
            })
        // --- ADATA / XPG ---
        } else if u.contains("SX8200PNP") || u.contains("SX8200") {
            Some(StorageCatalogMatch {
                brand: "ADATA / XPG",
                nand_type: "3D TLC NAND (Dynamic SLC Cache)",
                controller: "Silicon Motion SM2262EN",
                dram_cache: "Dedicated DDR3L DRAM",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("GAMMIX S70") || u.contains("S70 BLADE") || u.contains("LEGEND 960") {
            Some(StorageCatalogMatch {
                brand: "ADATA / XPG",
                nand_type: "3D TLC NAND (Dynamic SLC Cache)",
                controller: "InnoGrit IG5236 / SM2264",
                dram_cache: "Dedicated DRAM",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("LEGEND 800") || u.contains("LEGEND 710") || u.contains("SU630") {
            Some(StorageCatalogMatch {
                brand: "ADATA / XPG",
                nand_type: "3D QLC / TLC NAND (SLC Cache)",
                controller: "Maxio / Realtek",
                dram_cache: "DRAM-less (HMB)",
                form_factor: if is_nvme { "M.2 2280 NVMe" } else { "2.5\" SATA" },
            })
        } else if u.contains("SU800") {
            Some(StorageCatalogMatch {
                brand: "ADATA",
                nand_type: "3D TLC NAND (SLC Cache)",
                controller: "Silicon Motion SM2258",
                dram_cache: "Dedicated DDR3 DRAM",
                form_factor: "2.5\" SATA",
            })
        // --- Samsung ---
        } else if u.contains("990 PRO") || u.contains("MZ-V9P") {
            Some(StorageCatalogMatch {
                brand: "Samsung",
                nand_type: "236-Layer V-NAND 3D TLC (TurboWrite SLC Cache)",
                controller: "Samsung Pascal",
                dram_cache: "Dedicated LPDDR4 DRAM",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("990 EVO") || u.contains("MZ-V9E") || u.contains("MZ-V9S") {
            Some(StorageCatalogMatch {
                brand: "Samsung",
                nand_type: "V-NAND 3D TLC (TurboWrite SLC Cache)",
                controller: "Samsung Piccolo",
                dram_cache: "DRAM-less (HMB)",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("980 PRO") || u.contains("MZ-V8P") || u.contains("PM9A1") {
            Some(StorageCatalogMatch {
                brand: "Samsung",
                nand_type: "128-Layer V-NAND 3D TLC (TurboWrite SLC Cache)",
                controller: "Samsung Elpis",
                dram_cache: "Dedicated LPDDR4 DRAM",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("980") && u.contains("SAMSUNG") && !u.contains("PRO") {
            Some(StorageCatalogMatch {
                brand: "Samsung",
                nand_type: "128-Layer V-NAND 3D TLC (TurboWrite SLC Cache)",
                controller: "Samsung Pablo",
                dram_cache: "DRAM-less (HMB)",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("970 PRO") || u.contains("MZ-V7P") {
            Some(StorageCatalogMatch {
                brand: "Samsung",
                nand_type: "64-Layer V-NAND 3D MLC",
                controller: "Samsung Phoenix",
                dram_cache: "Dedicated LPDDR4 DRAM",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("970 EVO") || u.contains("MZ-V7E") || u.contains("MZ-V7S") || u.contains("PM981") {
            Some(StorageCatalogMatch {
                brand: "Samsung",
                nand_type: "V-NAND 3D TLC (TurboWrite SLC Cache)",
                controller: "Samsung Phoenix / Elpis",
                dram_cache: "Dedicated LPDDR4 DRAM",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("870 QVO") || u.contains("860 QVO") || u.contains("MZ-77Q") || u.contains("MZ-76Q") {
            Some(StorageCatalogMatch {
                brand: "Samsung",
                nand_type: "V-NAND 3D QLC (TurboWrite SLC Cache)",
                controller: "Samsung MKX / MJX",
                dram_cache: "Dedicated LPDDR4 DRAM",
                form_factor: "2.5\" SATA",
            })
        } else if u.contains("870 EVO") || u.contains("860 EVO") || u.contains("850 EVO") || u.contains("MZ-77E") || u.contains("MZ-76E") {
            Some(StorageCatalogMatch {
                brand: "Samsung",
                nand_type: "V-NAND 3D TLC (TurboWrite SLC Cache)",
                controller: "Samsung MKX / MJX",
                dram_cache: "Dedicated LPDDR4 DRAM",
                form_factor: "2.5\" SATA",
            })
        } else if u.contains("860 PRO") || u.contains("850 PRO") {
            Some(StorageCatalogMatch {
                brand: "Samsung",
                nand_type: "V-NAND 3D MLC",
                controller: "Samsung MJX / MEX",
                dram_cache: "Dedicated DRAM",
                form_factor: "2.5\" SATA",
            })
        // --- Western Digital (WD) ---
        } else if u.contains("SN850X") || u.contains("SN850") {
            Some(StorageCatalogMatch {
                brand: "Western Digital (WD)",
                nand_type: "BiCS 3D TLC NAND (nCache SLC Cache)",
                controller: "WD Proprietary (SanDisk)",
                dram_cache: "Dedicated DDR4 DRAM",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("SN770") || u.contains("SN580") || u.contains("SN570") || u.contains("SN550") || u.contains("SN520") || u.contains("SN740") {
            Some(StorageCatalogMatch {
                brand: "Western Digital (WD)",
                nand_type: "BiCS 3D TLC NAND (nCache SLC Cache)",
                controller: "WD Proprietary (SanDisk)",
                dram_cache: "DRAM-less (HMB)",
                form_factor: "M.2 NVMe",
            })
        } else if u.contains("SN750") {
            Some(StorageCatalogMatch {
                brand: "Western Digital (WD)",
                nand_type: "64-Layer BiCS3 3D TLC NAND (SLC Cache)",
                controller: "WD Proprietary (SanDisk)",
                dram_cache: "Dedicated DDR4 DRAM",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("SN350") {
            Some(StorageCatalogMatch {
                brand: "Western Digital (WD)",
                nand_type: "3D QLC / TLC NAND (SLC Cache)",
                controller: "WD Proprietary",
                dram_cache: "DRAM-less (HMB)",
                form_factor: "M.2 2280 NVMe",
            })
        // --- SK Hynix & Solidigm & Intel ---
        } else if u.contains("P41") && (u.contains("HYNIX") || u.contains("SHPP41")) {
            Some(StorageCatalogMatch {
                brand: "SK Hynix",
                nand_type: "176-Layer 4D TLC NAND (SLC Cache)",
                controller: "SK Hynix Aries",
                dram_cache: "Dedicated LPDDR4 DRAM",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("P31") && (u.contains("HYNIX") || u.contains("SHGP31")) {
            Some(StorageCatalogMatch {
                brand: "SK Hynix",
                nand_type: "128-Layer 4D TLC NAND (SLC Cache)",
                controller: "SK Hynix Cepheus",
                dram_cache: "Dedicated LPDDR4 DRAM",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("P44 PRO") {
            Some(StorageCatalogMatch {
                brand: "Solidigm (SK Hynix)",
                nand_type: "176-Layer 3D TLC NAND (SLC Cache)",
                controller: "SK Hynix Aries",
                dram_cache: "Dedicated LPDDR4 DRAM",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("P41 PLUS") || u.contains("670P") || u.contains("660P") || u.contains("665P") || u.contains("SSDPFKNU") || u.contains("SSDPEKNW") {
            Some(StorageCatalogMatch {
                brand: if u.contains("P41") { "Solidigm" } else { "Intel / Solidigm" },
                nand_type: "3D QLC NAND (Dynamic SLC Cache)",
                controller: "Silicon Motion SM2265 / SM2263",
                dram_cache: "DRAM / HMB",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("OPTANE") {
            Some(StorageCatalogMatch {
                brand: "Intel",
                nand_type: "3D XPoint (Non-NAND)",
                controller: "Intel Optane",
                dram_cache: "Direct Byte-Addressable",
                form_factor: "M.2 / U.2 / AIC",
            })
        // --- Kingston ---
        } else if u.contains("KC3000") || u.contains("SKC3000") || u.contains("SFYR") || u.contains("FURY RENEGADE") {
            Some(StorageCatalogMatch {
                brand: "Kingston",
                nand_type: "176-Layer 3D TLC NAND (SLC Cache)",
                controller: "Phison E18",
                dram_cache: "Dedicated DDR4 DRAM",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("SNV2") || u.contains("SNV3") || u.contains("NV2") || u.contains("NV3") {
            Some(StorageCatalogMatch {
                brand: "Kingston",
                nand_type: "3D QLC / TLC NAND (SLC Cache)",
                controller: "Phison / Silicon Motion",
                dram_cache: "DRAM-less (HMB)",
                form_factor: "M.2 2280 NVMe",
            })
        // --- Kioxia / Sabrent / Corsair / Lexar / Seagate / TeamGroup ---
        } else if u.contains("NM790") || u.contains("LNM790") {
            Some(StorageCatalogMatch {
                brand: "Lexar",
                nand_type: "232-Layer YMTC 3D TLC NAND (SLC Cache)",
                controller: "Maxio MAP1602",
                dram_cache: "DRAM-less (HMB)",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("FIRECUDA 530") || u.contains("ZP") && u.contains("530") {
            Some(StorageCatalogMatch {
                brand: "Seagate",
                nand_type: "176-Layer 3D TLC NAND (SLC Cache)",
                controller: "Phison E18",
                dram_cache: "Dedicated DDR4 DRAM",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("MP700") {
            Some(StorageCatalogMatch {
                brand: "Corsair",
                nand_type: "232-Layer 3D TLC NAND (SLC Cache)",
                controller: "Phison E26",
                dram_cache: "Dedicated LPDDR4 DRAM",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("MP600") {
            Some(StorageCatalogMatch {
                brand: "Corsair",
                nand_type: if u.contains("CORE") { "3D QLC NAND (SLC Cache)" } else { "3D TLC NAND (SLC Cache)" },
                controller: "Phison E16 / E18 / E21T",
                dram_cache: if u.contains("CORE") { "DRAM-less (HMB)" } else { "Dedicated DRAM" },
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("SB-RKTQ") || u.contains("ROCKET Q") {
            Some(StorageCatalogMatch {
                brand: "Sabrent",
                nand_type: "3D QLC NAND (SLC Cache)",
                controller: "Phison E12S / E16",
                dram_cache: "Dedicated DRAM",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("SB-RKT") || u.contains("SABRENT") {
            Some(StorageCatalogMatch {
                brand: "Sabrent",
                nand_type: "3D TLC NAND (SLC Cache)",
                controller: "Phison E16 / E18 / E26",
                dram_cache: "Dedicated DRAM",
                form_factor: "M.2 2280 NVMe",
            })
        } else if u.contains("EXCERIA") || u.starts_with("KXG") || u.starts_with("KBG") {
            Some(StorageCatalogMatch {
                brand: "Kioxia (Toshiba)",
                nand_type: "BiCS 3D TLC NAND (SLC Cache)",
                controller: "Kioxia Proprietary",
                dram_cache: if u.contains("PRO") || u.contains("PLUS") { "Dedicated DRAM" } else { "DRAM-less (HMB)" },
                form_factor: "M.2 NVMe",
            })
        } else {
            None
        };

    if let Some(m) = spec {
        return m;
    }

    // 2. Fallback: identify brand reliably from OS vendor or model prefix
    let brand = identify_storage_brand(&u, &v);
    let nand_type = if is_hdd { "Magnetic Platter (HDD)" } else { "" };
    let form_factor = if is_nvme { "NVMe" } else { "" };

    StorageCatalogMatch {
        brand,
        nand_type,
        controller: "",
        dram_cache: "",
        form_factor,
    }
}

pub fn identify_storage_brand(model_upper: &str, vendor_upper: &str) -> &'static str {
    let hay = [vendor_upper, model_upper];
    for text in hay {
        if text.is_empty() {
            continue;
        }
        if text.contains("SAMSUNG")
            || text.starts_with("MZ-")
            || text.starts_with("MZV")
            || text.starts_with("MZ7")
        {
            return "Samsung";
        }
        if text.contains("CRUCIAL")
            || text.starts_with("CT")
                && (text.contains("SSD")
                    || text.contains("MX")
                    || text.contains("BX")
                    || text.contains("P3")
                    || text.contains("P5")
                    || text.contains("T500")
                    || text.contains("T700"))
        {
            return "Crucial (Micron)";
        }
        if text.contains("MICRON") || text.starts_with("MTFD") {
            return "Micron";
        }
        if text.contains("ADATA")
            || text.contains("XPG")
            || text.starts_with("SX8200")
            || text.starts_with("SU800")
            || text.starts_with("SU650")
        {
            return "ADATA / XPG";
        }
        if text.contains("WESTERN DIGITAL")
            || text.starts_with("WDC")
            || text.starts_with("WDS")
            || text.starts_with("WD_")
            || text.starts_with("WD ")
            || text.contains("WD BLACK")
            || text.contains("WD BLUE")
        {
            return "Western Digital (WD)";
        }
        if text.contains("SANDISK") || text.starts_with("SDSS") {
            return "SanDisk";
        }
        if text.contains("HYNIX")
            || text.starts_with("HFS")
            || text.starts_with("HFM")
            || text.starts_with("SHP")
            || text.starts_with("SHG")
            || text.starts_with("BC711")
            || text.starts_with("PC711")
            || text.starts_with("PC801")
        {
            return "SK Hynix";
        }
        if text.contains("SOLIDIGM") {
            return "Solidigm";
        }
        if text.contains("INTEL") || text.starts_with("SSDP") || text.starts_with("SSDSC") {
            return "Intel";
        }
        if text.contains("KINGSTON")
            || text.starts_with("SA400")
            || text.starts_with("SKC")
            || text.starts_with("SNV")
            || text.starts_with("SFYR")
        {
            return "Kingston";
        }
        if text.contains("KIOXIA") || text.starts_with("KBG") || text.starts_with("KXG") {
            return "Kioxia";
        }
        if text.contains("TOSHIBA")
            || text.starts_with("THNS")
            || text.starts_with("DT01")
            || text.starts_with("HDWD")
            || text.starts_with("MG0")
        {
            return "Toshiba";
        }
        if text.contains("SEAGATE")
            || text.starts_with("ST1")
            || text.starts_with("ST2")
            || text.starts_with("ST4")
            || text.starts_with("ST6")
            || text.starts_with("ST8")
            || text.starts_with("ZP")
        {
            return "Seagate";
        }
        if text.contains("SABRENT") || text.starts_with("SB-RKT") {
            return "Sabrent";
        }
        if text.contains("CORSAIR")
            || text.starts_with("CSSD")
            || text.starts_with("MP600")
            || text.starts_with("MP700")
        {
            return "Corsair";
        }
        if text.contains("LEXAR") || text.starts_with("LNM") {
            return "Lexar";
        }
        if text.contains("TEAM") || text.starts_with("TM8") || text.starts_with("T253") {
            return "TeamGroup";
        }
        if text.contains("TRANSCEND") || text.starts_with("TS") && text.contains("MTE") {
            return "Transcend";
        }
        if text.contains("PHISON") {
            return "Phison";
        }
        if text.contains("YMTC")
            || text.contains("ZHITAI")
            || text.contains("TIPLUS")
            || text.contains("TIPRO")
        {
            return "YMTC / ZhiTai";
        }
        if text.contains("PATRIOT") || text.contains("VIPER") {
            return "Patriot";
        }
        if text.contains("PNY") || text.starts_with("CS3") || text.starts_with("CS2") {
            return "PNY";
        }
        if text.contains("GIGABYTE") || text.contains("AORUS") {
            return "Gigabyte / AORUS";
        }
        if text.contains("MSI") || text.contains("SPATIUM") {
            return "MSI";
        }
        if text.contains("SILICON POWER") || text.starts_with("SPCC") {
            return "Silicon Power";
        }
        if text.contains("APPLE") {
            return "Apple";
        }
        if text.contains("HGST") || text.contains("HITACHI") {
            return "HGST / Western Digital";
        }
    }
    ""
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_crucial_mx500_adata_sx8200_and_samsung_990_pro() {
        let mx500 = lookup_storage("CT2000MX500SSD1", "", "SATA", "SSD");
        assert_eq!(mx500.brand, "Crucial (Micron)");
        assert!(mx500.nand_type.contains("TLC"));
        assert!(mx500.controller.contains("SM225"));

        let sx8200 = lookup_storage("ADATA SX8200PNP", "", "NVMe", "SSD");
        assert_eq!(sx8200.brand, "ADATA / XPG");
        assert!(sx8200.nand_type.contains("TLC"));
        assert!(sx8200.nand_type.contains("SLC Cache"));
        assert_eq!(sx8200.controller, "Silicon Motion SM2262EN");

        let p3 = lookup_storage("CT2000P3PSSD8", "", "NVMe", "SSD");
        assert_eq!(p3.brand, "Crucial (Micron)");
        let qvo = lookup_storage("Samsung SSD 870 QVO 2TB", "", "SATA", "SSD");
        assert_eq!(qvo.brand, "Samsung");
        assert!(qvo.nand_type.contains("QLC"));

        let unknown = lookup_storage("Custom Unknown OEM Drive", "", "NVMe", "SSD");
        assert_eq!(unknown.brand, "");
        assert_eq!(unknown.nand_type, "");
    }

    #[test]
    fn decodes_jedec_ram_ids_monitor_vendors_chipsets_and_placeholders() {
        assert_eq!(decode_ram_manufacturer("04CD"), "G.Skill");
        assert_eq!(decode_ram_manufacturer("80AD"), "SK Hynix");
        assert_eq!(decode_ram_manufacturer("A-DATA Technology"), "ADATA");
        assert_eq!(decode_monitor_manufacturer("XMI"), "Xiaomi");
        assert_eq!(decode_monitor_manufacturer("DEL"), "Dell");
        assert_eq!(infer_chipset("X570 I AORUS PRO WIFI"), "AMD X570");
        assert_eq!(infer_chipset("ROG STRIX Z790-E GAMING"), "Intel Z790");
        assert_eq!(clean_firmware_string("Default string"), "");
        assert_eq!(clean_firmware_string("To Be Filled By O.E.M."), "");
        assert_eq!(clean_firmware_string("F36"), "F36");
    }
}

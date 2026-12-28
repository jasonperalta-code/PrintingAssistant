use crate::hardware::FilamentType;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Distinguishes standard filaments formulated/rated for slower 40-100 mm/s bed-slingers
/// (e.g., Creality Ender PETG) from High-Flow / High-Speed resins formulated for CoreXY printers
/// (e.g., Bambu PETG HF, Creality Hyper series, Elegoo Rapid).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SpeedGrade {
    /// Standard resin rated on slower printers: needs top-of-range temp at fast P1S speeds,
    /// conservative volumetric flow cap, and temp *drop* when slowed down on wide flat roofs.
    StandardBedSlinger,
    /// High-Flow / High-Speed modified resin with lower melt viscosity for CoreXY kinematics.
    HighSpeedCoreXY,
}

impl SpeedGrade {
    pub const ALL: [Self; 2] = [Self::StandardBedSlinger, Self::HighSpeedCoreXY];

    pub fn label(self) -> &'static str {
        match self {
            Self::StandardBedSlinger => "Standard / Non-HF (Bed-Slinger Rated)",
            Self::HighSpeedCoreXY => "High-Speed / High-Flow (CoreXY HF/Hyper/Rapid)",
        }
    }
}

/// Complete brand-and-line filament specification adaptable to any manufacturer's datasheet or custom spool.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilamentBrandSpec {
    pub id: String,
    pub brand: String,
    pub line: String,
    pub material: FilamentType,
    pub speed_grade: SpeedGrade,
    pub diameter_mm: f32,
    pub density_g_cm3: f32,
    /// Manufacturer's rated nozzle temperature range `[min_c, max_c]`.
    pub datasheet_nozzle_temp_c: [u32; 2],
    /// Manufacturer's rated bed temperature range `[min_c, max_c]`.
    pub datasheet_bed_temp_c: [u32; 2],
    /// Optional manufacturer max print speed rating (`mm/s`). Values `<= 120` indicate non-HF resin.
    pub datasheet_max_speed_mms: Option<u32>,
    /// Starting flow ratio before per-spool calibration (e.g. `0.95` for Creality Ender PETG).
    pub baseline_flow_ratio: f32,
    /// Typical calibrated flow ratio window `[low, high]` (e.g. `[0.95, 1.00]`).
    pub tuned_flow_range: [f32; 2],
    /// Baseline Pressure Advance (K-value) on Bambu Lab P1S `0.4 mm` direct-drive extruder.
    pub baseline_pressure_advance_04mm: f32,
    /// Safe Max Volumetric Speed (`mm³/s`) on P1S `0.4 mm` nozzle at `0.20 mm` layer height.
    pub max_volumetric_speed_04mm: f32,
    /// Recommended Creality Dryer temperature range `[min_c, max_c]`.
    pub drying_temp_c: [u16; 2],
    /// Recommended Creality Dryer pre-dry duration `[min_h, max_h]`.
    pub drying_hours: [f32; 2],
    /// Approximate Vicat / heat deflection softening onset (`°C`) for functional thermal warnings.
    pub softening_temp_c: u16,
    /// Which Bambu Studio / OrcaSlicer system filament preset to inherit from (`Generic PETG` vs `Bambu PETG HF`, etc.).
    pub base_slicer_preset: String,
    pub brand_notes: String,
    /// Real-world empirical nozzle temperature trim (`°C`) learned from calibration coupons or camera inspection.
    #[serde(default)]
    pub empirical_temp_trim_c: i32,
    /// Real-world empirical Support Top Z distance offset (`mm`) learned from snap-off coupon tests.
    #[serde(default)]
    pub empirical_support_top_z_offset_mm: f32,
    /// Real-world empirical Min Fan boost (`%`) learned from wide-flat roof calibration tests.
    #[serde(default)]
    pub empirical_min_fan_boost_pct: u32,
    /// Number of real-world calibration test points recorded into this brand profile.
    #[serde(default)]
    pub calibration_data_points: u32,
}

impl FilamentBrandSpec {
    pub fn display_name(&self) -> String {
        format!(
            "{} {} ({})",
            self.brand,
            self.line,
            self.material.slicer_filament_type_tag()
        )
    }

    /// Derives a safe conservative or high-flow `FilamentBrandSpec` directly from a raw manufacturer datasheet!
    #[allow(clippy::too_many_arguments)]
    pub fn from_datasheet(
        brand: impl Into<String>,
        line: impl Into<String>,
        material: FilamentType,
        nozzle_min_c: u32,
        nozzle_max_c: u32,
        bed_min_c: u32,
        bed_max_c: u32,
        density_g_cm3: f32,
        datasheet_max_speed_mms: Option<u32>,
        explicit_high_flow: bool,
    ) -> Self {
        let brand_s = brand.into();
        let line_s = line.into();
        let lower_line = format!("{} {}", brand_s, line_s).to_ascii_lowercase();

        let is_hf = explicit_high_flow
            || lower_line.contains(" hf")
            || lower_line.contains("hyper")
            || lower_line.contains("rapid")
            || lower_line.contains("high speed")
            || lower_line.contains("high-speed")
            || lower_line.contains("-hs")
            || datasheet_max_speed_mms.map(|s| s >= 250).unwrap_or(false);

        let speed_grade = if is_hf && !material.is_tpu() {
            SpeedGrade::HighSpeedCoreXY
        } else {
            SpeedGrade::StandardBedSlinger
        };

        // Inherit conservative `Generic <Mat>` for third-party / standard non-HF spools so Bambu HF speeds don't starve the hotend!
        let is_bambu = brand_s.eq_ignore_ascii_case("bambu") || brand_s.eq_ignore_ascii_case("bambu lab");
        let base_slicer_preset = match (material, is_bambu, speed_grade) {
            (FilamentType::PlaBasic, true, _) => "Bambu PLA Basic @BBL X1C".into(),
            (FilamentType::PlaBasic, false, _) => "Generic PLA".into(),
            (FilamentType::PlaTough, true, _) => "Bambu PLA Tough @BBL X1C".into(),
            (FilamentType::PlaTough, false, _) => "Generic PLA".into(),
            (FilamentType::PlaSilk, true, _) => "Bambu PLA Silk @BBL X1C".into(),
            (FilamentType::PlaSilk, false, _) => "Generic PLA Silk".into(),
            (FilamentType::Petg, true, _) => "Bambu PETG Basic @BBL X1C".into(),
            (FilamentType::Petg, false, SpeedGrade::HighSpeedCoreXY) => "Generic PETG HF".into(),
            (FilamentType::Petg, false, SpeedGrade::StandardBedSlinger) => "Generic PETG".into(),
            (FilamentType::Pctg, _, _) => "Generic PCTG".into(),
            (FilamentType::Abs, true, _) => "Bambu ABS @BBL X1C".into(),
            (FilamentType::Abs, false, _) => "Generic ABS".into(),
            (FilamentType::Asa, true, _) => "Bambu ASA @BBL X1C".into(),
            (FilamentType::Asa, false, _) => "Generic ASA".into(),
            (FilamentType::Tpu95A | FilamentType::TpuSoft, true, _) => "Bambu TPU 95A @BBL X1C".into(),
            (FilamentType::Tpu95A | FilamentType::TpuSoft, false, _) => "Generic TPU".into(),
        };

        let (mvs, base_flow, flow_range, pa, dry_t, dry_h, soft_c) = match (material, speed_grade) {
            (FilamentType::PlaBasic, SpeedGrade::HighSpeedCoreXY) => {
                (22.0, 0.98, [0.96, 1.00], 0.020, [48, 50], [4.0, 6.0], 55)
            }
            (FilamentType::PlaBasic, SpeedGrade::StandardBedSlinger) => {
                (15.0, 0.98, [0.96, 1.00], 0.022, [48, 50], [4.0, 6.0], 55)
            }
            (FilamentType::PlaTough, SpeedGrade::HighSpeedCoreXY) => {
                (19.5, 0.98, [0.96, 1.01], 0.022, [48, 50], [4.0, 6.0], 58)
            }
            (FilamentType::PlaTough, SpeedGrade::StandardBedSlinger) => {
                (14.5, 0.98, [0.96, 1.01], 0.024, [48, 50], [4.0, 6.0], 58)
            }
            (FilamentType::PlaSilk, _) => {
                (11.0, 0.98, [0.95, 1.00], 0.025, [45, 50], [4.0, 6.0], 53)
            }
            (FilamentType::Petg, SpeedGrade::HighSpeedCoreXY) => {
                (18.0, 0.96, [0.95, 1.00], 0.028, [60, 65], [5.0, 6.0], 74)
            }
            (FilamentType::Petg, SpeedGrade::StandardBedSlinger) => {
                (12.0, 0.95, [0.95, 1.00], 0.032, [60, 65], [6.0, 8.0], 76)
            }
            (FilamentType::Pctg, _) => {
                (14.0, 0.96, [0.95, 1.00], 0.030, [65, 65], [6.0, 8.0], 82)
            }
            (FilamentType::Abs, SpeedGrade::HighSpeedCoreXY) => {
                (18.0, 0.95, [0.93, 0.98], 0.022, [65, 70], [6.0, 8.0], 98)
            }
            (FilamentType::Abs, SpeedGrade::StandardBedSlinger) => {
                (14.0, 0.95, [0.93, 0.98], 0.024, [65, 70], [6.0, 8.0], 98)
            }
            (FilamentType::Asa, _) => {
                (14.5, 0.95, [0.93, 0.98], 0.024, [65, 70], [6.0, 8.0], 100)
            }
            (FilamentType::Tpu95A, _) => {
                (3.4, 0.99, [0.97, 1.02], 0.065, [50, 55], [6.0, 8.0], 65)
            }
            (FilamentType::TpuSoft, _) => {
                (1.9, 1.01, [0.99, 1.05], 0.095, [50, 55], [6.0, 8.0], 60)
            }
        };

        let id = slugify(&format!("{}-{}", brand_s, line_s));
        let notes = match speed_grade {
            SpeedGrade::StandardBedSlinger => format!(
                "Rated {}-{}°C for slower printers; P1S pushes near {}°C on fast walls while capping flow at {:.1} mm³/s (and steps down temp on slow wide roofs).",
                nozzle_min_c, nozzle_max_c, nozzle_max_c, mvs
            ),
            SpeedGrade::HighSpeedCoreXY => format!(
                "High-flow CoreXY resin supporting up to {:.1} mm³/s on P1S 0.4mm nozzle.",
                mvs
            ),
        };

        Self {
            id,
            brand: brand_s,
            line: line_s,
            material,
            speed_grade,
            diameter_mm: 1.75,
            density_g_cm3,
            datasheet_nozzle_temp_c: [nozzle_min_c, nozzle_max_c],
            datasheet_bed_temp_c: [bed_min_c, bed_max_c],
            datasheet_max_speed_mms,
            baseline_flow_ratio: base_flow,
            tuned_flow_range: flow_range,
            baseline_pressure_advance_04mm: pa,
            max_volumetric_speed_04mm: mvs,
            drying_temp_c: dry_t,
            drying_hours: dry_h,
            softening_temp_c: soft_c,
            base_slicer_preset,
            brand_notes: notes,
            empirical_temp_trim_c: 0,
            empirical_support_top_z_offset_mm: 0.0,
            empirical_min_fan_boost_pct: 0,
            calibration_data_points: 0,
        }
    }
}

fn slugify(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_dash = false;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if ch == '+' {
            out.push_str("-plus");
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_end_matches('-').to_string()
}

/// Curated catalog of popular filament brands calibrated specifically for Bambu Lab P1S + AMS + Creality Dryer.
pub fn builtin_brand_catalog() -> Vec<FilamentBrandSpec> {
    vec![
        // 1. Exact empirical baseline from the user's Creality Ender PETG P1S Optimization & Troubleshooting v2 study!
        FilamentBrandSpec {
            id: "creality-ender-petg".into(),
            brand: "Creality".into(),
            line: "Ender PETG".into(),
            material: FilamentType::Petg,
            speed_grade: SpeedGrade::StandardBedSlinger,
            diameter_mm: 1.75,
            density_g_cm3: 1.23,
            datasheet_nozzle_temp_c: [210, 250],
            datasheet_bed_temp_c: [70, 80],
            datasheet_max_speed_mms: Some(100),
            baseline_flow_ratio: 0.95,
            tuned_flow_range: [0.95, 1.00],
            baseline_pressure_advance_04mm: 0.032,
            max_volumetric_speed_04mm: 12.0,
            drying_temp_c: [60, 65],
            drying_hours: [6.0, 8.0],
            softening_temp_c: 76,
            base_slicer_preset: "Generic PETG".into(),
            brand_notes: "Non-HF PETG (1.23 g/cm³). Clone Generic PETG (not Bambu PETG HF): run 245°C L1 / 250°C fast layers capped at 12 mm³/s (10.5 mm³/s @ 0.24mm), drop to 240-245°C + 55% min fan on slow wide flat surfaces, Aux fan strictly 0%.".into(),
            empirical_temp_trim_c: 0,
            empirical_support_top_z_offset_mm: 0.0,
            empirical_min_fan_boost_pct: 0,
            calibration_data_points: 0,
        },
        FilamentBrandSpec {
            id: "creality-hyper-petg".into(),
            brand: "Creality".into(),
            line: "Hyper PETG".into(),
            material: FilamentType::Petg,
            speed_grade: SpeedGrade::HighSpeedCoreXY,
            diameter_mm: 1.75,
            density_g_cm3: 1.25,
            datasheet_nozzle_temp_c: [220, 260],
            datasheet_bed_temp_c: [70, 80],
            datasheet_max_speed_mms: Some(300),
            baseline_flow_ratio: 0.96,
            tuned_flow_range: [0.95, 1.00],
            baseline_pressure_advance_04mm: 0.028,
            max_volumetric_speed_04mm: 18.0,
            drying_temp_c: [60, 65],
            drying_hours: [5.0, 6.0],
            softening_temp_c: 74,
            base_slicer_preset: "Generic PETG HF".into(),
            brand_notes: "High-flow CoreXY PETG formulation; still requires 0% P1S Aux fan and 60-65°C Creality Dryer prep.".into(),
            empirical_temp_trim_c: 0,
            empirical_support_top_z_offset_mm: 0.0,
            empirical_min_fan_boost_pct: 0,
            calibration_data_points: 0,
        },
        FilamentBrandSpec {
            id: "bambu-petg-hf".into(),
            brand: "Bambu Lab".into(),
            line: "PETG HF".into(),
            material: FilamentType::Petg,
            speed_grade: SpeedGrade::HighSpeedCoreXY,
            diameter_mm: 1.75,
            density_g_cm3: 1.28,
            datasheet_nozzle_temp_c: [230, 260],
            datasheet_bed_temp_c: [65, 75],
            datasheet_max_speed_mms: Some(300),
            baseline_flow_ratio: 0.96,
            tuned_flow_range: [0.95, 0.99],
            baseline_pressure_advance_04mm: 0.026,
            max_volumetric_speed_04mm: 19.0,
            drying_temp_c: [65, 65],
            drying_hours: [6.0, 8.0],
            softening_temp_c: 70,
            base_slicer_preset: "Bambu PETG HF @BBL X1C".into(),
            brand_notes: "AMS RFID compatible high-flow PETG; MUST be dried 6-8h at 65°C right out of the bag to prevent surface pitting.".into(),
            empirical_temp_trim_c: 0,
            empirical_support_top_z_offset_mm: 0.0,
            empirical_min_fan_boost_pct: 0,
            calibration_data_points: 0,
        },
        FilamentBrandSpec::from_datasheet(
            "Elegoo",
            "Rapid PETG",
            FilamentType::Petg,
            220,
            255,
            70,
            80,
            1.26,
            Some(300),
            true,
        ),
        FilamentBrandSpec::from_datasheet(
            "SUNLU",
            "Standard PETG",
            FilamentType::Petg,
            215,
            250,
            70,
            80,
            1.27,
            Some(100),
            false,
        ),
        FilamentBrandSpec::from_datasheet(
            "Polymaker",
            "PolyLite PETG",
            FilamentType::Petg,
            230,
            245,
            70,
            80,
            1.25,
            Some(80),
            false,
        ),
        FilamentBrandSpec::from_datasheet(
            "Bambu Lab",
            "PLA Basic / Matte",
            FilamentType::PlaBasic,
            190,
            230,
            45,
            60,
            1.24,
            Some(300),
            true,
        ),
        FilamentBrandSpec::from_datasheet(
            "Creality",
            "Hyper PLA",
            FilamentType::PlaBasic,
            190,
            230,
            45,
            60,
            1.22,
            Some(350),
            true,
        ),
        FilamentBrandSpec::from_datasheet(
            "Creality",
            "Ender PLA",
            FilamentType::PlaBasic,
            190,
            220,
            50,
            60,
            1.24,
            Some(100),
            false,
        ),
        FilamentBrandSpec::from_datasheet(
            "eSUN",
            "PLA+ (PLA Plus)",
            FilamentType::PlaTough,
            205,
            225,
            55,
            65,
            1.23,
            Some(150),
            false,
        ),
        FilamentBrandSpec::from_datasheet(
            "Bambu Lab",
            "PLA Silk",
            FilamentType::PlaSilk,
            210,
            240,
            50,
            60,
            1.25,
            Some(100),
            false,
        ),
        FilamentBrandSpec::from_datasheet(
            "3DFuel / Essentium",
            "Pro PCTG",
            FilamentType::Pctg,
            250,
            270,
            75,
            85,
            1.23,
            Some(120),
            false,
        ),
        FilamentBrandSpec::from_datasheet(
            "Bambu Lab",
            "ABS",
            FilamentType::Abs,
            240,
            270,
            90,
            100,
            1.05,
            Some(250),
            true,
        ),
        FilamentBrandSpec::from_datasheet(
            "Creality",
            "CR-ABS",
            FilamentType::Abs,
            230,
            260,
            95,
            105,
            1.05,
            Some(100),
            false,
        ),
        FilamentBrandSpec::from_datasheet(
            "Polymaker",
            "PolyLite ASA",
            FilamentType::Asa,
            240,
            260,
            90,
            100,
            1.07,
            Some(120),
            false,
        ),
        FilamentBrandSpec::from_datasheet(
            "Overture",
            "TPU 95A",
            FilamentType::Tpu95A,
            210,
            230,
            40,
            55,
            1.21,
            Some(50),
            false,
        ),
        FilamentBrandSpec {
            id: "bambu-tpu-95a-hf".into(),
            brand: "Bambu Lab".into(),
            line: "TPU 95A HF".into(),
            material: FilamentType::Tpu95A,
            speed_grade: SpeedGrade::StandardBedSlinger,
            diameter_mm: 1.75,
            density_g_cm3: 1.22,
            datasheet_nozzle_temp_c: [220, 240],
            datasheet_bed_temp_c: [35, 45],
            datasheet_max_speed_mms: Some(90),
            baseline_flow_ratio: 0.99,
            tuned_flow_range: [0.97, 1.02],
            baseline_pressure_advance_04mm: 0.055,
            max_volumetric_speed_04mm: 5.5,
            drying_temp_c: [55, 55],
            drying_hours: [6.0, 8.0],
            softening_temp_c: 65,
            base_slicer_preset: "Bambu TPU 95A HF @BBL X1C".into(),
            brand_notes: "Higher-flow 95A TPU (5.5 mm³/s); STILL must bypass standard AMS and feed directly from Creality Dryer at 55°C.".into(),
            empirical_temp_trim_c: 0,
            empirical_support_top_z_offset_mm: 0.0,
            empirical_min_fan_boost_pct: 0,
            calibration_data_points: 0,
        },
        FilamentBrandSpec::from_datasheet(
            "NinjaTek",
            "NinjaFlex 85A Soft TPU",
            FilamentType::TpuSoft,
            215,
            235,
            40,
            50,
            1.19,
            Some(30),
            false,
        ),
    ]
}

/// Returns the default `FilamentBrandSpec` for a generic `FilamentType`.
pub fn default_brand_for_material(material: FilamentType) -> FilamentBrandSpec {
    let catalog = load_full_brand_catalog();
    catalog
        .into_iter()
        .find(|b| b.material == material)
        .unwrap_or_else(|| {
            FilamentBrandSpec::from_datasheet(
                "Generic",
                material.label(),
                material,
                210,
                245,
                55,
                75,
                1.24,
                None,
                false,
            )
        })
}

pub fn find_brand_by_id_or_query(query: &str) -> Option<FilamentBrandSpec> {
    find_brand_by_id_or_query_in(query, None)
}

pub fn find_brand_by_id_or_query_in(
    query: &str,
    dest_dir: Option<&Path>,
) -> Option<FilamentBrandSpec> {
    let q = query.trim().to_ascii_lowercase();
    let catalog = load_full_brand_catalog_in(dest_dir);
    if let Some(exact) = catalog.iter().find(|b| b.id == q) {
        return Some(exact.clone());
    }
    catalog
        .into_iter()
        .find(|b| b.display_name().to_ascii_lowercase().contains(&q) || b.id.contains(&q))
}

/// Parses an unstructured Amazon/store listing title or spool sticker description
/// (e.g., `"Creality Ender PETG 3D Printer Filament 1.75mm 1KG ... 210-250°C, Bed 70-80°C, Density 1.23"`)
/// into a calibrated `FilamentBrandSpec`!
pub fn parse_brand_spec_from_listing_text(raw_text: &str) -> FilamentBrandSpec {
    let lower = raw_text.to_ascii_lowercase();

    // Check if it directly matches our empirical Creality Ender PETG profile first
    if lower.contains("creality") && lower.contains("ender") && lower.contains("petg") {
        let mut spec = builtin_brand_catalog()
            .into_iter()
            .find(|b| b.id == "creality-ender-petg")
            .unwrap();
        // Still apply any explicit temp/density numbers if the user pasted custom spool specs
        apply_extracted_numbers(raw_text, &mut spec);
        return spec;
    }

    // 1. Detect Brand
    let known_brands = [
        ("Creality", "creality"),
        ("Bambu Lab", "bambu"),
        ("Elegoo", "elegoo"),
        ("eSUN", "esun"),
        ("Polymaker", "polymaker"),
        ("SUNLU", "sunlu"),
        ("Overture", "overture"),
        ("Hatchbox", "hatchbox"),
        ("Prusament", "prusament"),
        ("Eryone", "eryone"),
        ("Anycubic", "anycubic"),
        ("3DFuel", "3dfuel"),
        ("NinjaTek", "ninjatek"),
        ("Duramic", "duramic"),
        ("Inland", "inland"),
        ("Jayo", "jayo"),
    ];
    let brand = known_brands
        .iter()
        .find(|(_, token)| lower.contains(*token))
        .map(|(display, _)| (*display).to_string())
        .unwrap_or_else(|| {
            raw_text
                .split_whitespace()
                .next()
                .unwrap_or("Custom")
                .trim_matches(|c: char| !c.is_alphanumeric())
                .to_string()
        });

    // 2. Detect Material
    let material = if lower.contains("tpu") || lower.contains("flex") {
        if lower.contains("85a") || lower.contains("87a") || lower.contains("90a") {
            FilamentType::TpuSoft
        } else {
            FilamentType::Tpu95A
        }
    } else if lower.contains("pctg") {
        FilamentType::Pctg
    } else if lower.contains("petg") {
        FilamentType::Petg
    } else if lower.contains("asa") {
        FilamentType::Asa
    } else if lower.contains("abs") {
        FilamentType::Abs
    } else if lower.contains("silk") {
        FilamentType::PlaSilk
    } else if lower.contains("pla+")
        || lower.contains("pla plus")
        || lower.contains("tough pla")
        || lower.contains("pla pro")
    {
        FilamentType::PlaTough
    } else {
        FilamentType::PlaBasic
    };

    // 3. Detect High-Speed / HF line keywords
    let is_hf = lower.contains("hyper")
        || lower.contains("rapid")
        || lower.contains("high speed")
        || lower.contains("high-speed")
        || lower.contains(" hf")
        || lower.contains("hs ");

    // 4. Detect Line Name
    let line_prefix = if lower.contains("ender") {
        "Ender"
    } else if lower.contains("hyper") {
        "Hyper"
    } else if lower.contains("rapid") {
        "Rapid"
    } else if lower.contains("polylite") {
        "PolyLite"
    } else if lower.contains("polymax") {
        "PolyMax"
    } else if is_hf {
        "High-Speed"
    } else {
        "Standard"
    };
    let line = format!("{} {}", line_prefix, material.slicer_filament_type_tag());

    // Default datasheet bounds per material before extracting explicit numbers from text
    let (noz_min, noz_max, bed_min, bed_max, dens) = match material {
        FilamentType::Petg => (215, 250, 70, 80, 1.25),
        FilamentType::Pctg => (250, 270, 75, 85, 1.23),
        FilamentType::PlaBasic => (190, 225, 50, 60, 1.24),
        FilamentType::PlaTough => (205, 230, 50, 65, 1.23),
        FilamentType::PlaSilk => (210, 235, 50, 60, 1.25),
        FilamentType::Abs => (235, 265, 95, 105, 1.05),
        FilamentType::Asa => (240, 265, 90, 105, 1.07),
        FilamentType::Tpu95A => (210, 230, 40, 55, 1.21),
        FilamentType::TpuSoft => (210, 230, 40, 50, 1.19),
    };

    let mut spec = FilamentBrandSpec::from_datasheet(
        brand, line, material, noz_min, noz_max, bed_min, bed_max, dens, None, is_hf,
    );
    apply_extracted_numbers(raw_text, &mut spec);
    spec
}

/// Scans free-form text for patterns like `210-250`, `70-80`, and density `1.23` (`1.00..1.45 g/cm³`).
fn apply_extracted_numbers(text: &str, spec: &mut FilamentBrandSpec) {
    let cleaned = text.replace(['–', '—', '~'], "-");
    for raw_tok in cleaned.split(|c: char| {
        c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '[' | ']' | ':' | '/')
    }) {
        let tok = raw_tok
            .trim_end_matches("°C")
            .trim_end_matches("°c")
            .trim_end_matches('C')
            .trim_end_matches('c');
        if let Some((a_s, b_s)) = tok.split_once('-')
            && let (Ok(a), Ok(b)) = (a_s.trim().parse::<u32>(), b_s.trim().parse::<u32>())
        {
            if (175..=310).contains(&a) && (185..=320).contains(&b) && a <= b {
                spec.datasheet_nozzle_temp_c = [a, b];
            } else if (30..=115).contains(&a) && (35..=120).contains(&b) && a <= b {
                spec.datasheet_bed_temp_c = [a, b];
            } else if (30..=600).contains(&a) && (40..=600).contains(&b) && b >= 150 {
                spec.datasheet_max_speed_mms = Some(b);
                if b >= 250 && !spec.material.is_tpu() {
                    spec.speed_grade = SpeedGrade::HighSpeedCoreXY;
                }
            }
        } else if let Ok(val) = tok.parse::<f32>()
            && (1.01..=1.45).contains(&val)
            && (val - 1.75).abs() > 0.05
        {
            spec.density_g_cm3 = val;
        }
    }
}

/// Resolves the custom brands JSON inside the user-specified destination folder (never `%APPDATA%`).
pub fn user_custom_brands_path() -> PathBuf {
    crate::workspace::WorkspaceSettings::load().brands_file()
}

pub fn user_custom_brands_path_in(dest_dir: Option<&Path>) -> PathBuf {
    crate::workspace::WorkspaceSettings::load()
        .with_override_dir(dest_dir)
        .brands_file()
}

pub fn load_custom_brands_from(path: &Path) -> Vec<FilamentBrandSpec> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<FilamentBrandSpec>>(&text).unwrap_or_default()
}

pub fn load_full_brand_catalog() -> Vec<FilamentBrandSpec> {
    load_full_brand_catalog_in(None)
}

pub fn load_full_brand_catalog_in(dest_dir: Option<&Path>) -> Vec<FilamentBrandSpec> {
    let mut list = builtin_brand_catalog();
    let custom = load_custom_brands_from(&user_custom_brands_path_in(dest_dir));
    for c in custom {
        if let Some(existing) = list.iter_mut().find(|b| b.id == c.id) {
            *existing = c;
        } else {
            list.push(c);
        }
    }
    list
}

pub fn save_custom_brand_spec(spec: &FilamentBrandSpec) -> Result<PathBuf> {
    save_custom_brand_spec_in(spec, None)
}

pub fn save_custom_brand_spec_in(
    spec: &FilamentBrandSpec,
    dest_dir: Option<&Path>,
) -> Result<PathBuf> {
    let path = user_custom_brands_path_in(dest_dir);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut custom = load_custom_brands_from(&path);
    if let Some(existing) = custom.iter_mut().find(|b| b.id == spec.id) {
        *existing = spec.clone();
    } else {
        custom.push(spec.clone());
    }
    let json_str = serde_json::to_string_pretty(&custom)
        .context("Failed serializing custom filament brand catalog")?;
    fs::write(&path, json_str)?;
    Ok(path)
}

use serde::{Deserialize, Serialize};
use std::fmt;

/// Supported Bambu Lab P1S nozzle assemblies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum P1sNozzle {
    Nozzle02Stainless,
    Nozzle04Stainless,
    Nozzle04Hardened,
    Nozzle06Hardened,
    Nozzle08Hardened,
}

impl P1sNozzle {
    pub const ALL: [Self; 5] = [
        Self::Nozzle02Stainless,
        Self::Nozzle04Stainless,
        Self::Nozzle04Hardened,
        Self::Nozzle06Hardened,
        Self::Nozzle08Hardened,
    ];

    pub fn diameter_mm(self) -> f32 {
        match self {
            Self::Nozzle02Stainless => 0.2,
            Self::Nozzle04Stainless | Self::Nozzle04Hardened => 0.4,
            Self::Nozzle06Hardened => 0.6,
            Self::Nozzle08Hardened => 0.8,
        }
    }

    pub fn is_hardened(self) -> bool {
        matches!(
            self,
            Self::Nozzle04Hardened | Self::Nozzle06Hardened | Self::Nozzle08Hardened
        )
    }

    /// Hardened steel has lower thermal conductivity than stainless steel (~25 vs ~16-50 W/mK geometry dependent on P1S bimetal/steel tip);
    /// bumping nozzle temp +5°C (or +8°C at 0.8mm high volumetric flow) prevents under-extrusion at CoreXY speeds.
    pub fn hardened_temp_offset_c(self) -> i32 {
        match self {
            Self::Nozzle02Stainless | Self::Nozzle04Stainless => 0,
            Self::Nozzle04Hardened | Self::Nozzle06Hardened => 5,
            Self::Nozzle08Hardened => 8,
        }
    }

    /// Volumetric flow scaling relative to standard 0.4mm P1S hotend melt zone.
    pub fn flow_multiplier(self) -> f32 {
        match self {
            Self::Nozzle02Stainless => 0.26,
            Self::Nozzle04Stainless | Self::Nozzle04Hardened => 1.00,
            Self::Nozzle06Hardened => 1.32,
            Self::Nozzle08Hardened => 1.50,
        }
    }

    pub fn layer_height_bounds(self) -> (f32, f32) {
        match self {
            Self::Nozzle02Stainless => (0.06, 0.14),
            Self::Nozzle04Stainless | Self::Nozzle04Hardened => (0.08, 0.28),
            Self::Nozzle06Hardened => (0.12, 0.42),
            Self::Nozzle08Hardened => (0.16, 0.56),
        }
    }

    pub fn bambu_printer_preset_name(self) -> &'static str {
        match self {
            Self::Nozzle02Stainless => "Bambu Lab P1S 0.2 nozzle",
            Self::Nozzle04Stainless | Self::Nozzle04Hardened => "Bambu Lab P1S 0.4 nozzle",
            Self::Nozzle06Hardened => "Bambu Lab P1S 0.6 nozzle",
            Self::Nozzle08Hardened => "Bambu Lab P1S 0.8 nozzle",
        }
    }

    pub fn nozzle_variant_str(self) -> &'static str {
        match self {
            Self::Nozzle02Stainless => "0.2",
            Self::Nozzle04Stainless | Self::Nozzle04Hardened => "0.4",
            Self::Nozzle06Hardened => "0.6",
            Self::Nozzle08Hardened => "0.8",
        }
    }

    pub fn nozzle_type_slicer_tag(self) -> &'static str {
        match self {
            Self::Nozzle02Stainless | Self::Nozzle04Stainless => "stainless_steel",
            Self::Nozzle04Hardened | Self::Nozzle06Hardened | Self::Nozzle08Hardened => {
                "hardened_steel"
            }
        }
    }

    /// Maps a base filament family preset (e.g. `"Generic PETG"`, `"Bambu PETG HF"`) to the exact
    /// shipped system preset name in Bambu Studio / OrcaSlicer for this P1S nozzle.
    pub fn system_filament_inherit_name(self, base_preset: &str) -> String {
        let base = base_preset.trim();
        if base.contains('@') {
            return base.to_string();
        }
        match (base, self) {
            ("Generic PLA", Self::Nozzle02Stainless) => "Generic PLA @0.2 nozzle".into(),
            ("Generic PETG", Self::Nozzle02Stainless) => "Generic PETG @0.2 nozzle".into(),
            ("Generic ABS", Self::Nozzle02Stainless) => "Generic ABS @0.2 nozzle".into(),
            ("Generic ASA", Self::Nozzle02Stainless) => "Generic ASA @0.2 nozzle".into(),
            ("Bambu PLA Basic", Self::Nozzle02Stainless) => "Bambu PLA Basic @BBL X1C 0.2 nozzle".into(),
            ("Bambu PLA Basic", Self::Nozzle06Hardened) => "Bambu PLA Basic @BBL X1C 0.6 nozzle".into(),
            ("Bambu PLA Basic", Self::Nozzle08Hardened) => "Bambu PLA Basic @BBL X1C 0.8 nozzle".into(),
            ("Bambu PLA Basic", _) => "Bambu PLA Basic @BBL X1C".into(),
            ("Bambu PLA Silk", _) => "Bambu PLA Silk @BBL X1C".into(),
            ("Bambu PETG HF", Self::Nozzle02Stainless) => "Bambu PETG HF @BBL X1C 0.2 nozzle".into(),
            ("Bambu PETG HF", Self::Nozzle06Hardened) => "Bambu PETG HF @BBL X1C 0.6 nozzle".into(),
            ("Bambu PETG HF", Self::Nozzle08Hardened) => "Bambu PETG HF @BBL X1C 0.8 nozzle".into(),
            ("Bambu PETG HF", _) => "Bambu PETG HF @BBL X1C".into(),
            ("Bambu ABS", Self::Nozzle02Stainless) => "Bambu ABS @BBL X1C 0.2 nozzle".into(),
            ("Bambu ABS", Self::Nozzle06Hardened) => "Bambu ABS @BBL P1S 0.6 nozzle".into(),
            ("Bambu ABS", Self::Nozzle08Hardened) => "Bambu ABS @BBL X1C 0.8 nozzle".into(),
            ("Bambu ABS", _) => "Bambu ABS @BBL P1S 0.4 nozzle".into(),
            ("Bambu ASA", Self::Nozzle02Stainless) => "Bambu ASA @BBL X1C 0.2 nozzle".into(),
            ("Bambu ASA", _) => "Bambu ASA @BBL X1C".into(),
            ("Bambu TPU 95A HF", _) => "Bambu TPU 95A HF @BBL X1C".into(),
            _ => base.to_string(),
        }
    }

    pub fn base_process_inherit_name(self, layer_h: f32) -> String {
        // Match exact shipped Bambu Studio / OrcaSlicer BBL system profile names
        match self {
            Self::Nozzle02Stainless => {
                if layer_h <= 0.085 {
                    "0.08mm High Quality @BBL X1C 0.2 nozzle".to_string()
                } else if layer_h <= 0.11 {
                    "0.10mm Standard @BBL X1C 0.2 nozzle".to_string()
                } else {
                    "0.12mm Standard @BBL X1C 0.2 nozzle".to_string()
                }
            }
            Self::Nozzle04Stainless | Self::Nozzle04Hardened => {
                if layer_h <= 0.09 {
                    "0.08mm Extra Fine @BBL X1C".to_string()
                } else if layer_h <= 0.13 {
                    "0.12mm Fine @BBL X1C".to_string()
                } else if layer_h <= 0.17 {
                    "0.16mm Optimal @BBL X1C".to_string()
                } else if layer_h <= 0.22 {
                    "0.20mm Standard @BBL X1C".to_string()
                } else if layer_h <= 0.26 {
                    "0.24mm Draft @BBL X1C".to_string()
                } else {
                    "0.28mm Extra Draft @BBL X1C".to_string()
                }
            }
            Self::Nozzle06Hardened => {
                if layer_h <= 0.20 {
                    "0.18mm Standard @BBL X1C 0.6 nozzle".to_string()
                } else if layer_h <= 0.26 {
                    "0.24mm Standard @BBL X1C 0.6 nozzle".to_string()
                } else {
                    "0.30mm Standard @BBL X1C 0.6 nozzle".to_string()
                }
            }
            Self::Nozzle08Hardened => {
                if layer_h <= 0.28 {
                    "0.24mm Standard @BBL X1C 0.8 nozzle".to_string()
                } else {
                    "0.32mm Standard @BBL X1C 0.8 nozzle".to_string()
                }
            }
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Nozzle02Stainless => "0.2 mm Stainless Steel (Detail)",
            Self::Nozzle04Stainless => "0.4 mm Stainless Steel (Standard)",
            Self::Nozzle04Hardened => "0.4 mm Hardened Steel (All-Rounder)",
            Self::Nozzle06Hardened => "0.6 mm Hardened Steel (Functional / Fast)",
            Self::Nozzle08Hardened => "0.8 mm Hardened Steel (Heavy / Draft)",
        }
    }
}

impl fmt::Display for P1sNozzle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BuildPlate {
    TexturedPei,
    SmoothPeiHighTemp,
    CoolPlateSuperTack,
    EngineeringPlate,
}

impl BuildPlate {
    pub const ALL: [Self; 4] = [
        Self::TexturedPei,
        Self::SmoothPeiHighTemp,
        Self::CoolPlateSuperTack,
        Self::EngineeringPlate,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::TexturedPei => "Textured PEI Plate (P1S Stock)",
            Self::SmoothPeiHighTemp => "Smooth PEI / High-Temp Plate",
            Self::CoolPlateSuperTack => "Cool Plate / SuperTack",
            Self::EngineeringPlate => "Engineering Plate (w/ Glue Release)",
        }
    }

    pub fn slicer_curr_bed_type(self) -> &'static str {
        match self {
            Self::TexturedPei => "Textured PEI Plate",
            Self::SmoothPeiHighTemp => "High Temp Plate",
            Self::CoolPlateSuperTack => "Cool Plate",
            Self::EngineeringPlate => "Engineering Plate",
        }
    }
}

impl fmt::Display for BuildPlate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FilamentType {
    PlaBasic,
    PlaTough,
    PlaSilk,
    Petg,
    Pctg,
    Abs,
    Asa,
    Tpu95A,
    TpuSoft,
}

impl FilamentType {
    pub const ALL: [Self; 9] = [
        Self::PlaBasic,
        Self::PlaTough,
        Self::PlaSilk,
        Self::Petg,
        Self::Pctg,
        Self::Abs,
        Self::Asa,
        Self::Tpu95A,
        Self::TpuSoft,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::PlaBasic => "PLA / PLA Matte",
            Self::PlaTough => "PLA+ / Tough PLA",
            Self::PlaSilk => "PLA Silk (High Gloss)",
            Self::Petg => "PETG",
            Self::Pctg => "PCTG (High Impact)",
            Self::Abs => "ABS (Enclosed P1S)",
            Self::Asa => "ASA (UV / Weatherproof)",
            Self::Tpu95A => "TPU 95A (Flexible)",
            Self::TpuSoft => "TPU 85A-90A (Soft Flexible)",
        }
    }

    pub fn slicer_filament_type_tag(self) -> &'static str {
        match self {
            Self::PlaBasic | Self::PlaTough => "PLA",
            Self::PlaSilk => "PLA",
            Self::Petg => "PETG",
            Self::Pctg => "PCTG",
            Self::Abs => "ABS",
            Self::Asa => "ASA",
            Self::Tpu95A | Self::TpuSoft => "TPU",
        }
    }

    pub fn base_filament_inherit_name(self) -> &'static str {
        match self {
            Self::PlaBasic => "Bambu PLA Basic @BBL X1C",
            Self::PlaTough => "Bambu PLA Tough @BBL X1C",
            Self::PlaSilk => "Bambu PLA Silk @BBL X1C",
            Self::Petg => "Bambu PETG Basic @BBL X1C",
            Self::Pctg => "Generic PCTG",
            Self::Abs => "Bambu ABS @BBL X1C",
            Self::Asa => "Bambu ASA @BBL X1C",
            Self::Tpu95A | Self::TpuSoft => "Bambu TPU 95A @BBL X1C",
        }
    }

    pub fn is_tpu(self) -> bool {
        matches!(self, Self::Tpu95A | Self::TpuSoft)
    }

    pub fn is_high_temp_warping(self) -> bool {
        matches!(self, Self::Abs | Self::Asa)
    }

    pub fn is_pla_family(self) -> bool {
        matches!(self, Self::PlaBasic | Self::PlaTough | Self::PlaSilk)
    }

    /// Critical self-supporting overhang angle (from vertical, degrees) on P1S with active cooling.
    pub fn critical_overhang_deg(self) -> f32 {
        match self {
            Self::PlaBasic | Self::PlaTough => 48.0,
            Self::PlaSilk => 40.0, // Silk curls upwards rapidly on steep overhangs
            Self::Petg | Self::Pctg => 40.0,
            Self::Abs | Self::Asa => 38.0, // Low fan required inside enclosed chamber
            Self::Tpu95A | Self::TpuSoft => 42.0,
        }
    }
}

impl fmt::Display for FilamentType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FeedRoute {
    AmsSlot,
    CrealityDryerToAms,
    CrealityDryerDirectBypass,
}

impl FeedRoute {
    pub const ALL: [Self; 3] = [
        Self::AmsSlot,
        Self::CrealityDryerToAms,
        Self::CrealityDryerDirectBypass,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::AmsSlot => "Bambu AMS (Direct Slot 1-4)",
            Self::CrealityDryerToAms => "Pre-Dry in Creality Dryer -> AMS",
            Self::CrealityDryerDirectBypass => "Creality Dryer -> Rear PTFE (Bypass AMS)",
        }
    }
}

impl fmt::Display for FeedRoute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PrintIntent {
    Balanced,
    StructuralStrength,
    FineDetailSurface,
    MinimalSupports,
    FastDraft,
}

impl PrintIntent {
    pub const ALL: [Self; 5] = [
        Self::Balanced,
        Self::StructuralStrength,
        Self::FineDetailSurface,
        Self::MinimalSupports,
        Self::FastDraft,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Balanced => "Balanced (Quality + Speed)",
            Self::StructuralStrength => "Max Structural Strength (Load-Aware)",
            Self::FineDetailSurface => "Fine Detail & Surface Finish",
            Self::MinimalSupports => "Minimal Supports & Clean Overhangs",
            Self::FastDraft => "Fast Prototype / Draft",
        }
    }
}

impl fmt::Display for PrintIntent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrealityDryerPlan {
    pub drying_temp_c: u16,
    pub pre_dry_hours: f32,
    pub target_rh_percent: u8,
    pub active_feed_while_printing: bool,
    pub effective_route: FeedRoute,
    pub route_overridden_for_safety: bool,
    pub ams_compatible: bool,
    pub instructions: Vec<String>,
}

impl CrealityDryerPlan {
    pub fn build(filament: FilamentType, requested_route: FeedRoute) -> Self {
        let spec = crate::brand_specs::default_brand_for_material(filament);
        Self::build_for_brand(&spec, requested_route)
    }

    pub fn build_for_brand(spec: &crate::brand_specs::FilamentBrandSpec, requested_route: FeedRoute) -> Self {
        let mut base = match spec.material {
            FilamentType::PlaBasic | FilamentType::PlaTough | FilamentType::PlaSilk => {
                let mut instructions = vec![
                    format!(
                        "Creality Dryer ({} {}): {}-{}°C for {:.0}-{:.0} hours if RH > 25% (do not exceed {}°C or PLA softens on the spool).",
                        spec.brand,
                        spec.line,
                        spec.drying_temp_c[0],
                        spec.drying_temp_c[1],
                        spec.drying_hours[0],
                        spec.drying_hours[1],
                        spec.softening_temp_c.saturating_sub(3)
                    ),
                    "AMS Safe: Keep silica desiccant pods fresh (<20% RH inside AMS). Use plastic rim rings on cardboard spools."
                        .to_string(),
                ];
                if spec.material == FilamentType::PlaSilk {
                    instructions.push(
                        "PLA Silk foams/pops easily with moisture; pre-drying yields mirror-like gloss."
                            .to_string(),
                    );
                }
                Self {
                    drying_temp_c: spec.drying_temp_c[1],
                    pre_dry_hours: spec.drying_hours[0],
                    target_rh_percent: 20,
                    active_feed_while_printing: requested_route == FeedRoute::CrealityDryerDirectBypass,
                    effective_route: requested_route,
                    route_overridden_for_safety: false,
                    ams_compatible: true,
                    instructions,
                }
            }
            FilamentType::Petg | FilamentType::Pctg => {
                let effective = if requested_route == FeedRoute::AmsSlot {
                    FeedRoute::CrealityDryerToAms
                } else {
                    requested_route
                };
                Self {
                    drying_temp_c: spec.drying_temp_c[1],
                    pre_dry_hours: spec.drying_hours[0],
                    target_rh_percent: 15,
                    active_feed_while_printing: effective == FeedRoute::CrealityDryerDirectBypass,
                    effective_route: effective,
                    route_overridden_for_safety: false,
                    ams_compatible: true,
                    instructions: vec![
                        format!(
                            "Creality Dryer ({} {}): Pre-dry at {}-{}°C for {:.0}-{:.0} hours until RH <= 15% (eliminates moisture popping/pits and stringing).",
                            spec.brand,
                            spec.line,
                            spec.drying_temp_c[0],
                            spec.drying_temp_c[1],
                            spec.drying_hours[0],
                            spec.drying_hours[1]
                        ),
                        "Transfer to sealed AMS with fresh desiccant, OR feed live from Creality Dryer PTFE outlet on long humid runs.".to_string(),
                    ],
                }
            }
            FilamentType::Abs | FilamentType::Asa => Self {
                drying_temp_c: spec.drying_temp_c[1],
                pre_dry_hours: spec.drying_hours[0],
                target_rh_percent: 15,
                active_feed_while_printing: requested_route == FeedRoute::CrealityDryerDirectBypass,
                effective_route: requested_route,
                route_overridden_for_safety: false,
                ams_compatible: true,
                instructions: vec![
                    format!(
                        "Creality Dryer ({} {}): {}-{}°C for {:.0}-{:.0} hours to prevent steam bubbles and weak layer bonding.",
                        spec.brand,
                        spec.line,
                        spec.drying_temp_c[0],
                        spec.drying_temp_c[1],
                        spec.drying_hours[0],
                        spec.drying_hours[1]
                    ),
                    "AMS Safe: Keep P1S front door & top glass CLOSED to retain chamber heat.".to_string(),
                ],
            },
            FilamentType::Tpu95A | FilamentType::TpuSoft => {
                let overridden = requested_route != FeedRoute::CrealityDryerDirectBypass;
                let mut instructions = vec![
                    "CRITICAL AMS INTERLOCK: Standard TPU 85A-95A WILL jam Bambu AMS internal hub gears! Disconnect AMS PTFE at rear coupler (or Y-splitter) and feed directly from the Creality Filament Dryer into the P1S extruder."
                        .to_string(),
                    format!(
                        "Creality Dryer ({} {}): Pre-dry at {}-{}°C for {:.0}-{:.0} hours AND keep Creality Dryer running while actively printing.",
                        spec.brand,
                        spec.line,
                        spec.drying_temp_c[0],
                        spec.drying_temp_c[1],
                        spec.drying_hours[0],
                        spec.drying_hours[1]
                    ),
                ];
                if spec.material == FilamentType::TpuSoft {
                    instructions.push(
                        "For 85A-90A Soft TPU: Mount Creality Dryer elevated or right beside P1S rear inlet to minimize PTFE drag."
                            .to_string(),
                    );
                }
                Self {
                    drying_temp_c: spec.drying_temp_c[1],
                    pre_dry_hours: spec.drying_hours[0],
                    target_rh_percent: 12,
                    active_feed_while_printing: true,
                    effective_route: FeedRoute::CrealityDryerDirectBypass,
                    route_overridden_for_safety: overridden,
                    ams_compatible: false,
                    instructions,
                }
            }
        };
        if !spec.brand_notes.is_empty() {
            base.instructions.push(format!("Brand Spec Note: {}", spec.brand_notes));
        }
        base
    }
}

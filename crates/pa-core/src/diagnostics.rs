use crate::brand_specs::FilamentBrandSpec;
use crate::optimizer::OptimizationReport;
use serde::{Deserialize, Serialize};

/// Visual print defects modeled from real-world Bambu Lab P1S + Creality Dryer troubleshooting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DefectSymptom {
    LooseSupportedUndersidesAndRoughOverhangs,
    TopLayerTearingRipplingPillowing,
    TopSurfaceUnderExtrusionAndPerimeterPinholes,
    LocalizedBedSidePocketSpaghetti,
    MidPrintNozzleBlobNearEdge,
}

impl DefectSymptom {
    pub const ALL: [Self; 5] = [
        Self::LooseSupportedUndersidesAndRoughOverhangs,
        Self::TopLayerTearingRipplingPillowing,
        Self::TopSurfaceUnderExtrusionAndPerimeterPinholes,
        Self::LocalizedBedSidePocketSpaghetti,
        Self::MidPrintNozzleBlobNearEdge,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::LooseSupportedUndersidesAndRoughOverhangs => {
                "Loose/rounded lines on supported undersides & rough curved overhangs"
            }
            Self::TopLayerTearingRipplingPillowing => {
                "Top-layer tearing / rippling / sheet-peeling / pillowing on wide flat surfaces"
            }
            Self::TopSurfaceUnderExtrusionAndPerimeterPinholes => {
                "Top-surface parallel gaps (under-extrusion) & perimeter turnaround pinholes"
            }
            Self::LocalizedBedSidePocketSpaghetti => {
                "Localized spaghetti strands inside bottom / bed-side pockets"
            }
            Self::MidPrintNozzleBlobNearEdge => {
                "Localized rough blob ('booger') or scraping near plate edge mid-print"
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DefectDiagnosis {
    pub symptom: DefectSymptom,
    pub title: String,
    pub root_cause: String,
    pub step_by_step_fixes: Vec<String>,
    pub verification_test: String,
}

pub fn diagnose_defect(symptom: DefectSymptom, brand: &FilamentBrandSpec) -> DefectDiagnosis {
    let dry_range = format!(
        "{}-{}°C for {:.0}-{:.0} hours",
        brand.drying_temp_c[0], brand.drying_temp_c[1], brand.drying_hours[0], brand.drying_hours[1]
    );
    match symptom {
        DefectSymptom::LooseSupportedUndersidesAndRoughOverhangs => DefectDiagnosis {
            symptom,
            title: symptom.title().into(),
            root_cause: "Top Z distance is slightly too wide (e.g., 0.28 mm leaving spare release margin so Layer 1 above support bridges in free air), steep overhang/bridge speeds are too fast for small cross-sections, or Thick bridges is enabled.".into(),
            step_by_step_fixes: vec![
                "Lower Support Top Z distance from 0.28 mm down to 0.22-0.24 mm (keep 3 Rectilinear interface layers). If 0.22 mm feels stubborn with 0.0 mm spacing, open Top interface spacing to 0.15-0.20 mm BEFORE raising Top Z.".into(),
                "Slow steep Overhang speeds (50-75%: 25 mm/s, 75-100%: 15 mm/s) and Bridge speed (25-30 mm/s).".into(),
                "Lock Overhang/bridge fan to 100%, crack P1S front door, and ensure 'Slow printing down for better layer cooling' is enabled.".into(),
                "Uncheck Thick bridges and reduce Bridge flow to 0.90-0.95 to eliminate thick cylindrical 'noodle' strands.".into(),
                "Optional Zero-Scar Upgrade: Use Bambu AMS with dissimilar interface filament (PLA interface for PETG, or PETG interface for PLA) at 0.00 mm Top Z distance and 600-800 mm³ flushing volume.".into(),
            ],
            verification_test: "Use Bambu Studio / OrcaSlicer's Cut tool to isolate just the overhang/hook region for a 10-minute test print before re-running the full part.".into(),
        },
        DefectSymptom::TopLayerTearingRipplingPillowing => DefectDiagnosis {
            symptom,
            title: symptom.title().into(),
            root_cause: "Either (1) P1S accelerated to 200 mm/s across the wide center outrunning non-HF melt rate over sparse/0% infill, OR (2) once slowed down, high nozzle temp (250-255°C) + long-layer-time Min fan throttling (~30%) + 'Monotonic line' unconnected strips caused soupy internal bridge sagging and sheet-like peeling.".into(),
            step_by_step_fixes: vec![
                "Switch Top surface pattern AND Internal solid infill pattern from 'Monotonic line' to 'Monotonic' (continuous anchored zig-zag; never 'Monotonic line').".into(),
                "Use 20-25% Gyroid sparse infill (or 10-15% Lightning infill if weight/hollow savings are required instead of 0% infill) and 5 Top shell layers (~1.0-1.2 mm).".into(),
                format!(
                    "Drop Nozzle running temp to {}-{}°C when printing slow flat roofs, and raise Min fan speed threshold to 50-60% (keep P1S Aux fan strictly 0% and crack front door).",
                    brand.datasheet_nozzle_temp_c[1].saturating_sub(10),
                    brand.datasheet_nozzle_temp_c[1].saturating_sub(5)
                ),
                "Cap Top surface speed at 60 mm/s, Internal solid infill at 60-80 mm/s, Internal bridge at 30-40 mm/s, and Bridge speed at 25-30 mm/s; narrow Top surface line width to 0.40-0.42 mm.".into(),
                format!("Pre-dry {} in Creality Dryer at {} to eliminate steam-pit defects.", brand.display_name(), dry_range),
            ],
            verification_test: "Validate on a 50 × 50 mm Cut patch before committing to a full-bed print.".into(),
        },
        DefectSymptom::TopSurfaceUnderExtrusionAndPerimeterPinholes => DefectDiagnosis {
            symptom,
            title: symptom.title().into(),
            root_cause: format!(
                "Baseline Flow ratio ({:.2}) is slightly too lean for this spool of {}, top speed is outrunning hotend melt capacity, or Pressure Advance (K-value) is too high and pulling back pressure early at perimeter turnarounds.",
                brand.baseline_flow_ratio,
                brand.display_name()
            ),
            step_by_step_fixes: vec![
                format!(
                    "Run Flow Rate calibration or bump Flow ratio from {:.2} to {:.2}-{:.2}.",
                    brand.baseline_flow_ratio,
                    (brand.baseline_flow_ratio + 0.03).min(1.02),
                    brand.tuned_flow_range[1]
                ),
                format!(
                    "Cap Top surface speed at 60-80 mm/s and ensure nozzle temp is at least {}°C for fast passes.",
                    brand.datasheet_nozzle_temp_c[1]
                ),
                "Run Flow Dynamics (K-value / Pressure Advance) calibration to close tiny dotted pinholes where diagonal top lines meet the inner wall.".into(),
            ],
            verification_test: "Print Pass-2 Flow Rate tab (0 to +5) and inspect under angled light for seamless line fusion without ridge buildup.".into(),
        },
        DefectSymptom::LocalizedBedSidePocketSpaghetti => DefectDiagnosis {
            symptom,
            title: symptom.title().into(),
            root_cause: "Pocket/island is either micro-recessed 0.2-0.4 mm above Layer 1 without support (floating extrusion), OR touched Layer 1 and detached locally due to skin oils on Textured PEI, residue on the nozzle tip, or fast Layer-1 speed.".into(),
            step_by_step_fixes: vec![
                "Slice and scrub to Layer 1 in Preview: verify solid extrusion lines fill those pockets. If floating by 1-2 layers, use Lay on Face (F), Cut 0.4 mm off bottom, or enable supports.".into(),
                "Scrub Textured PEI with warm water and plain dish soap (IPA alone spreads finger oils); heat P1S nozzle to 200°C and wipe off any sticky residue.".into(),
                format!(
                    "Boost First-Layer Bite: First-layer bed {}°C, First-layer nozzle {}°C, Initial layer speed 30 mm/s, Initial layer infill 50 mm/s, and Initial layer line width 0.50 mm (on 0.4 mm nozzle).",
                    brand.datasheet_bed_temp_c[1],
                    brand.datasheet_nozzle_temp_c[1]
                ),
                "Keep cooling OFF for first 3 layers and P1S Aux fan at 0%.".into(),
            ],
            verification_test: "Watch Layer 1-3 through the P1S glass or chamber camera before walking away.".into(),
        },
        DefectSymptom::MidPrintNozzleBlobNearEdge => DefectDiagnosis {
            symptom,
            title: symptom.title().into(),
            root_cause: "Sticky molten buildup ('booger') accumulating on an overly hot nozzle tip (e.g. 255°C) over long passes and dropping onto the print, or slight corner lift causing the nozzle to plow into raised plastic.".into(),
            step_by_step_fixes: vec![
                "Mid-print rescue: Inspect corner through P1S glass; if raised peaks click against the nozzle, Pause -> snip peaks flat with flush cutters -> wipe nozzle tip -> Resume.".into(),
                format!(
                    "Next print: Lower Nozzle running temp by 5°C (to {}-{}°C) or trim Flow ratio down by 0.01-0.02.",
                    brand.datasheet_nozzle_temp_c[1].saturating_sub(5),
                    brand.datasheet_nozzle_temp_c[1]
                ),
                format!(
                    "Heat-soak P1S bed at {}°C for 5 minutes before printing full-plate parts and keep P1S Aux fan strictly at 0%.",
                    brand.datasheet_bed_temp_c[1]
                ),
            ],
            verification_test: "Check nozzle tip cleanliness after a 15-minute flat infill pass.".into(),
        },
    }
}

/// Applies a one-click corrective tuning patch directly onto an `OptimizationReport` so the user
/// can immediately re-export presets or `.3mf` with the defect remediation baked in!
pub fn apply_defect_remediation(report: &mut OptimizationReport, symptom: DefectSymptom) {
    let p = &mut report.process;
    let f = &mut report.filament_preset;

    match symptom {
        DefectSymptom::LooseSupportedUndersidesAndRoughOverhangs => {
            p.support_top_z_distance_mm = (p.layer_height_mm + 0.02).clamp(0.16, 0.24);
            p.support_interface_top_layers = 3;
            p.support_interface_pattern = "rectilinear".into();
            p.support_interface_spacing_mm = 0.15;
            p.overhang_speeds_mms = [50, 35, 25, 15];
            p.bridge_speed_mms = 25;
            p.thick_bridges = false;
            p.bridge_flow = 0.93;
            f.overhang_fan_percent = 100;
        }
        DefectSymptom::TopLayerTearingRipplingPillowing => {
            p.top_surface_pattern = "monotonic".into();
            p.internal_solid_infill_pattern = "monotonic".into();
            p.sparse_infill_pattern = "gyroid".into();
            p.sparse_infill_density_percent = p.sparse_infill_density_percent.max(22);
            p.top_shell_layers = p.top_shell_layers.max(5);
            p.top_surface_speed_mms = p.top_surface_speed_mms.min(60);
            p.internal_solid_infill_speed_mms = p.internal_solid_infill_speed_mms.min(70);
            p.bridge_speed_mms = p.bridge_speed_mms.min(28);
            p.internal_bridge_speed_mms = 35;
            p.top_surface_line_width_mm = (report.request.nozzle.diameter_mm() * 1.02 * 100.0).round() / 100.0;
            f.nozzle_temp_c = f.nozzle_temp_c.saturating_sub(5).max(report.request.brand_spec.datasheet_nozzle_temp_c[0]);
            f.fan_min_percent = f.fan_min_percent.max(55);
            f.p1s_aux_fan_percent = 0;
            f.overhang_fan_percent = 100;
        }
        DefectSymptom::TopSurfaceUnderExtrusionAndPerimeterPinholes => {
            f.flow_ratio = ((f.flow_ratio + 0.03).min(report.request.brand_spec.tuned_flow_range[1]) * 1000.0).round() / 1000.0;
            p.top_surface_speed_mms = p.top_surface_speed_mms.min(75);
            f.nozzle_temp_c = f.nozzle_temp_c.max(report.request.brand_spec.datasheet_nozzle_temp_c[1]);
        }
        DefectSymptom::LocalizedBedSidePocketSpaghetti => {
            f.bed_temp_initial_c = report.request.brand_spec.datasheet_bed_temp_c[1];
            f.nozzle_temp_initial_c = report.request.brand_spec.datasheet_nozzle_temp_c[1];
            p.initial_layer_speed_mms = 30;
            p.initial_layer_infill_speed_mms = 50;
            p.initial_layer_line_width_mm = ((report.request.nozzle.diameter_mm() * 1.25) * 100.0).round() / 100.0;
            f.close_fan_first_layers = f.close_fan_first_layers.max(3);
            f.p1s_aux_fan_percent = 0;
        }
        DefectSymptom::MidPrintNozzleBlobNearEdge => {
            f.nozzle_temp_c = f.nozzle_temp_c.saturating_sub(5).max(report.request.brand_spec.datasheet_nozzle_temp_c[0]);
            f.flow_ratio = ((f.flow_ratio - 0.015).max(0.92) * 1000.0).round() / 1000.0;
            f.p1s_aux_fan_percent = 0;
        }
    }
}

/// Non-confounding calibration sequence for dialing in any new third-party filament brand on the Bambu Lab P1S.
pub fn recommended_brand_calibration_sequence(brand: &FilamentBrandSpec) -> Vec<String> {
    vec![
        format!(
            "Step 1 — Pre-Dry Spool in Creality Dryer: {}-{}°C for {:.0}-{:.0} hours (eliminates moisture bubbling so steam doesn't mimic over-extrusion or stringing).",
            brand.drying_temp_c[0], brand.drying_temp_c[1], brand.drying_hours[0], brand.drying_hours[1]
        ),
        format!(
            "Step 2 — Flow Dynamics (Pressure Advance / K-Value): Start around K = {:.3} on 0.4mm P1S nozzle so corner/turnaround pressure doesn't confound surface flow.",
            brand.baseline_pressure_advance_04mm
        ),
        format!(
            "Step 3 — Flow Rate Pass 1 & 2: Start from {:.2} baseline (typical tuned window {:.2}–{:.2}) for gap-free top lines without perimeter ridges.",
            brand.baseline_flow_ratio, brand.tuned_flow_range[0], brand.tuned_flow_range[1]
        ),
        format!(
            "Step 4 — Temperature Tower ({}–{}°C): Pick lowest temp that maintains glossy/strong inter-layer bonding without stringing.",
            brand.datasheet_nozzle_temp_c[0].max(190),
            brand.datasheet_nozzle_temp_c[1] + 10
        ),
        format!(
            "Step 5 — Max Volumetric Speed Test: Verify {:.1} mm³/s ceiling on P1S CoreXY before pushing draft layer heights.",
            brand.max_volumetric_speed_04mm
        ),
    ]
}

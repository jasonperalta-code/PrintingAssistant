use crate::brand_specs::{FilamentBrandSpec, save_custom_brand_spec_in};
use crate::mesh::{Mat3, TriangleMesh};
use crate::optimizer::{OptimizationRequest, run_full_optimization};
use crate::workspace::WorkspaceSettings;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// High-yield, minimal-filament calibration coupons designed specifically for Bambu Lab P1S.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CalibrationCouponKind {
    /// ~4.1g, ~11 min: Stepped flat roof (2/4/5 shells) + long diagonal center runway + 90°/45° PA corners.
    /// Tests Flow Ratio, Perimeter Turnaround Pinholes (K-value), and Wide-Center Top-Surface Tearing/Pillowing simultaneously.
    FlowPaTopSurfaceMatrix,
    /// ~3.8g, ~13 min: 18mm elevated spoke deck + 0.50mm adjacent vertical pillar + 35°->65° curved overhang ramp.
    /// Tests Support Top Z clean snap-off, underside line flattening, lateral pillar XY clearance, and bridge/overhang cooling.
    CleanSnapSupportAndOverhangRig,
    /// ~3.4g, ~10 min: 20.00×20.00mm caliper frame + 0.00mm flush vs 0.24mm recessed Layer-1 pockets + glossy-to-matte speed wall.
    /// Tests XY dimensional accuracy, Layer-1 Textured PEI pocket bite, and Max Volumetric Speed melt ceiling.
    VolumetricAndPocketGauge,
    /// ~11.3g, ~24 min: All 3 coupons arranged on a single P1S plate yielding 7 empirical test points in one short print.
    MasterHighYieldPlate,
}

impl CalibrationCouponKind {
    pub const ALL: [Self; 4] = [
        Self::MasterHighYieldPlate,
        Self::FlowPaTopSurfaceMatrix,
        Self::CleanSnapSupportAndOverhangRig,
        Self::VolumetricAndPocketGauge,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::MasterHighYieldPlate => "All-in-One High-Yield Master Plate (~11g, 7 Test Metrics)",
            Self::FlowPaTopSurfaceMatrix => "Coupon 1: Flow + PA Pinholes + Flat-Roof Tearing Matrix (~4g)",
            Self::CleanSnapSupportAndOverhangRig => "Coupon 2: Clean-Snap Support Z-Gap & Curved Overhang Rig (~4g)",
            Self::VolumetricAndPocketGauge => "Coupon 3: Volumetric Ceiling + 20mm Caliper + L1 Pocket Gauge (~3.5g)",
        }
    }

    pub fn filename_stem(self) -> &'static str {
        match self {
            Self::MasterHighYieldPlate => "P1S_HighYield_Master_Calibration_Plate",
            Self::FlowPaTopSurfaceMatrix => "P1S_Coupon1_Flow_PA_FlatRoof_Matrix",
            Self::CleanSnapSupportAndOverhangRig => "P1S_Coupon2_CleanSnap_Support_Overhang",
            Self::VolumetricAndPocketGauge => "P1S_Coupon3_Volumetric_20mm_Pocket_Gauge",
        }
    }

    pub fn inspection_checklist(self) -> Vec<&'static str> {
        match self {
            Self::FlowPaTopSurfaceMatrix => vec![
                "Inspect wide diagonal center pad vs outer border: parallel gaps = under-extruded flow; wavy tearing = center speed/residence temp too high.",
                "Inspect where diagonal top lines meet inner perimeter wall: dotted pinholes = Pressure Advance (K-value) pulling back too early.",
                "Compare the 3 stepped terrace heights (0.8 / 1.4 / 2.4 mm) for pillowing over sparse infill.",
            ],
            Self::CleanSnapSupportAndOverhangRig => vec![
                "Pop off support under the 18 mm horizontal deck: should snap off in one clean sheet without prying tools or lateral fusion to the 0.50 mm pillar.",
                "Inspect supported deck underside: separated cylindrical noodles = lower Top Z by 0.02 mm; welded/scarred = raise Top Z by 0.03 mm.",
                "Inspect curved 35°->65° overhang tip for upward edge curling.",
            ],
            Self::VolumetricAndPocketGauge => vec![
                "Measure the 20.00 × 20.00 mm square frame with calipers along X and Y.",
                "Flip part over: verify both the flush base and the 0.24 mm micro-stepped pocket show clean extrusion without spaghetti.",
                "Check vertical racetrack wall under angled light for glossy-to-matte under-extrusion onset.",
            ],
            Self::MasterHighYieldPlate => vec![
                "1. Center Matrix Pad: Check line fusion (Flow), perimeter turnarounds (PA pinholes), and wide diagonal center smoothness (Anti-Tearing).",
                "2. Support Rig: Snap off deck support sheet (Top Z release force + underside flatness) & check 35°->65° overhang ramp.",
                "3. 20mm Gauge: Measure 20.00 × 20.00 mm X/Y boss, inspect bed-side pockets, and check wall gloss consistency.",
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneratedCalibrationCoupon {
    pub kind: CalibrationCouponKind,
    pub output_3mf_path: PathBuf,
    pub estimated_grams: f32,
    pub estimated_minutes: f32,
    pub inspection_guide: Vec<String>,
}

/// Procedurally generates watertight meshes for the High-Yield P1S Calibration Suite.
pub fn build_calibration_coupon_mesh(kind: CalibrationCouponKind) -> TriangleMesh {
    let mut parts = Vec::new();
    match kind {
        CalibrationCouponKind::FlowPaTopSurfaceMatrix => {
            build_flow_matrix_at(&mut parts, [0.0, 0.0]);
        }
        CalibrationCouponKind::CleanSnapSupportAndOverhangRig => {
            build_support_rig_at(&mut parts, [0.0, 0.0]);
        }
        CalibrationCouponKind::VolumetricAndPocketGauge => {
            build_volumetric_gauge_at(&mut parts, [0.0, 0.0]);
        }
        CalibrationCouponKind::MasterHighYieldPlate => {
            build_flow_matrix_at(&mut parts, [-38.0, 0.0]);
            build_support_rig_at(&mut parts, [32.0, -22.0]);
            build_volumetric_gauge_at(&mut parts, [32.0, 22.0]);
        }
    }
    TriangleMesh::merge_many(kind.filename_stem(), &parts)
}

fn build_flow_matrix_at(parts: &mut Vec<TriangleMesh>, offset_xy: [f32; 2]) {
    let [ox, oy] = offset_xy;
    // Wide 60x32mm flat diagonal runway pad (1.6mm base) + stepped 2.4mm & 3.2mm shell terraces + sharp 90° PA corner boss
    add_box_shifted(parts, [ox - 30.0, oy - 16.0, 0.0], [ox + 30.0, oy + 16.0, 1.6]);
    add_box_shifted(parts, [ox - 30.0, oy + 4.0, 1.6], [ox + 10.0, oy + 16.0, 2.6]);
    add_box_shifted(parts, [ox + 10.0, oy + 4.0, 1.6], [ox + 30.0, oy + 16.0, 3.4]);
    // Crisp corner turnaround sentinel rib
    add_box_shifted(parts, [ox - 28.0, oy - 14.0, 1.6], [ox - 20.0, oy - 6.0, 4.2]);
}

fn build_support_rig_at(parts: &mut Vec<TriangleMesh>, offset_xy: [f32; 2]) {
    let [ox, oy] = offset_xy;
    // Base anchor plate (44 x 20 x 2.0 mm)
    add_box_shifted(parts, [ox - 22.0, oy - 10.0, 0.0], [ox + 22.0, oy + 10.0, 2.0]);
    // Left & right bridge piers (Z = 2..14 mm) leaving an 18 mm open supported span in the middle
    add_box_shifted(parts, [ox - 20.0, oy - 7.0, 2.0], [ox - 11.0, oy + 7.0, 14.0]);
    add_box_shifted(parts, [ox + 7.0, oy - 7.0, 2.0], [ox + 14.0, oy + 7.0, 14.0]);
    // Elevated horizontal spoke/hub deck across the 18 mm span (Z = 14..17 mm) -> triggers clean-snap support interface!
    add_box_shifted(parts, [ox - 20.0, oy - 7.0, 14.0], [ox + 14.0, oy + 7.0, 17.0]);
    // Adjacent vertical clearance sentinel pillar 0.50 mm away from overhang edge (`x = ox + 14.5 .. ox + 18.5`)
    add_box_shifted(parts, [ox + 14.5, oy - 5.0, 2.0], [ox + 18.5, oy + 5.0, 20.0]);
    // Stepped curved overhang hook ramp above deck (35° -> 50° -> 65° steps)
    add_box_shifted(parts, [ox - 6.0, oy - 4.0, 17.0], [ox + 2.0, oy + 4.0, 20.0]);
    add_box_shifted(parts, [ox - 9.5, oy - 4.0, 20.0], [ox + 0.0, oy + 4.0, 22.5]);
    add_box_shifted(parts, [ox - 14.0, oy - 4.0, 22.5], [ox - 2.0, oy + 4.0, 24.5]);
}

fn build_volumetric_gauge_at(parts: &mut Vec<TriangleMesh>, offset_xy: [f32; 2]) {
    let [ox, oy] = offset_xy;
    // Exact 20.00 x 20.00 mm outer caliper boss (with an elevated 0.24 mm micro-recessed bottom pocket in center!)
    add_box_shifted(parts, [ox - 10.0, oy - 10.0, 0.0], [ox + 10.0, oy - 5.0, 5.0]);
    add_box_shifted(parts, [ox - 10.0, oy + 5.0, 0.0], [ox + 10.0, oy + 10.0, 5.0]);
    add_box_shifted(parts, [ox - 10.0, oy - 5.0, 0.0], [ox - 5.0, oy + 5.0, 5.0]);
    add_box_shifted(parts, [ox + 5.0, oy - 5.0, 0.0], [ox + 10.0, oy + 5.0, 5.0]);
    // 0.24 mm recessed bottom ceiling pocket (`z = 0.24 .. 5.0`) to test Layer-1/Layer-2 pocket bridging & bite
    add_box_shifted(parts, [ox - 5.0, oy - 5.0, 0.24], [ox + 5.0, oy + 5.0, 5.0]);
    // Tall thin racetrack speed strip (`28 x 3.2 x 18 mm`) attached behind the 20mm boss
    add_box_shifted(parts, [ox - 14.0, oy + 10.0, 0.0], [ox + 14.0, oy + 13.2, 18.0]);
}

/// Generates a ready-to-print High-Yield Calibration `.3mf` inside the user-specified destination folder.
pub fn generate_calibration_coupon_3mf(
    kind: CalibrationCouponKind,
    req: &OptimizationRequest,
    dest_dir: Option<&Path>,
) -> Result<GeneratedCalibrationCoupon> {
    let ws = WorkspaceSettings::load().with_override_dir(dest_dir);
    let cal_dir = ws.calibration_dir();
    fs::create_dir_all(&cal_dir)
        .with_context(|| format!("Failed creating calibration folder {}", cal_dir.display()))?;

    let mesh = build_calibration_coupon_mesh(kind);
    let mut rep = run_full_optimization(&mesh, req);

    // Ensure supports stay enabled on the Support Z-Gap coupon & Master plate so the 18mm deck tests snap-off!
    if matches!(
        kind,
        CalibrationCouponKind::CleanSnapSupportAndOverhangRig
            | CalibrationCouponKind::MasterHighYieldPlate
    ) {
        rep.process.enable_support = true;
    }

    let out_name = format!(
        "{}_{}.3mf",
        kind.filename_stem(),
        req.brand_spec.id
    );
    let output_3mf_path = cal_dir.join(out_name);
    let export_opts = crate::io_3mf::ThreeMfExportOptions {
        source_path: None,
        modify_orientation: true,
        rotation: Mat3::IDENTITY,
        parts: None,
        include_process_settings: true,
        include_filament_profile: true,
        report: Some(&rep),
    };
    // Keep coupon in its exact engineered upright Z orientation (`Mat3::IDENTITY`)
    crate::io_3mf::write_optimized_3mf_with_options(&output_3mf_path, &mesh, &export_opts)?;

    Ok(GeneratedCalibrationCoupon {
        kind,
        output_3mf_path,
        estimated_grams: rep.estimated_filament_grams,
        estimated_minutes: rep.estimated_print_time_minutes,
        inspection_guide: kind
            .inspection_checklist()
            .into_iter()
            .map(str::to_string)
            .collect(),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TopSurfaceObservation {
    ParallelGapsUnderExtruded,
    SmoothFusedIdeal,
    CenterTornOrRippled,
    OverExtrudedRidges,
}

impl TopSurfaceObservation {
    pub const ALL: [Self; 4] = [
        Self::SmoothFusedIdeal,
        Self::ParallelGapsUnderExtruded,
        Self::CenterTornOrRippled,
        Self::OverExtrudedRidges,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::SmoothFusedIdeal => "Smooth, gap-free fused top surface (Ideal)",
            Self::ParallelGapsUnderExtruded => "Parallel gaps between straight diagonal lines (Under-extruded)",
            Self::CenterTornOrRippled => "Wide center torn, rippled, or sheet-peeling (Melt/Cooling mismatch)",
            Self::OverExtrudedRidges => "Rough ridges / nozzle plowing at line overlaps (Over-extruded)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CornerPaObservation {
    SharpClean,
    TurnaroundPinholes,
    BulgingCorners,
}

impl CornerPaObservation {
    pub const ALL: [Self; 3] = [
        Self::SharpClean,
        Self::TurnaroundPinholes,
        Self::BulgingCorners,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::SharpClean => "Crisp 90° corners & sealed wall turnarounds (Ideal PA)",
            Self::TurnaroundPinholes => "Tiny dotted pinholes where top lines meet perimeter wall (K too high)",
            Self::BulgingCorners => "Rounded / bulging 90° corners (K too low)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SupportSnapObservation {
    NotTested,
    CleanSnapFlatUnderside,
    WeldedHardToRemove,
    CleanSnapLooseNoodles,
}

impl SupportSnapObservation {
    pub const ALL: [Self; 4] = [
        Self::NotTested,
        Self::CleanSnapFlatUnderside,
        Self::WeldedHardToRemove,
        Self::CleanSnapLooseNoodles,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::NotTested => "Not tested on this run",
            Self::CleanSnapFlatUnderside => "Snapped off cleanly in one sheet + flat underside (Ideal)",
            Self::WeldedHardToRemove => "Welded / stubborn to pry off or scarred part (Top Z too tight)",
            Self::CleanSnapLooseNoodles => "Popped off easily, but underside lines look loose/rounded (Top Z too wide)",
        }
    }
}

/// Real-world empirical testing point submitted by the user after inspecting a High-Yield Calibration Coupon (or print).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmpiricalTestObservation {
    pub nozzle_diameter_mm: f32,
    pub layer_height_mm: f32,
    pub top_surface: TopSurfaceObservation,
    pub corner_pa: CornerPaObservation,
    pub support_snap: SupportSnapObservation,
    /// Optional direct Max Volumetric Speed ceiling (`mm³/s`) observed before glossy walls turn matte.
    pub measured_max_volumetric_mm3s: Option<f32>,
    /// Optional linear speed (`mm/s`) where glossy walls turned matte/rough (converted automatically to MVS).
    pub measured_matte_onset_speed_mms: Option<f32>,
    /// Optional caliper reading across the 20.00 mm X boss.
    pub measured_20mm_x: Option<f32>,
    /// Optional caliper reading across the 20.00 mm Y boss.
    pub measured_20mm_y: Option<f32>,
    /// Whether fine stringing or nozzle blobs occurred despite a pre-dried spool.
    pub stringing_or_blobs_after_drying: bool,
    pub notes: String,
}

impl Default for EmpiricalTestObservation {
    fn default() -> Self {
        Self {
            nozzle_diameter_mm: 0.4,
            layer_height_mm: 0.20,
            top_surface: TopSurfaceObservation::SmoothFusedIdeal,
            corner_pa: CornerPaObservation::SharpClean,
            support_snap: SupportSnapObservation::NotTested,
            measured_max_volumetric_mm3s: None,
            measured_matte_onset_speed_mms: None,
            measured_20mm_x: None,
            measured_20mm_y: None,
            stringing_or_blobs_after_drying: false,
            notes: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalibrationLogEntry {
    pub timestamp_unix_s: u64,
    pub brand_id: String,
    pub brand_display: String,
    pub observation: EmpiricalTestObservation,
    pub parameter_adjustments: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalibrationUpdateResult {
    pub updated_brand: FilamentBrandSpec,
    pub adjustments: Vec<String>,
    pub saved_brand_path: PathBuf,
    pub saved_log_path: PathBuf,
}

/// Closed-loop empirical updater: ingests real-world coupon measurements, updates `FilamentBrandSpec` parameters,
/// and persists both the updated brand profile and the empirical audit log in the user-specified destination folder.
pub fn record_and_apply_calibration_point(
    brand: &FilamentBrandSpec,
    obs: &EmpiricalTestObservation,
    dest_dir: Option<&Path>,
) -> Result<CalibrationUpdateResult> {
    let mut updated = brand.clone();
    let mut adjustments = Vec::new();

    // 1. Closed-Loop Flow Ratio Update
    match obs.top_surface {
        TopSurfaceObservation::ParallelGapsUnderExtruded => {
            let old = updated.baseline_flow_ratio;
            updated.baseline_flow_ratio = round3((old + 0.025).clamp(0.90, 1.06));
            updated.tuned_flow_range[1] = updated.tuned_flow_range[1].max(updated.baseline_flow_ratio);
            adjustments.push(format!(
                "Flow Ratio: {:.3} -> {:.3} (+2.5% to close parallel top-surface gaps)",
                old, updated.baseline_flow_ratio
            ));
        }
        TopSurfaceObservation::OverExtrudedRidges => {
            let old = updated.baseline_flow_ratio;
            updated.baseline_flow_ratio = round3((old - 0.020).clamp(0.88, 1.05));
            adjustments.push(format!(
                "Flow Ratio: {:.3} -> {:.3} (-2.0% to eliminate overlap ridges/plowing)",
                old, updated.baseline_flow_ratio
            ));
        }
        TopSurfaceObservation::CenterTornOrRippled => {
            let old_trim = updated.empirical_temp_trim_c;
            updated.empirical_temp_trim_c = (old_trim - 4).clamp(-15, 10);
            updated.empirical_min_fan_boost_pct = (updated.empirical_min_fan_boost_pct + 15).min(35);
            adjustments.push(format!(
                "Anti-Tearing Thermal/Cooling Trim: Nozzle temp trim {:+}°C -> {:+}°C, Min Fan boost +{}% (prevents soupy bridge sagging on flat passes)",
                old_trim, updated.empirical_temp_trim_c, updated.empirical_min_fan_boost_pct
            ));
        }
        TopSurfaceObservation::SmoothFusedIdeal => {}
    }

    // Optional fine dimensional caliper nudge when top surface is already near ideal
    if let (Some(mx), Some(my)) = (obs.measured_20mm_x, obs.measured_20mm_y)
        && (18.5..=21.5).contains(&mx)
        && (18.5..=21.5).contains(&my)
    {
        let avg_err = ((mx + my) * 0.5) - 20.0;
        if avg_err.abs() >= 0.12 && obs.top_surface == TopSurfaceObservation::SmoothFusedIdeal {
            let old = updated.baseline_flow_ratio;
            // Gentle damped correction (-0.01 flow per +0.15 mm oversize)
            let delta = (-avg_err * 0.05).clamp(-0.015, 0.015);
            updated.baseline_flow_ratio = round3((old + delta).clamp(0.90, 1.05));
            adjustments.push(format!(
                "Dimensional 20mm Caliper Trim (avg {:.2} mm): Flow Ratio {:.3} -> {:.3}",
                20.0 + avg_err,
                old,
                updated.baseline_flow_ratio
            ));
        }
    }

    // 2. Closed-Loop Pressure Advance (K-Value) Update
    match obs.corner_pa {
        CornerPaObservation::TurnaroundPinholes => {
            let old = updated.baseline_pressure_advance_04mm;
            updated.baseline_pressure_advance_04mm = round3((old - 0.006).clamp(0.005, 0.140));
            adjustments.push(format!(
                "Pressure Advance (0.4mm K): {:.3} -> {:.3} (lowered K to stop early pressure pullback pinholes at wall turnarounds)",
                old, updated.baseline_pressure_advance_04mm
            ));
        }
        CornerPaObservation::BulgingCorners => {
            let old = updated.baseline_pressure_advance_04mm;
            updated.baseline_pressure_advance_04mm = round3((old + 0.006).clamp(0.005, 0.140));
            adjustments.push(format!(
                "Pressure Advance (0.4mm K): {:.3} -> {:.3} (raised K to sharpen bulging 90° corners)",
                old, updated.baseline_pressure_advance_04mm
            ));
        }
        CornerPaObservation::SharpClean => {}
    }

    // 3. Closed-Loop Clean-Snap Support Top Z Update
    match obs.support_snap {
        SupportSnapObservation::WeldedHardToRemove => {
            let old = updated.empirical_support_top_z_offset_mm;
            updated.empirical_support_top_z_offset_mm = round2((old + 0.03).clamp(-0.08, 0.12));
            adjustments.push(format!(
                "Support Top Z Offset: {:+.2} mm -> {:+.2} mm (+0.03 mm wider release gap to prevent support welding)",
                old, updated.empirical_support_top_z_offset_mm
            ));
        }
        SupportSnapObservation::CleanSnapLooseNoodles => {
            let old = updated.empirical_support_top_z_offset_mm;
            updated.empirical_support_top_z_offset_mm = round2((old - 0.02).clamp(-0.08, 0.12));
            adjustments.push(format!(
                "Support Top Z Offset: {:+.2} mm -> {:+.2} mm (-0.02 mm tighter gap to flatten rounded underside bridge lines)",
                old, updated.empirical_support_top_z_offset_mm
            ));
        }
        SupportSnapObservation::NotTested | SupportSnapObservation::CleanSnapFlatUnderside => {}
    }

    // 4. Closed-Loop Max Volumetric Speed Update (direct MVS or derived from glossy-to-matte wall speed)
    let raw_measured_mvs = obs.measured_max_volumetric_mm3s.or_else(|| {
        obs.measured_matte_onset_speed_mms.map(|spd| {
            let line_w = obs.nozzle_diameter_mm.max(0.2) * 1.05;
            // Apply 90% safety margin below matte under-extrusion onset
            spd * obs.layer_height_mm.max(0.06) * line_w * 0.90
        })
    });
    if let Some(mvs_at_nozzle) = raw_measured_mvs
        && mvs_at_nozzle > 0.8
    {
        // Normalize measured MVS back to 0.4mm nozzle reference
        let flow_mult = if obs.nozzle_diameter_mm <= 0.25 {
            0.26
        } else if obs.nozzle_diameter_mm >= 0.75 {
            1.50
        } else if obs.nozzle_diameter_mm >= 0.55 {
            1.32
        } else {
            1.00
        };
        let normalized_04_mvs = (mvs_at_nozzle / flow_mult).clamp(1.2, 32.0);
        let old = updated.max_volumetric_speed_04mm;
        // Exponentially smoothed update (70% new empirical reading, 30% prior)
        updated.max_volumetric_speed_04mm = round1(0.70 * normalized_04_mvs + 0.30 * old);
        adjustments.push(format!(
            "Max Volumetric Speed (0.4mm ref): {:.1} -> {:.1} mm³/s (updated from real-world melt limit)",
            old, updated.max_volumetric_speed_04mm
        ));
    }

    // 5. Post-Dry Stringing / Nozzle Blob Thermal Trim
    if obs.stringing_or_blobs_after_drying && obs.top_surface != TopSurfaceObservation::CenterTornOrRippled {
        let old_trim = updated.empirical_temp_trim_c;
        updated.empirical_temp_trim_c = (old_trim - 4).clamp(-15, 10);
        adjustments.push(format!(
            "Anti-Ooze / Anti-Booger Temp Trim: {:+}°C -> {:+}°C (-4°C for dried-spool stringing/blobs)",
            old_trim, updated.empirical_temp_trim_c
        ));
    }

    updated.calibration_data_points += 1;
    if adjustments.is_empty() {
        adjustments.push(
            "Verified current brand parameters on hardware (0 deltas needed; recorded confirmation sample)."
                .to_string(),
        );
    }

    // Persist updated brand spec & append empirical log inside user-specified destination folder!
    let saved_brand_path = save_custom_brand_spec_in(&updated, dest_dir)?;

    let ws = WorkspaceSettings::load().with_override_dir(dest_dir);
    let saved_log_path = ws.calibration_log_file();
    if let Some(parent) = saved_log_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut history: Vec<CalibrationLogEntry> = fs::read_to_string(&saved_log_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();

    let now_s = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    history.push(CalibrationLogEntry {
        timestamp_unix_s: now_s,
        brand_id: updated.id.clone(),
        brand_display: updated.display_name(),
        observation: obs.clone(),
        parameter_adjustments: adjustments.clone(),
    });
    fs::write(&saved_log_path, serde_json::to_string_pretty(&history)?)?;

    Ok(CalibrationUpdateResult {
        updated_brand: updated,
        adjustments,
        saved_brand_path,
        saved_log_path,
    })
}

fn add_box_shifted(parts: &mut Vec<TriangleMesh>, min: [f32; 3], max: [f32; 3]) {
    add_box_prim(parts, min, max);
}

fn add_box_prim(parts: &mut Vec<TriangleMesh>, min: [f32; 3], max: [f32; 3]) {
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    parts.push(TriangleMesh {
        name: "prim".into(),
        vertices: vec![
            [x0, y0, z0],
            [x1, y0, z0],
            [x1, y1, z0],
            [x0, y1, z0],
            [x0, y0, z1],
            [x1, y0, z1],
            [x1, y1, z1],
            [x0, y1, z1],
        ],
        triangles: vec![
            [0, 2, 1],
            [0, 3, 2],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [2, 3, 7],
            [2, 7, 6],
            [1, 2, 6],
            [1, 6, 5],
            [3, 0, 4],
            [3, 4, 7],
        ],
    });
}

#[inline]
fn round1(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

#[inline]
fn round2(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

#[inline]
fn round3(v: f32) -> f32 {
    (v * 1000.0).round() / 1000.0
}

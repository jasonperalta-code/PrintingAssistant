use crate::hardware::{FilamentType, P1sNozzle, PrintIntent};
use crate::mesh::{Mat3, MeshAnalysis, TriangleMesh, Vec3};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrientationCandidate {
    pub id: usize,
    pub label: String,
    pub rotation: Mat3,
    pub euler_deg: [f32; 3],
    /// Angle (degrees) by which the model's Z-up axis was tilted relative to imported orientation (or tilted off flat base).
    pub printing_angle_deg: f32,
    /// Composite quality score `0..100` (higher is better).
    pub total_score: f32,
    pub support_score: f32,
    pub adhesion_score: f32,
    pub strength_score: f32,
    pub surface_score: f32,
    pub time_height_score: f32,
    pub analysis: MeshAnalysis,
    pub rationale: String,
}

#[derive(Debug, Clone)]
struct RawCandidateSpec {
    label: String,
    rotation: Mat3,
    tilt_deg: f32,
    is_angled_tilt: bool,
}

/// Generates diverse, physically meaningful build-plate orientations AND printing-angle tilts,
/// evaluates them in parallel with `rayon`, and ranks them for the P1S + selected material + print intent.
pub fn optimize_orientation(
    mesh: &TriangleMesh,
    nozzle: P1sNozzle,
    filament: FilamentType,
    intent: PrintIntent,
) -> (OrientationCandidate, Vec<OrientationCandidate>, OrientationCandidate) {
    let faces = mesh.precompute_faces();
    let (volume_mm3, surface_area_mm2, local_com, fine_detail_score) = mesh.intrinsic_metrics(&faces);

    let mut specs: Vec<RawCandidateSpec> = Vec::with_capacity(48);

    // 1. Imported orientation (baseline)
    specs.push(RawCandidateSpec {
        label: "Imported Orientation (0°, 0°, 0°)".to_string(),
        rotation: Mat3::IDENTITY,
        tilt_deg: 0.0,
        is_angled_tilt: false,
    });

    // 2. Canonical 90° / 180° orthogonal flips
    let canonical = [
        ("Flip Upside-Down (Rx 180°)", Mat3::from_euler_deg(180.0, 0.0, 0.0), 180.0),
        ("Lay on Front (+Y Down, Rx 90°)", Mat3::from_euler_deg(90.0, 0.0, 0.0), 90.0),
        ("Lay on Back (-Y Down, Rx -90°)", Mat3::from_euler_deg(-90.0, 0.0, 0.0), 90.0),
        ("Lay on Right (+X Down, Ry -90°)", Mat3::from_euler_deg(0.0, -90.0, 0.0), 90.0),
        ("Lay on Left (-X Down, Ry 90°)", Mat3::from_euler_deg(0.0, 90.0, 0.0), 90.0),
    ];
    for (label, rot, ang) in canonical {
        specs.push(RawCandidateSpec {
            label: label.to_string(),
            rotation: rot,
            tilt_deg: ang,
            is_angled_tilt: false,
        });
    }

    // 3. Dominant planar faces snapped flush onto the P1S PEI build plate (-Z)
    let dominant_normals = mesh.dominant_flat_normals(&faces, 10);
    let mut base_rotations: Vec<(String, Mat3)> = vec![("Imported".to_string(), Mat3::IDENTITY)];

    for (idx, (normal, area)) in dominant_normals.iter().enumerate() {
        let snap_rot = Mat3::rotation_align(*normal, Vec3::NEG_Z);
        // Skip if nearly identical to an existing rotation
        if is_duplicate_up_vector(&specs, snap_rot) {
            continue;
        }
        let z_tilt = Vec3::Z_UP
            .dot(snap_rot.transform(Vec3::Z_UP))
            .clamp(-1.0, 1.0)
            .acos()
            .to_degrees();
        let label = format!("Snap Planar Face #{} ({:.0} mm² base)", idx + 1, area);
        if idx < 3 {
            base_rotations.push((format!("Face #{}", idx + 1), snap_rot));
        }
        specs.push(RawCandidateSpec {
            label,
            rotation: snap_rot,
            tilt_deg: z_tilt,
            is_angled_tilt: false,
        });
    }

    // 4. Printing-Angle Tilts (15°, 25°, 35°, 45°) around X and Y axes from top flat bases:
    //    - Diagonal layer-line shear reinforcement for StructuralStrength
    //    - Anti-stair-stepping surface tilt for FineDetailSurface
    //    - Self-supporting 45° chamfered print angle
    let tilt_angles: &[f32] = match intent {
        PrintIntent::StructuralStrength => &[20.0, 30.0, 40.0, -30.0, 45.0],
        PrintIntent::FineDetailSurface => &[15.0, 22.5, 30.0, -22.5],
        _ => &[25.0, 35.0, 45.0],
    };

    for (base_name, base_rot) in base_rotations.iter().take(3) {
        for &ang in tilt_angles {
            let rx_tilt = Mat3::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), ang.to_radians()).mul(*base_rot);
            if !is_duplicate_up_vector(&specs, rx_tilt) {
                specs.push(RawCandidateSpec {
                    label: format!("Angled {:.1}° X-Tilt (from {})", ang, base_name),
                    rotation: rx_tilt,
                    tilt_deg: ang.abs(),
                    is_angled_tilt: true,
                });
            }
            let ry_tilt = Mat3::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), ang.to_radians()).mul(*base_rot);
            if !is_duplicate_up_vector(&specs, ry_tilt) {
                specs.push(RawCandidateSpec {
                    label: format!("Angled {:.1}° Y-Tilt (from {})", ang, base_name),
                    rotation: ry_tilt,
                    tilt_deg: ang.abs(),
                    is_angled_tilt: true,
                });
            }
        }
    }

    // Parallel geometric evaluation across all candidates
    let mut evaluated: Vec<OrientationCandidate> = specs
        .into_par_iter()
        .enumerate()
        .map(|(id, spec)| {
            let analysis = mesh.analyze_with_rotation(
                &faces,
                spec.rotation,
                volume_mm3,
                surface_area_mm2,
                local_com,
                fine_detail_score,
            );
            score_candidate(id, &spec, analysis, nozzle, filament, intent)
        })
        .collect();

    let imported = evaluated[0].clone();

    evaluated.sort_by(|a, b| {
        b.total_score
            .partial_cmp(&a.total_score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let best = evaluated.first().cloned().unwrap_or_else(|| imported.clone());
    let top = evaluated.into_iter().take(10).collect();

    (best, top, imported)
}

fn is_duplicate_up_vector(existing: &[RawCandidateSpec], candidate: Mat3) -> bool {
    // Two rotations produce the exact same layer slicing & overhang physics if `R^T * Z_UP` is identical!
    // (Pure Z-yaw on a symmetric 256x256 square P1S bed does not change layer planes.)
    let cand_local_up = Vec3::new(candidate.m[2][0], candidate.m[2][1], candidate.m[2][2]).normalized();
    let cos_4_deg = 4.0_f32.to_radians().cos();
    existing.iter().any(|s| {
        let ex_up = Vec3::new(s.rotation.m[2][0], s.rotation.m[2][1], s.rotation.m[2][2]).normalized();
        ex_up.dot(cand_local_up) > cos_4_deg
    })
}

fn score_candidate(
    id: usize,
    spec: &RawCandidateSpec,
    a: MeshAnalysis,
    nozzle: P1sNozzle,
    filament: FilamentType,
    intent: PrintIntent,
) -> OrientationCandidate {
    let surf = a.surface_area_mm2.max(1.0);

    // 1. Support & Overhang Score (0..100)
    // Pick critical overhang bucket based on filament cooling + nozzle width/height ratio
    let crit_deg = filament.critical_overhang_deg();
    let effective_overhang_area = if crit_deg >= 45.0 {
        a.overhang_area_45_mm2 + 0.35 * (a.overhang_area_35_mm2 - a.overhang_area_45_mm2).max(0.0)
    } else {
        a.overhang_area_35_mm2 + 0.5 * a.overhang_area_60_mm2
    };
    let overhang_ratio = (effective_overhang_area / surf).clamp(0.0, 1.0);
    let support_score = (100.0 * (1.0 - (overhang_ratio * 3.2).min(1.0))).clamp(0.0, 100.0);

    // 2. Bed Adhesion & Stability Score (0..100)
    // Rewards generous flat bed footprint, low center-of-mass, and squat height-to-base aspect ratio
    let footprint_xy = (a.bbox_size_mm[0] * a.bbox_size_mm[1]).max(1.0);
    let contact_coverage = (a.bed_contact_area_mm2 / footprint_xy).clamp(0.0, 1.0);
    let contact_surf_frac = (a.bed_contact_area_mm2 / (surf * 0.18)).clamp(0.0, 1.0);
    let stability_penalty = ((a.aspect_ratio_height_to_base - 1.5).max(0.0) * 12.0
        + (a.com_height_ratio - 0.55).max(0.0) * 40.0)
        .min(65.0);
    let zero_contact_penalty = if a.bed_contact_area_mm2 < 2.0 { 32.0 } else { 0.0 };
    let adhesion_score = (45.0 * contact_coverage + 55.0 * contact_surf_frac
        - stability_penalty
        - zero_contact_penalty)
        .clamp(0.0, 100.0);

    // 3. Structural Layer-Line Strength Score (0..100)
    // FDM is ~40-65% weaker in Z-tension (inter-layer bond) than XY extrusion paths.
    // Laying long axes flat along XY AND avoiding narrow Z cross-section necks maximizes strength;
    // when no flat layout exists, a 25°-45° tilt distributes tensile loads across diagonal layer planes.
    let max_xy = a.bbox_size_mm[0].max(a.bbox_size_mm[1]).max(1.0);
    let z_compactness = (1.0 - (a.bbox_size_mm[2] / (max_xy + a.bbox_size_mm[2]))).clamp(0.0, 1.0);
    let neck_health = a.min_load_cross_section_ratio.clamp(0.0, 1.0);
    let diagonal_shear_bonus = if spec.is_angled_tilt && (20.0..=45.0).contains(&spec.tilt_deg) {
        12.0
    } else {
        0.0
    };
    let strength_score =
        (50.0 * z_compactness + 42.0 * neck_health + diagonal_shear_bonus).clamp(0.0, 100.0);

    // 4. Surface Finish & Anti-Stair-Stepping Score (0..100)
    // Penalizes shallow sloped top surfaces (stair-stepping) and support scarring on visible overhangs.
    let stair_ratio = (a.shallow_top_stairstep_area_mm2 / surf).clamp(0.0, 1.0);
    let nozzle_stair_factor = (nozzle.diameter_mm() / 0.4).clamp(0.5, 1.8);
    let surface_score = (100.0
        - (stair_ratio * 220.0 * nozzle_stair_factor).min(55.0)
        - (overhang_ratio * 140.0).min(45.0))
    .clamp(0.0, 100.0);

    // 5. Z-Height / Print Speed Score (0..100)
    // Shorter Z height = fewer Z-hops, faster layer transitions, lower resonance/VFA risk at top of P1S frame.
    let max_dim = a.bbox_size_mm[0]
        .max(a.bbox_size_mm[1])
        .max(a.bbox_size_mm[2])
        .max(1.0);
    let height_frac = (a.bbox_size_mm[2] / max_dim).clamp(0.05, 1.0);
    let time_height_score = (105.0 - 65.0 * height_frac).clamp(15.0, 100.0);

    // Weights tailored to user's PrintIntent
    let (w_sup, w_adh, w_str, w_srf, w_spd) = match intent {
        PrintIntent::Balanced => (0.30, 0.26, 0.18, 0.14, 0.12),
        PrintIntent::StructuralStrength => (0.16, 0.20, 0.44, 0.08, 0.12),
        PrintIntent::FineDetailSurface => (0.28, 0.18, 0.10, 0.36, 0.08),
        PrintIntent::MinimalSupports => (0.48, 0.26, 0.10, 0.08, 0.08),
        PrintIntent::FastDraft => (0.24, 0.24, 0.10, 0.06, 0.36),
    };

    // Extra ABS/ASA warping protection: strongly reward flat bed contact & penalize floating tilted point-contacts
    let warp_adhesion_adjustment = if filament.is_high_temp_warping() && a.bed_contact_area_mm2 < 10.0 {
        -18.0
    } else {
        0.0
    };

    // P1S Build Volume Fit Penalty
    let fit_penalty = if !a.fits_p1s_full_bed_bypass {
        -60.0
    } else if !a.fits_p1s_standard {
        -8.0 // Fits only if AMS cutter keep-out bypass is used
    } else {
        0.0
    };

    let total_score = (w_sup * support_score
        + w_adh * adhesion_score
        + w_str * strength_score
        + w_srf * surface_score
        + w_spd * time_height_score
        + warp_adhesion_adjustment
        + fit_penalty)
        .clamp(0.0, 100.0);

    let euler_deg = spec.rotation.to_euler_deg();
    let rationale = build_candidate_rationale(
        spec,
        &a,
        support_score,
        adhesion_score,
        strength_score,
        surface_score,
    );

    OrientationCandidate {
        id,
        label: spec.label.clone(),
        rotation: spec.rotation,
        euler_deg,
        printing_angle_deg: spec.tilt_deg,
        total_score,
        support_score,
        adhesion_score,
        strength_score,
        surface_score,
        time_height_score,
        analysis: a,
        rationale,
    }
}

fn build_candidate_rationale(
    spec: &RawCandidateSpec,
    a: &MeshAnalysis,
    sup: f32,
    adh: f32,
    str_s: f32,
    srf: f32,
) -> String {
    let mut parts = Vec::new();
    if a.bed_contact_area_mm2 >= 25.0 {
        parts.push(format!("{:.0} mm² flat PEI contact", a.bed_contact_area_mm2));
    } else {
        parts.push("small base contact (requires brim/tree supports)".to_string());
    }
    parts.push(format!("{:.0} mm² >45° overhang", a.overhang_area_45_mm2));
    parts.push(format!("Z-height {:.1} mm", a.bbox_size_mm[2]));
    if spec.is_angled_tilt {
        parts.push(format!(
            "{:.0}° tilted layers (strength {:.0}/100, surface {:.0}/100)",
            spec.tilt_deg, str_s, srf
        ));
    } else {
        parts.push(format!("support score {:.0}/100, stability {:.0}/100", sup, adh));
    }
    if !a.fits_p1s_full_bed_bypass {
        parts.push("EXCEEDS P1S 256mm BUILD VOLUME".to_string());
    } else if !a.fits_p1s_standard {
        parts.push("enters P1S front-left 18x28mm cutter corner".to_string());
    }
    parts.join(" • ")
}

#![recursion_limit = "256"]

pub mod brand_specs;
pub mod calibration;
pub mod camera_eval;
pub mod diagnostics;
pub mod hardware;
pub mod io_3mf;
pub mod io_stl;
pub mod mesh;
pub mod optimizer;
pub mod orientation;
pub mod slicer_integration;
pub mod workspace;

pub use brand_specs::{
    FilamentBrandSpec, SpeedGrade, builtin_brand_catalog, default_brand_for_material,
    find_brand_by_id_or_query, find_brand_by_id_or_query_in, load_full_brand_catalog,
    load_full_brand_catalog_in, parse_brand_spec_from_listing_text, save_custom_brand_spec,
    save_custom_brand_spec_in, user_custom_brands_path, user_custom_brands_path_in,
};
pub use calibration::{
    CalibrationCouponKind, CalibrationLogEntry, CalibrationUpdateResult, CornerPaObservation,
    EmpiricalTestObservation, GeneratedCalibrationCoupon, SupportSnapObservation,
    TopSurfaceObservation, build_calibration_coupon_mesh, generate_calibration_coupon_3mf,
    record_and_apply_calibration_point,
};
pub use camera_eval::{
    CameraStructureEvaluation, CriticalModelStructure, StructureInspectionScore,
    capture_and_evaluate_p1s_still, capture_p1s_single_chamber_still, evaluate_still_image_bytes,
    evaluate_still_image_file,
};
pub use diagnostics::{
    DefectDiagnosis, DefectSymptom, apply_defect_remediation, diagnose_defect,
    recommended_brand_calibration_sequence,
};
pub use hardware::{
    BuildPlate, CrealityDryerPlan, FeedRoute, FilamentType, P1sNozzle, PrintIntent,
};
pub use io_3mf::{
    LoadedBuildPart, LoadedProject, ProjectFormat, ThreeMfExportOptions, load_3mf_file,
    load_project, write_optimized_3mf, write_optimized_3mf_with_options,
};
pub use io_stl::{load_stl_file, write_binary_stl};
pub use mesh::{
    Aabb, Affine3mf, Mat3, MeshAnalysis, P1S_BED_X, P1S_BED_Y, P1S_BED_Z, P1S_CUTTER_EXCLUSION_X,
    P1S_CUTTER_EXCLUSION_Y, TriangleMesh, Vec3,
};
pub use optimizer::{
    AlertSeverity, AmsDissimilarInterfaceOption, ChecklistItem, FilamentPresetOptimization,
    OptimizationReport, OptimizationRequest, ProcessPresetOptimization, SettingRationale,
    UserTuningOverrides, run_full_optimization, run_standalone_profile_tuning,
};
pub use orientation::{OrientationCandidate, optimize_orientation};
pub use slicer_integration::{
    ExportedPresetFiles, GcodePostProcessResult, SlicerInstallation, SlicerTarget,
    build_filament_preset_json, build_process_preset_json, default_filament_preset_filename,
    default_process_preset_filename, discover_slicer, discover_slicer_in,
    export_filament_preset_to_destination, export_presets_to_slicer,
    export_process_preset_to_destination, export_standalone_filament_preset_file,
    export_standalone_process_preset_file, launch_in_slicer, post_process_gcode,
    resolve_orca_plugins_dir,
};
pub use workspace::{WorkspaceSettings, default_portable_destination_dir};

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn make_upside_down_bracket_mesh() -> TriangleMesh {
        let parts = [
            make_box([-2.0, -2.0, 0.0], [2.0, 2.0, 30.0]),
            make_box([-20.0, -20.0, 30.0], [20.0, 20.0, 40.0]),
        ];
        TriangleMesh::merge_many("UpsideDownBracket", &parts)
    }

    fn make_box(min: [f32; 3], max: [f32; 3]) -> TriangleMesh {
        let [x0, y0, z0] = min;
        let [x1, y1, z1] = max;
        let vertices = vec![
            [x0, y0, z0],
            [x1, y0, z0],
            [x1, y1, z0],
            [x0, y1, z0],
            [x0, y0, z1],
            [x1, y0, z1],
            [x1, y1, z1],
            [x0, y1, z1],
        ];
        let triangles = vec![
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
        ];
        TriangleMesh {
            name: "box".into(),
            vertices,
            triangles,
        }
    }

    #[test]
    fn flips_upside_down_overhanging_bracket_onto_flat_base() {
        let mesh = make_upside_down_bracket_mesh();
        let req = OptimizationRequest::with_material(
            P1sNozzle::Nozzle04Hardened,
            BuildPlate::TexturedPei,
            FilamentType::PlaBasic,
            FeedRoute::AmsSlot,
            PrintIntent::Balanced,
        );
        let report = run_full_optimization(&mesh, &req);

        assert!(report.imported_orientation.analysis.overhang_area_45_mm2 > 1400.0);
        assert!(report.best_orientation.analysis.overhang_area_45_mm2 <= 16.5);
        assert!(report.best_orientation.analysis.bed_contact_area_mm2 > 1500.0);
        assert!(report.overhang_reduction_percent > 95.0);
    }

    #[test]
    fn enforces_tpu_ams_bypass_and_creality_dryer_interlock() {
        let mesh = make_box([0.0, 0.0, 0.0], [30.0, 30.0, 20.0]);
        let req = OptimizationRequest::with_material(
            P1sNozzle::Nozzle02Stainless,
            BuildPlate::TexturedPei,
            FilamentType::Tpu95A,
            FeedRoute::AmsSlot,
            PrintIntent::Balanced,
        );
        let report = run_full_optimization(&mesh, &req);

        assert!(!report.dryer_plan.ams_compatible);
        assert!(report.dryer_plan.route_overridden_for_safety);
        assert_eq!(
            report.dryer_plan.effective_route,
            FeedRoute::CrealityDryerDirectBypass
        );
        assert_eq!(report.filament_preset.z_hop_mm, 0.0);
        let critical_count = report
            .checklist
            .iter()
            .filter(|c| c.severity == AlertSeverity::CriticalInterlock)
            .count();
        assert!(critical_count >= 2);
    }

    #[test]
    fn disables_p1s_aux_fan_on_abs_and_roundtrips_3mf() {
        let mesh = make_box([-15.0, -15.0, 0.0], [15.0, 15.0, 25.0]);
        let req = OptimizationRequest::with_material(
            P1sNozzle::Nozzle06Hardened,
            BuildPlate::TexturedPei,
            FilamentType::Abs,
            FeedRoute::CrealityDryerToAms,
            PrintIntent::StructuralStrength,
        );
        let report = run_full_optimization(&mesh, &req);
        assert_eq!(report.filament_preset.p1s_aux_fan_percent, 0);
        assert_eq!(report.process.sparse_infill_pattern, "gyroid");

        let tmp_3mf: PathBuf = std::env::temp_dir().join("pa_test_roundtrip_p1s.3mf");
        let overrides = report.to_slicer_project_overrides();
        write_optimized_3mf(
            &tmp_3mf,
            None,
            &mesh,
            report.best_orientation.rotation,
            &overrides,
        )
        .expect("Failed writing optimized 3MF");

        let reloaded = load_3mf_file(&tmp_3mf).expect("Failed reloading written 3MF");
        let bb = reloaded.mesh.aabb();
        assert!((bb.center().x - 128.0).abs() < 0.05);
        assert!((bb.center().y - 128.0).abs() < 0.05);
        assert!(bb.min.z.abs() < 0.05);
        let _ = std::fs::remove_file(&tmp_3mf);
    }

    #[test]
    fn creality_ender_petg_listing_parser_and_full_bed_024mm_anti_tearing_stack() {
        // Turn 1: Parse pasted Amazon/store title directly into Creality Ender PETG spec!
        let listing = "Creality Ender PETG 3D Printer Filament 1.75mm 1KG (2.2lbs), High Precision, Strong Toughness, Odorless, Better Flow, Moistureproof 3D Printing Filament, Grey";
        let brand = parse_brand_spec_from_listing_text(listing);
        assert_eq!(brand.id, "creality-ender-petg");
        assert_eq!(brand.base_slicer_preset, "Generic PETG");
        assert!((brand.density_g_cm3 - 1.23).abs() < 1e-3);
        assert_eq!(brand.speed_grade, SpeedGrade::StandardBedSlinger);

        // Turn 23-32: Full-bed 230x220x8 mm flat plate at 0.24mm layer height on 0.4mm Stainless nozzle
        let flat_plate = make_box([-115.0, -110.0, 0.0], [115.0, 110.0, 8.0]);
        let req = OptimizationRequest {
            nozzle: P1sNozzle::Nozzle04Stainless,
            build_plate: BuildPlate::TexturedPei,
            brand_spec: brand.clone(),
            feed_route: FeedRoute::CrealityDryerToAms,
            intent: PrintIntent::Balanced,
            layer_height_override_mm: Some(0.24),
        };
        let rep = run_full_optimization(&flat_plate, &req);

        // 1. Coupled thermal drop (240-245°C instead of 250-255°C!) & 55% min fan override
        assert!(
            (240..=245).contains(&rep.filament_preset.nozzle_temp_c),
            "Expected 240-245°C slow-roof temp drop, got {}°C",
            rep.filament_preset.nozzle_temp_c
        );
        assert_eq!(rep.filament_preset.fan_min_percent, 55);
        assert_eq!(rep.filament_preset.p1s_aux_fan_percent, 0);
        assert_eq!(rep.filament_preset.overhang_fan_percent, 100);

        // 2. 0.24mm MVS step-down from 12.0 -> 10.5 mm³/s (inside 10-11 mm³/s!)
        assert!(
            (10.0..=11.0).contains(&rep.filament_preset.max_volumetric_speed_mm3s),
            "Expected 10-11 mm³/s at 0.24mm layer, got {}",
            rep.filament_preset.max_volumetric_speed_mm3s
        );

        // 3. Foundation: Monotonic (NEVER Monotonic line!), >=20% gyroid, >=5 top shells, <=60 mm/s top speed, no_brim!
        assert_eq!(rep.process.top_surface_pattern, "monotonic");
        assert_eq!(rep.process.internal_solid_infill_pattern, "monotonic");
        assert!(rep.process.sparse_infill_density_percent >= 20);
        assert_eq!(rep.process.sparse_infill_pattern, "gyroid");
        assert!(rep.process.top_shell_layers >= 5);
        assert!(rep.process.top_surface_speed_mms <= 60);
        assert_eq!(rep.process.brim_type, "no_brim");
        assert!(!rep.process.thick_bridges);
    }

    #[test]
    fn cage_geometry_selects_tree_slim_and_clean_snap_petg_interface() {
        // Turn 3-12: 6-pillar cage with wide base ring + elevated central hub overhang inside outer pillars
        let mut parts = vec![
            // Wide bottom ring segments (R ~ 45mm)
            make_box([-45.0, -45.0, 0.0], [45.0, -37.0, 4.0]),
            make_box([-45.0, 37.0, 0.0], [45.0, 45.0, 4.0]),
            make_box([-45.0, -37.0, 0.0], [-37.0, 37.0, 4.0]),
            make_box([37.0, -37.0, 0.0], [45.0, 37.0, 4.0]),
            // 4 tall outer vertical pillars (z = 4..70)
            make_box([-43.0, -43.0, 4.0], [-37.0, -37.0, 70.0]),
            make_box([37.0, -43.0, 4.0], [43.0, -37.0, 70.0]),
            make_box([-43.0, 37.0, 4.0], [-37.0, 43.0, 70.0]),
            make_box([37.0, 37.0, 4.0], [43.0, 43.0, 70.0]),
            // Central elevated hub & spokes inside cage at z = 64..70 (r < 18mm!)
            make_box([-16.0, -16.0, 64.0], [16.0, 16.0, 70.0]),
            // Top upright hook
            make_box([-3.0, -3.0, 70.0], [3.0, 12.0, 95.0]),
        ];
        let cage = TriangleMesh::merge_many("Chain_Wax_Hanger_v1", &std::mem::take(&mut parts));
        let brand = find_brand_by_id_or_query("creality-ender-petg").unwrap();
        let req = OptimizationRequest {
            nozzle: P1sNozzle::Nozzle04Stainless,
            build_plate: BuildPlate::TexturedPei,
            brand_spec: brand,
            feed_route: FeedRoute::CrealityDryerToAms,
            intent: PrintIntent::Balanced,
            layer_height_override_mm: Some(0.20),
        };
        let rep = run_full_optimization(&cage, &req);

        assert!(rep.best_orientation.analysis.has_enclosed_support_cavity);
        assert_eq!(rep.process.support_style, "tree_slim");
        assert_eq!(rep.process.brim_type, "no_brim");
        assert!((0.22..=0.24).contains(&rep.process.support_top_z_distance_mm));
        assert_eq!(rep.process.support_bottom_z_distance_mm, 0.28);
        assert_eq!(rep.process.support_interface_top_layers, 3);
        assert_eq!(rep.process.support_interface_pattern, "rectilinear");
        assert!(!rep.process.independent_support_layer_height);
        assert!(rep.process.ams_dissimilar_interface.is_some());
    }
}

use pa_core::{
    BuildPlate, FeedRoute, FilamentType, OptimizationRequest, P1sNozzle, PrintIntent, SlicerTarget,
    TriangleMesh, export_presets_to_slicer, load_3mf_file, load_stl_file, post_process_gcode,
    run_full_optimization, write_binary_stl, write_optimized_3mf,
};
use std::fs;
use std::io::Write;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

fn sample_prism_mesh() -> TriangleMesh {
    TriangleMesh {
        name: "TestPrism".into(),
        vertices: vec![
            [0.0, 0.0, 0.0],
            [40.0, 0.0, 0.0],
            [40.0, 25.0, 0.0],
            [0.0, 25.0, 0.0],
            [0.0, 0.0, 15.0],
            [40.0, 0.0, 15.0],
            [40.0, 25.0, 15.0],
            [0.0, 25.0, 15.0],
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
    }
}

#[test]
fn stl_write_and_reload_preserves_volume() {
    let tmp = std::env::temp_dir().join("pa_integration_prism.stl");
    let mesh = sample_prism_mesh();
    write_binary_stl(&tmp, &mesh).expect("write binary STL");

    let loaded = load_stl_file(&tmp).expect("reload binary STL");
    let analysis = loaded.analyze();
    // 40 * 25 * 15 = 15,000 mm³
    assert!(
        (analysis.volume_mm3 - 15_000.0).abs() < 1.0,
        "Expected 15000 mm³, got {}",
        analysis.volume_mm3
    );
    let _ = fs::remove_file(&tmp);
}

#[test]
fn parses_and_patches_bambu_component_style_3mf() {
    // Bambu Studio & OrcaSlicer store meshes in `/3D/Objects/object_1.model` referenced by `<component>` in `3D/3dmodel.model`
    let src_3mf = std::env::temp_dir().join("pa_bambu_component_src.3mf");
    let out_3mf = std::env::temp_dir().join("pa_bambu_component_opt.3mf");

    {
        let f = fs::File::create(&src_3mf).unwrap();
        let mut zip = ZipWriter::new(f);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        let sub_obj = r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
  <resources>
    <object id="1" type="model">
      <mesh>
        <vertices>
          <vertex x="0" y="0" z="0"/>
          <vertex x="20" y="0" z="0"/>
          <vertex x="0" y="20" z="0"/>
          <vertex x="0" y="0" z="30"/>
        </vertices>
        <triangles>
          <triangle v1="0" v2="2" v3="1"/>
          <triangle v1="0" v2="1" v3="3"/>
          <triangle v1="1" v2="2" v3="3"/>
          <triangle v1="2" v2="0" v3="3"/>
        </triangles>
      </mesh>
    </object>
  </resources>
</model>"#;
        zip.start_file("3D/Objects/object_1.model", opts).unwrap();
        zip.write_all(sub_obj.as_bytes()).unwrap();

        let root_model = r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" xmlns:p="http://schemas.microsoft.com/3dmanufacturing/production/2015/06">
  <resources>
    <object id="2" type="model">
      <components>
        <component p:path="/3D/Objects/object_1.model" objectid="1" transform="1 0 0 0 1 0 0 0 1 0 0 0"/>
      </components>
    </object>
  </resources>
  <build>
    <item objectid="2" transform="1 0 0 0 1 0 0 0 1 10 10 0" printable="1"/>
  </build>
</model>"#;
        zip.start_file("3D/3dmodel.model", opts).unwrap();
        zip.write_all(root_model.as_bytes()).unwrap();

        zip.start_file("Metadata/custom_painted_support.txt", opts)
            .unwrap();
        zip.write_all(b"preserve-me").unwrap();
        zip.finish().unwrap();
    }

    let proj = load_3mf_file(&src_3mf).expect("load component-based Bambu/Orca 3MF");
    assert_eq!(proj.mesh.triangles.len(), 4);

    let req = OptimizationRequest::with_material(
        P1sNozzle::Nozzle04Hardened,
        BuildPlate::TexturedPei,
        FilamentType::Petg,
        FeedRoute::CrealityDryerToAms,
        PrintIntent::StructuralStrength,
    );
    let rep = run_full_optimization(&proj.mesh, &req);
    let overrides = rep.to_slicer_project_overrides();

    write_optimized_3mf(
        &out_3mf,
        Some(&src_3mf),
        &proj.mesh,
        rep.best_orientation.rotation,
        &overrides,
    )
    .expect("patch component-based 3MF");

    let patched = load_3mf_file(&out_3mf).expect("reload patched 3MF");
    assert!(patched.embedded_project_settings.is_some());
    let bb = patched.mesh.aabb();
    assert!((bb.center().x - 128.0).abs() < 0.1);
    assert!((bb.center().y - 128.0).abs() < 0.1);
    assert!(bb.min.z.abs() < 0.1);

    let _ = fs::remove_file(&src_3mf);
    let _ = fs::remove_file(&out_3mf);
}

#[test]
fn exports_presets_and_audits_p1s_gcode_safety() {
    let mesh = sample_prism_mesh();
    let req = OptimizationRequest::with_material(
        P1sNozzle::Nozzle06Hardened,
        BuildPlate::TexturedPei,
        FilamentType::Asa,
        FeedRoute::AmsSlot,
        PrintIntent::Balanced,
    );
    let rep = run_full_optimization(&mesh, &req);

    let tmp_presets = std::env::temp_dir().join("pa_test_slicer_presets");
    let exported =
        export_presets_to_slicer(&rep, SlicerTarget::OrcaSlicer, Some(&tmp_presets)).unwrap();
    assert!(exported.process_json_paths[0].is_file());
    assert!(exported.filament_json_paths[0].is_file());

    let tmp_gcode = std::env::temp_dir().join("pa_test_asa_aux.gcode");
    fs::write(
        &tmp_gcode,
        "; filament_type = ASA\nM620 S0A\nM106 P2 S180\nG1 X50 Y50 E1.2\n",
    )
    .unwrap();

    let audit = post_process_gcode(&tmp_gcode, true).unwrap();
    assert_eq!(audit.detected_filament.as_deref(), Some("ASA"));
    assert_eq!(audit.aux_fan_commands_clamped, 1);

    let rewritten = fs::read_to_string(&tmp_gcode).unwrap();
    assert!(rewritten.contains("M106 P2 S0"));

    let _ = fs::remove_file(&tmp_gcode);
    let _ = fs::remove_dir_all(&tmp_presets);
}

#[test]
fn high_yield_calibration_suite_updates_brand_parameters_in_user_folder() {
    use pa_core::{
        CalibrationCouponKind, CornerPaObservation, EmpiricalTestObservation,
        SupportSnapObservation, TopSurfaceObservation, find_brand_by_id_or_query_in,
        generate_calibration_coupon_3mf, record_and_apply_calibration_point,
    };

    let custom_dest = std::env::temp_dir().join("pa_user_specified_dest_test");
    let _ = fs::remove_dir_all(&custom_dest);

    let brand = find_brand_by_id_or_query_in("creality-ender-petg", Some(&custom_dest)).unwrap();
    let req = OptimizationRequest {
        nozzle: P1sNozzle::Nozzle04Stainless,
        build_plate: BuildPlate::TexturedPei,
        brand_spec: brand.clone(),
        feed_route: FeedRoute::CrealityDryerToAms,
        intent: PrintIntent::Balanced,
        layer_height_override_mm: Some(0.20),
    };

    // 1. Generate All-in-One High-Yield Master Calibration .3mf inside user-specified folder
    let coupon = generate_calibration_coupon_3mf(
        CalibrationCouponKind::MasterHighYieldPlate,
        &req,
        Some(&custom_dest),
    )
    .expect("generate master calibration 3mf");
    assert!(coupon.output_3mf_path.starts_with(&custom_dest));
    assert!(coupon.output_3mf_path.is_file());
    assert!(coupon.estimated_grams < 20.0);

    // 2. Feed real-world observations back into the closed-loop updater
    let obs = EmpiricalTestObservation {
        nozzle_diameter_mm: 0.4,
        layer_height_mm: 0.20,
        top_surface: TopSurfaceObservation::ParallelGapsUnderExtruded,
        corner_pa: CornerPaObservation::TurnaroundPinholes,
        support_snap: SupportSnapObservation::CleanSnapLooseNoodles,
        measured_max_volumetric_mm3s: Some(13.2),
        measured_matte_onset_speed_mms: None,
        measured_20mm_x: Some(19.97),
        measured_20mm_y: Some(19.99),
        stringing_or_blobs_after_drying: true,
        notes: "Empirical P1S coupon run #1".into(),
    };
    let update = record_and_apply_calibration_point(&brand, &obs, Some(&custom_dest))
        .expect("record empirical calibration point");

    assert!(update.saved_brand_path.starts_with(&custom_dest));
    assert!(update.saved_log_path.starts_with(&custom_dest));
    assert_eq!(update.updated_brand.calibration_data_points, 1);
    assert!(update.updated_brand.baseline_flow_ratio > brand.baseline_flow_ratio);
    assert!(
        update.updated_brand.baseline_pressure_advance_04mm
            < brand.baseline_pressure_advance_04mm
    );
    assert!(update.updated_brand.empirical_support_top_z_offset_mm < 0.0);
    assert_eq!(update.updated_brand.empirical_temp_trim_c, -4);

    // 3. Reload from user-specified folder and confirm optimizer applies the learned trims!
    let reloaded_brand =
        find_brand_by_id_or_query_in("creality-ender-petg", Some(&custom_dest)).unwrap();
    assert_eq!(reloaded_brand.calibration_data_points, 1);
    let mesh = sample_prism_mesh();
    let tuned_rep = run_full_optimization(
        &mesh,
        &OptimizationRequest {
            brand_spec: reloaded_brand,
            ..req
        },
    );
    assert_eq!(tuned_rep.filament_preset.nozzle_temp_c, 246); // 250 - 4°C empirical trim!
    assert!((tuned_rep.process.support_top_z_distance_mm - 0.21).abs() < 0.015);

    let _ = fs::remove_dir_all(&custom_dest);
}

#[test]
fn occasional_still_camera_evaluator_detects_center_tearing_vs_smooth_plate() {
    use image::{GrayImage, ImageFormat, Luma};
    use pa_core::{
        DefectSymptom, evaluate_still_image_bytes, find_brand_by_id_or_query,
    };
    use std::io::Cursor;

    let brand = find_brand_by_id_or_query("creality-ender-petg").unwrap();
    let plate_mesh = TriangleMesh {
        name: "WideFlatPlate".into(),
        vertices: vec![
            [-100.0, -100.0, 0.0],
            [100.0, -100.0, 0.0],
            [100.0, 100.0, 0.0],
            [-100.0, 100.0, 0.0],
            [-100.0, -100.0, 6.0],
            [100.0, -100.0, 6.0],
            [100.0, 100.0, 6.0],
            [-100.0, 100.0, 6.0],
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
    };
    let analysis = plate_mesh.analyze();

    // Case A: Uniform smooth lighted still -> Healthy!
    let smooth_img = GrayImage::from_fn(320, 180, |x, y| {
        let gentle = 115 + ((x + y) % 4) as u8;
        Luma([gentle])
    });
    let mut smooth_png = Vec::new();
    smooth_img
        .write_to(&mut Cursor::new(&mut smooth_png), ImageFormat::Png)
        .unwrap();

    let smooth_eval = evaluate_still_image_bytes(
        &smooth_png,
        "Synthetic Smooth Still".into(),
        None,
        Some(&analysis),
        &brand,
        Some(58),
    )
    .unwrap();
    assert!(smooth_eval.chamber_lighting_ok);
    assert!(smooth_eval.suggested_remediation.is_none());

    // Case B: Smooth perimeter border, high-frequency torn/rippled center ROI [0.34..0.68, 0.44..0.74] -> Flags Tearing!
    let torn_img = GrayImage::from_fn(320, 180, |x, y| {
        let nx = x as f32 / 320.0;
        let ny = y as f32 / 180.0;
        if (0.35..=0.67).contains(&nx) && (0.45..=0.73).contains(&ny) {
            // Sharp diagonal tearing waves in center runway
            let wave = if (x + y * 2) % 3 == 0 { 195 } else { 55 };
            Luma([wave])
        } else {
            Luma([120 + ((x % 3) as u8)])
        }
    });
    let mut torn_png = Vec::new();
    torn_img
        .write_to(&mut Cursor::new(&mut torn_png), ImageFormat::Png)
        .unwrap();

    let torn_eval = evaluate_still_image_bytes(
        &torn_png,
        "Synthetic Torn-Center Still".into(),
        None,
        Some(&analysis),
        &brand,
        Some(58),
    )
    .unwrap();
    assert!(torn_eval.center_to_border_roughness_ratio > 1.8);
    assert_eq!(
        torn_eval.suggested_remediation,
        Some(DefectSymptom::TopLayerTearingRipplingPillowing)
    );
}

#[test]
fn embeds_full_print_and_filament_profiles_inside_multi_slot_3mf() {
    use pa_core::{
        Mat3, ThreeMfExportOptions, find_brand_by_id_or_query, write_optimized_3mf_with_options,
    };
    use std::io::Read;
    use zip::ZipArchive;

    // Create a 4-AMS-slot Bambu Studio style .3mf and verify patching embeds print settings + 4-slot filament profile
    // WITH `different_settings_to_system` [process, fil1..4, printer], `inherits_group`, and standalone JSON copies!
    let src_3mf = std::env::temp_dir().join("pa_multislot_src.3mf");
    let out_3mf = std::env::temp_dir().join("pa_multislot_embedded.3mf");

    {
        let f = fs::File::create(&src_3mf).unwrap();
        let mut zip = ZipWriter::new(f);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        let model_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
  <resources>
    <object id="1" name="PartA" type="model">
      <mesh>
        <vertices>
          <vertex x="0" y="0" z="0"/>
          <vertex x="30" y="0" z="0"/>
          <vertex x="0" y="30" z="0"/>
          <vertex x="0" y="0" z="15"/>
        </vertices>
        <triangles>
          <triangle v1="0" v2="2" v3="1"/>
          <triangle v1="0" v2="1" v3="3"/>
          <triangle v1="1" v2="2" v3="3"/>
          <triangle v1="2" v2="0" v3="3"/>
        </triangles>
      </mesh>
    </object>
  </resources>
  <build>
    <item objectid="1" transform="1 0 0 0 1 0 0 0 1 50 60 0" printable="1"/>
  </build>
</model>"#;
        zip.start_file("3D/3dmodel.model", opts).unwrap();
        zip.write_all(model_xml.as_bytes()).unwrap();

        let existing_cfg = r#"{
  "filament_settings_id": ["Generic PLA", "Generic PLA", "Generic PLA", "Generic PLA"],
  "different_settings_to_system": ["seam_position", "", "", "", "", ""]
}"#;
        zip.start_file("Metadata/project_settings.config", opts)
            .unwrap();
        zip.write_all(existing_cfg.as_bytes()).unwrap();
        zip.finish().unwrap();
    }

    let proj = load_3mf_file(&src_3mf).unwrap();
    let req = OptimizationRequest {
        nozzle: P1sNozzle::Nozzle04Hardened,
        build_plate: BuildPlate::TexturedPei,
        brand_spec: find_brand_by_id_or_query("creality-ender-petg").unwrap(),
        feed_route: FeedRoute::CrealityDryerToAms,
        intent: PrintIntent::Balanced,
        layer_height_override_mm: Some(0.20),
    };
    let rep = run_full_optimization(&proj.mesh, &req);

    let export_opts = ThreeMfExportOptions {
        source_path: Some(&src_3mf),
        modify_orientation: false,
        rotation: Mat3::IDENTITY,
        parts: Some(&proj.parts),
        include_process_settings: true,
        include_filament_profile: true,
        report: Some(&rep),
    };
    write_optimized_3mf_with_options(&out_3mf, &proj.mesh, &export_opts).unwrap();

    // Inspect ZIP entries directly
    let bytes = fs::read(&out_3mf).unwrap();
    let mut z = ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();

    let mut xml_str = String::new();
    z.by_name("3D/3dmodel.model")
        .unwrap()
        .read_to_string(&mut xml_str)
        .unwrap();
    assert!(xml_str.contains("BambuStudio:3mfVersion"));
    // Because modify_orientation == false, original item transform (50 60 0) is preserved untouched!
    assert!(xml_str.contains("1 0 0 0 1 0 0 0 1 50 60 0"));

    // Standalone JSON profiles are also embedded inside Metadata/
    assert!(z.by_name("Metadata/PrintingAssistant_Print_Settings.json").is_ok());
    assert!(z.by_name("Metadata/PrintingAssistant_Filament_Profile.json").is_ok());

    let mut cfg_raw = String::new();
    z.by_name("Metadata/project_settings.config")
        .unwrap()
        .read_to_string(&mut cfg_raw)
        .unwrap();
    let cfg: serde_json::Value = serde_json::from_str(&cfg_raw).unwrap();

    assert_eq!(cfg["printer_settings_id"], "Bambu Lab P1S 0.4 nozzle");
    assert_eq!(cfg["print_settings_id"], "0.20mm Standard @BBL X1C");
    // All 4 AMS filament slots preserved with length 4!
    assert_eq!(cfg["filament_settings_id"].as_array().unwrap().len(), 4);
    assert_eq!(cfg["nozzle_temperature"].as_array().unwrap().len(), 4);
    // different_settings_to_system has 1 (process) + 4 (filaments) + 1 (printer) = 6 entries!
    let diffs = cfg["different_settings_to_system"].as_array().unwrap();
    assert_eq!(diffs.len(), 6);
    assert!(diffs[0].as_str().unwrap().contains("top_surface_speed"));
    assert!(diffs[0].as_str().unwrap().contains("seam_position"));
    assert!(diffs[1].as_str().unwrap().contains("nozzle_temperature"));
    assert!(diffs[1].as_str().unwrap().contains("filament_max_volumetric_speed"));

    let _ = fs::remove_file(&src_3mf);
    let _ = fs::remove_file(&out_3mf);
}

#[test]
fn multipart_3mf_plate_preserves_layout_or_rotates_each_part_on_bed() {
    use pa_core::{Mat3, ThreeMfExportOptions, write_optimized_3mf_with_options};

    let src_3mf = std::env::temp_dir().join("pa_4part_plate_src.3mf");
    let out_3mf = std::env::temp_dir().join("pa_4part_plate_rot.3mf");

    {
        let f = fs::File::create(&src_3mf).unwrap();
        let mut zip = ZipWriter::new(f);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        let model_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
  <resources>
    <object id="1" name="Block" type="model">
      <mesh>
        <vertices>
          <vertex x="0" y="0" z="0"/>
          <vertex x="20" y="0" z="0"/>
          <vertex x="20" y="10" z="0"/>
          <vertex x="0" y="10" z="0"/>
          <vertex x="0" y="0" z="30"/>
          <vertex x="20" y="0" z="30"/>
          <vertex x="20" y="10" z="30"/>
          <vertex x="0" y="10" z="30"/>
        </vertices>
        <triangles>
          <triangle v1="0" v2="2" v3="1"/><triangle v1="0" v2="3" v3="2"/>
          <triangle v1="4" v2="5" v3="6"/><triangle v1="4" v2="6" v3="7"/>
          <triangle v1="0" v2="1" v3="5"/><triangle v1="0" v2="5" v3="4"/>
          <triangle v1="2" v2="3" v3="7"/><triangle v1="2" v2="7" v3="6"/>
          <triangle v1="1" v2="2" v3="6"/><triangle v1="1" v2="6" v3="5"/>
          <triangle v1="3" v2="0" v3="4"/><triangle v1="3" v2="4" v3="7"/>
        </triangles>
      </mesh>
    </object>
  </resources>
  <build>
    <item objectid="1" transform="1 0 0 0 1 0 0 0 1 30 40 0" printable="1"/>
    <item objectid="1" transform="1 0 0 0 1 0 0 0 1 180 40 0" printable="1"/>
    <item objectid="1" transform="1 0 0 0 1 0 0 0 1 30 190 0" printable="1"/>
    <item objectid="1" transform="1 0 0 0 1 0 0 0 1 180 190 0" printable="1"/>
  </build>
</model>"#;
        zip.start_file("3D/3dmodel.model", opts).unwrap();
        zip.write_all(model_xml.as_bytes()).unwrap();
        zip.finish().unwrap();
    }

    let proj = load_3mf_file(&src_3mf).unwrap();
    assert_eq!(proj.parts.len(), 4);

    // Rotate 90 deg around X: every one of the 4 separate parts must land flush on Z = 0 (not lifted to Z = 150 mm!)
    let rot_90x = Mat3::from_euler_deg(90.0, 0.0, 0.0);
    let opts = ThreeMfExportOptions {
        source_path: Some(&src_3mf),
        modify_orientation: true,
        rotation: rot_90x,
        parts: Some(&proj.parts),
        include_process_settings: false,
        include_filament_profile: false,
        report: None,
    };
    write_optimized_3mf_with_options(&out_3mf, &proj.mesh, &opts).unwrap();

    let reloaded = load_3mf_file(&out_3mf).unwrap();
    assert_eq!(reloaded.parts.len(), 4);
    for p in &reloaded.parts {
        let bb = p.mesh.aabb();
        assert!(
            bb.min.z.abs() < 0.05,
            "Expected part {} to sit flush on Z=0, got min.z={}",
            p.name,
            bb.min.z
        );
    }

    let _ = fs::remove_file(&src_3mf);
    let _ = fs::remove_file(&out_3mf);
}

#[test]
fn standalone_tuning_and_profile_exports_work_without_any_3d_model() {
    use pa_core::{
        UserTuningOverrides, export_standalone_filament_preset_file,
        export_standalone_process_preset_file, find_brand_by_id_or_query,
        run_standalone_profile_tuning,
    };

    let req = OptimizationRequest {
        nozzle: P1sNozzle::Nozzle04Hardened,
        build_plate: BuildPlate::TexturedPei,
        brand_spec: find_brand_by_id_or_query("creality-ender-petg").unwrap(),
        feed_route: FeedRoute::CrealityDryerToAms,
        intent: PrintIntent::Balanced,
        layer_height_override_mm: Some(0.20),
    };
    let mut rep = run_standalone_profile_tuning(&req);
    let mut ov = UserTuningOverrides::default();
    ov.nozzle_temp_c = Some(248);
    ov.wall_loops = Some(4);
    rep.apply_user_tuning(&ov);

    let fil_path = std::env::temp_dir().join("pa_standalone_fil.json");
    let proc_path = std::env::temp_dir().join("pa_standalone_proc.json");
    export_standalone_filament_preset_file(&rep, &fil_path).unwrap();
    export_standalone_process_preset_file(&rep, &proc_path).unwrap();

    let fil_json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&fil_path).unwrap()).unwrap();
    let proc_json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&proc_path).unwrap()).unwrap();

    assert_eq!(fil_json["nozzle_temperature"][0], "248");
    assert_eq!(proc_json["wall_loops"], "4");

    let _ = fs::remove_file(&fil_path);
    let _ = fs::remove_file(&proc_path);
}


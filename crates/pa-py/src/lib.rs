use pa_core::{
    BuildPlate, CalibrationCouponKind, CornerPaObservation, EmpiricalTestObservation, FeedRoute,
    FilamentBrandSpec, FilamentType, OptimizationRequest, P1sNozzle, PrintIntent, SlicerTarget,
    SupportSnapObservation, TopSurfaceObservation, TriangleMesh, capture_and_evaluate_p1s_still,
    default_brand_for_material, evaluate_still_image_file, export_presets_to_slicer,
    find_brand_by_id_or_query_in, generate_calibration_coupon_3mf, load_full_brand_catalog_in,
    load_project, parse_brand_spec_from_listing_text, post_process_gcode,
    record_and_apply_calibration_point, run_full_optimization,
};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use std::path::Path;

fn resolve_brand(
    brand_or_filament: &str,
    spec_text: Option<&str>,
    dest_dir: Option<&Path>,
) -> FilamentBrandSpec {
    if let Some(txt) = spec_text
        && !txt.trim().is_empty()
    {
        return parse_brand_spec_from_listing_text(txt);
    }
    if let Some(found) = find_brand_by_id_or_query_in(brand_or_filament, dest_dir) {
        return found;
    }
    let mat = match brand_or_filament.trim().to_ascii_lowercase().as_str() {
        "pla" => Some(FilamentType::PlaBasic),
        "pla+" | "pla_tough" | "tough" => Some(FilamentType::PlaTough),
        "silk" | "pla_silk" => Some(FilamentType::PlaSilk),
        "petg" => Some(FilamentType::Petg),
        "pctg" => Some(FilamentType::Pctg),
        "abs" => Some(FilamentType::Abs),
        "asa" => Some(FilamentType::Asa),
        "tpu" | "tpu95a" => Some(FilamentType::Tpu95A),
        "tpu_soft" | "tpu85a" | "tpu-soft" => Some(FilamentType::TpuSoft),
        _ => None,
    };
    match mat {
        Some(m) => default_brand_for_material(m),
        None => parse_brand_spec_from_listing_text(brand_or_filament),
    }
}

#[allow(clippy::too_many_arguments)]
fn parse_request(
    nozzle: &str,
    brand_or_filament: &str,
    spec_text: Option<&str>,
    plate: &str,
    feed: &str,
    intent: &str,
    layer_height_mm: Option<f32>,
    dest_dir: Option<&Path>,
) -> OptimizationRequest {
    let nozzle = match nozzle.trim().to_ascii_lowercase().as_str() {
        "0.2" | "0.2s" => P1sNozzle::Nozzle02Stainless,
        "0.4s" => P1sNozzle::Nozzle04Stainless,
        "0.6" | "0.6h" => P1sNozzle::Nozzle06Hardened,
        "0.8" | "0.8h" => P1sNozzle::Nozzle08Hardened,
        _ => P1sNozzle::Nozzle04Hardened,
    };
    let brand_spec = resolve_brand(brand_or_filament, spec_text, dest_dir);
    let build_plate = match plate.trim().to_ascii_lowercase().as_str() {
        "smooth" | "smooth-pei" => BuildPlate::SmoothPeiHighTemp,
        "cool" | "supertack" => BuildPlate::CoolPlateSuperTack,
        "engineering" | "eng" => BuildPlate::EngineeringPlate,
        _ => BuildPlate::TexturedPei,
    };
    let feed_route = match feed.trim().to_ascii_lowercase().as_str() {
        "dryer-to-ams" | "dryer_ams" => FeedRoute::CrealityDryerToAms,
        "dryer-direct" | "dryer_direct" | "bypass" => FeedRoute::CrealityDryerDirectBypass,
        _ => FeedRoute::AmsSlot,
    };
    let intent = match intent.trim().to_ascii_lowercase().as_str() {
        "strength" | "structural" => PrintIntent::StructuralStrength,
        "detail" | "surface" => PrintIntent::FineDetailSurface,
        "minimal-supports" | "supports" => PrintIntent::MinimalSupports,
        "draft" | "fast" => PrintIntent::FastDraft,
        _ => PrintIntent::Balanced,
    };
    OptimizationRequest {
        nozzle,
        build_plate,
        brand_spec,
        feed_route,
        intent,
        layer_height_override_mm: layer_height_mm,
    }
}

#[pyfunction]
#[pyo3(signature = (dest_dir=None))]
fn list_brands_json(dest_dir: Option<&str>) -> PyResult<String> {
    let catalog = load_full_brand_catalog_in(dest_dir.map(Path::new));
    serde_json::to_string(&catalog)
        .map_err(|e| PyValueError::new_err(format!("Serialization error: {}", e)))
}

#[pyfunction]
#[pyo3(signature = (name, vertices, triangles, nozzle="0.4h", brand="creality-ender-petg", plate="textured-pei", feed="dryer-to-ams", intent="balanced", install_orca_presets=false, spec_text=None, layer_height_mm=None, dest_dir=None))]
#[allow(clippy::too_many_arguments)]
fn optimize_mesh_json(
    name: String,
    vertices: Vec<[f32; 3]>,
    triangles: Vec<[u32; 3]>,
    nozzle: &str,
    brand: &str,
    plate: &str,
    feed: &str,
    intent: &str,
    install_orca_presets: bool,
    spec_text: Option<&str>,
    layer_height_mm: Option<f32>,
    dest_dir: Option<&str>,
) -> PyResult<String> {
    if vertices.is_empty() || triangles.is_empty() {
        return Err(PyValueError::new_err("Mesh vertices or triangles cannot be empty"));
    }
    let dest = dest_dir.map(Path::new);
    let mesh = TriangleMesh {
        name,
        vertices,
        triangles,
    };
    let req = parse_request(
        nozzle,
        brand,
        spec_text,
        plate,
        feed,
        intent,
        layer_height_mm,
        dest,
    );
    let report = run_full_optimization(&mesh, &req);

    if install_orca_presets {
        export_presets_to_slicer(&report, SlicerTarget::OrcaSlicer, dest)
            .map_err(|e| PyValueError::new_err(format!("Failed writing OrcaSlicer presets: {}", e)))?;
    }

    serde_json::to_string(&report)
        .map_err(|e| PyValueError::new_err(format!("Serialization error: {}", e)))
}

#[pyfunction]
#[pyo3(signature = (path, nozzle="0.4h", brand="creality-ender-petg", plate="textured-pei", feed="dryer-to-ams", intent="balanced", spec_text=None, layer_height_mm=None, dest_dir=None))]
#[allow(clippy::too_many_arguments)]
fn optimize_file_json(
    path: &str,
    nozzle: &str,
    brand: &str,
    plate: &str,
    feed: &str,
    intent: &str,
    spec_text: Option<&str>,
    layer_height_mm: Option<f32>,
    dest_dir: Option<&str>,
) -> PyResult<String> {
    let dest = dest_dir.map(Path::new);
    let proj = load_project(Path::new(path))
        .map_err(|e| PyValueError::new_err(format!("Failed loading {}: {}", path, e)))?;
    let req = parse_request(
        nozzle,
        brand,
        spec_text,
        plate,
        feed,
        intent,
        layer_height_mm,
        dest,
    );
    let report = run_full_optimization(&proj.mesh, &req);
    serde_json::to_string(&report)
        .map_err(|e| PyValueError::new_err(format!("Serialization error: {}", e)))
}

#[pyfunction]
#[pyo3(signature = (coupon="master", brand="creality-ender-petg", nozzle="0.4h", dest_dir=None))]
fn generate_calibration_coupon_json(
    coupon: &str,
    brand: &str,
    nozzle: &str,
    dest_dir: Option<&str>,
) -> PyResult<String> {
    let dest = dest_dir.map(Path::new);
    let kind = match coupon.trim().to_ascii_lowercase().as_str() {
        "flow" | "flow-matrix" => CalibrationCouponKind::FlowPaTopSurfaceMatrix,
        "support" | "support-rig" => CalibrationCouponKind::CleanSnapSupportAndOverhangRig,
        "volumetric" | "volumetric-gauge" => CalibrationCouponKind::VolumetricAndPocketGauge,
        _ => CalibrationCouponKind::MasterHighYieldPlate,
    };
    let req = parse_request(nozzle, brand, None, "textured-pei", "dryer-to-ams", "balanced", None, dest);
    let gen_info = generate_calibration_coupon_3mf(kind, &req, dest)
        .map_err(|e| PyValueError::new_err(format!("Failed generating coupon: {}", e)))?;
    serde_json::to_string(&gen_info)
        .map_err(|e| PyValueError::new_err(format!("Serialization error: {}", e)))
}

#[pyfunction]
#[pyo3(signature = (brand="creality-ender-petg", top_surface="smooth", corners="sharp", support_snap="untested", mvs=None, stringing=false, dest_dir=None))]
#[allow(clippy::too_many_arguments)]
fn record_calibration_point_json(
    brand: &str,
    top_surface: &str,
    corners: &str,
    support_snap: &str,
    mvs: Option<f32>,
    stringing: bool,
    dest_dir: Option<&str>,
) -> PyResult<String> {
    let dest = dest_dir.map(Path::new);
    let brand_spec = resolve_brand(brand, None, dest);
    let obs = EmpiricalTestObservation {
        top_surface: match top_surface {
            "gaps" => TopSurfaceObservation::ParallelGapsUnderExtruded,
            "torn" => TopSurfaceObservation::CenterTornOrRippled,
            "ridges" => TopSurfaceObservation::OverExtrudedRidges,
            _ => TopSurfaceObservation::SmoothFusedIdeal,
        },
        corner_pa: match corners {
            "pinholes" => CornerPaObservation::TurnaroundPinholes,
            "bulging" => CornerPaObservation::BulgingCorners,
            _ => CornerPaObservation::SharpClean,
        },
        support_snap: match support_snap {
            "clean" | "clean-flat" => SupportSnapObservation::CleanSnapFlatUnderside,
            "welded" => SupportSnapObservation::WeldedHardToRemove,
            "loose" | "noodles" => SupportSnapObservation::CleanSnapLooseNoodles,
            _ => SupportSnapObservation::NotTested,
        },
        measured_max_volumetric_mm3s: mvs,
        stringing_or_blobs_after_drying: stringing,
        ..EmpiricalTestObservation::default()
    };
    let res = record_and_apply_calibration_point(&brand_spec, &obs, dest)
        .map_err(|e| PyValueError::new_err(format!("Calibration update failed: {}", e)))?;
    serde_json::to_string(&res)
        .map_err(|e| PyValueError::new_err(format!("Serialization error: {}", e)))
}

#[pyfunction]
#[pyo3(signature = (brand="creality-ender-petg", ip=None, access_code=None, image_path=None, progress_pct=None, dest_dir=None))]
fn evaluate_camera_still_json(
    brand: &str,
    ip: Option<&str>,
    access_code: Option<&str>,
    image_path: Option<&str>,
    progress_pct: Option<u8>,
    dest_dir: Option<&str>,
) -> PyResult<String> {
    let dest = dest_dir.map(Path::new);
    let brand_spec = resolve_brand(brand, None, dest);
    let eval = if let Some(img) = image_path {
        evaluate_still_image_file(Path::new(img), None, &brand_spec, progress_pct)
            .map_err(|e| PyValueError::new_err(format!("Still evaluation failed: {}", e)))?
    } else {
        capture_and_evaluate_p1s_still(
            ip.unwrap_or(""),
            access_code.unwrap_or(""),
            None,
            &brand_spec,
            progress_pct,
            true,
            dest,
        )
        .map_err(|e| PyValueError::new_err(format!("P1S single-still capture failed: {}", e)))?
    };
    serde_json::to_string(&eval)
        .map_err(|e| PyValueError::new_err(format!("Serialization error: {}", e)))
}

#[pyfunction]
#[pyo3(signature = (gcode_path, enforce_p1s_safety=true))]
fn audit_gcode_json(gcode_path: &str, enforce_p1s_safety: bool) -> PyResult<String> {
    let res = post_process_gcode(Path::new(gcode_path), enforce_p1s_safety)
        .map_err(|e| PyValueError::new_err(format!("G-code audit failed: {}", e)))?;
    serde_json::to_string(&res)
        .map_err(|e| PyValueError::new_err(format!("Serialization error: {}", e)))
}

#[pymodule]
fn printing_assistant_native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(list_brands_json, m)?)?;
    m.add_function(wrap_pyfunction!(optimize_mesh_json, m)?)?;
    m.add_function(wrap_pyfunction!(optimize_file_json, m)?)?;
    m.add_function(wrap_pyfunction!(generate_calibration_coupon_json, m)?)?;
    m.add_function(wrap_pyfunction!(record_calibration_point_json, m)?)?;
    m.add_function(wrap_pyfunction!(evaluate_camera_still_json, m)?)?;
    m.add_function(wrap_pyfunction!(audit_gcode_json, m)?)?;
    Ok(())
}

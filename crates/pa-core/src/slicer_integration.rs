use crate::optimizer::OptimizationReport;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SlicerTarget {
    BambuStudio,
    OrcaSlicer,
}

impl SlicerTarget {
    pub fn label(self) -> &'static str {
        match self {
            Self::BambuStudio => "Bambu Studio",
            Self::OrcaSlicer => "OrcaSlicer",
        }
    }

    pub fn app_folder_name(self) -> &'static str {
        match self {
            Self::BambuStudio => "BambuStudio",
            Self::OrcaSlicer => "OrcaSlicer",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlicerInstallation {
    pub target: SlicerTarget,
    pub data_dir: PathBuf,
    pub user_profile_dirs: Vec<PathBuf>,
    pub executable: Option<PathBuf>,
    pub data_dir_exists: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportedPresetFiles {
    pub target: SlicerTarget,
    pub process_json_paths: Vec<PathBuf>,
    pub filament_json_paths: Vec<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GcodePostProcessResult {
    pub gcode_path: PathBuf,
    pub detected_filament: Option<String>,
    pub warnings: Vec<String>,
    pub aux_fan_commands_clamped: usize,
    pub modified: bool,
}

/// Resolves output directories inside the user-specified destination folder (never `%APPDATA%`)
/// along with auto-discovered slicer executables for launching `.3mf` projects.
pub fn discover_slicer(target: SlicerTarget) -> SlicerInstallation {
    discover_slicer_in(target, None)
}

pub fn discover_slicer_in(target: SlicerTarget, dest_dir: Option<&Path>) -> SlicerInstallation {
    let ws = crate::workspace::WorkspaceSettings::load().with_override_dir(dest_dir);
    let data_dir = ws.slicer_presets_dir(target.app_folder_name());
    let data_dir_exists = data_dir.exists();
    let user_profile_dirs = vec![data_dir.clone()];
    let executable = find_slicer_executable(target);

    SlicerInstallation {
        target,
        data_dir,
        user_profile_dirs,
        executable,
        data_dir_exists,
    }
}

pub fn resolve_slicer_data_dir(target: SlicerTarget) -> PathBuf {
    crate::workspace::WorkspaceSettings::load().slicer_presets_dir(target.app_folder_name())
}

pub fn resolve_orca_plugins_dir() -> PathBuf {
    crate::workspace::WorkspaceSettings::load().orca_plugins_dir()
}

fn find_slicer_executable(target: SlicerTarget) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();

    match target {
        SlicerTarget::BambuStudio => {
            if let Ok(pf) = env::var("ProgramFiles") {
                candidates.push(PathBuf::from(&pf).join("Bambu Studio").join("bambu-studio.exe"));
            }
            candidates.push(PathBuf::from(r"C:\Program Files\Bambu Studio\bambu-studio.exe"));
            if let Ok(local) = env::var("LOCALAPPDATA") {
                candidates.push(
                    PathBuf::from(&local)
                        .join("Programs")
                        .join("Bambu Studio")
                        .join("bambu-studio.exe"),
                );
            }
            candidates.push(PathBuf::from("/Applications/BambuStudio.app/Contents/MacOS/BambuStudio"));
            candidates.push(PathBuf::from("/usr/bin/bambu-studio"));
            candidates.push(PathBuf::from("/usr/local/bin/bambu-studio"));
        }
        SlicerTarget::OrcaSlicer => {
            if let Ok(pf) = env::var("ProgramFiles") {
                candidates.push(PathBuf::from(&pf).join("OrcaSlicer").join("orca-slicer.exe"));
            }
            candidates.push(PathBuf::from(r"C:\Program Files\OrcaSlicer\orca-slicer.exe"));
            if let Ok(local) = env::var("LOCALAPPDATA") {
                candidates.push(
                    PathBuf::from(&local)
                        .join("Programs")
                        .join("OrcaSlicer")
                        .join("orca-slicer.exe"),
                );
            }
            candidates.push(PathBuf::from("/Applications/OrcaSlicer.app/Contents/MacOS/OrcaSlicer"));
            candidates.push(PathBuf::from("/usr/bin/orca-slicer"));
            candidates.push(PathBuf::from("/usr/local/bin/orca-slicer"));
        }
    }

    candidates.into_iter().find(|p| p.is_file())
}

/// Launches Bambu Studio or OrcaSlicer with the specified `.3mf` or `.stl` file detached.
pub fn launch_in_slicer(target: SlicerTarget, project_file: &Path) -> Result<PathBuf> {
    let inst = discover_slicer(target);
    let exe = inst.executable.with_context(|| {
        format!(
            "Could not auto-locate {} executable. Open {} manually and load {}",
            target.label(),
            target.label(),
            project_file.display()
        )
    })?;
    Command::new(&exe)
        .arg(project_file)
        .spawn()
        .with_context(|| format!("Failed to launch {}", exe.display()))?;
    Ok(exe)
}

/// Builds a standalone Bambu Studio / OrcaSlicer User Process Preset JSON document.
pub fn build_process_preset_json(report: &OptimizationReport) -> Value {
    let p = &report.process;
    let compat_printer = report.request.nozzle.bambu_printer_preset_name();
    json!({
        "type": "process",
        "name": p.preset_name,
        "from": "User",
        "inherits": p.inherits,
        "version": "2.2.0.0",
        "is_custom_defined": "0",
        "print_settings_id": p.preset_name,
        "compatible_printers": [compat_printer],
        "layer_height": format!("{:.2}", p.layer_height_mm),
        "initial_layer_print_height": format!("{:.2}", p.initial_layer_height_mm),
        "line_width": format!("{:.2}", p.line_width_mm),
        "initial_layer_line_width": format!("{:.2}", p.initial_layer_line_width_mm),
        "outer_wall_line_width": format!("{:.2}", p.outer_wall_line_width_mm),
        "inner_wall_line_width": format!("{:.2}", p.inner_wall_line_width_mm),
        "top_surface_line_width": format!("{:.2}", p.top_surface_line_width_mm),
        "sparse_infill_line_width": format!("{:.2}", p.sparse_infill_line_width_mm),
        "wall_generator": p.wall_generator,
        "wall_loops": p.wall_loops.to_string(),
        "top_shell_layers": p.top_shell_layers.to_string(),
        "bottom_shell_layers": p.bottom_shell_layers.to_string(),
        "top_surface_pattern": p.top_surface_pattern,
        "internal_solid_infill_pattern": p.internal_solid_infill_pattern,
        "sparse_infill_density": format!("{}%", p.sparse_infill_density_percent),
        "sparse_infill_pattern": p.sparse_infill_pattern,
        "initial_layer_speed": p.initial_layer_speed_mms.to_string(),
        "initial_layer_infill_speed": p.initial_layer_infill_speed_mms.to_string(),
        "outer_wall_speed": p.outer_wall_speed_mms.to_string(),
        "inner_wall_speed": p.inner_wall_speed_mms.to_string(),
        "sparse_infill_speed": p.sparse_infill_speed_mms.to_string(),
        "internal_solid_infill_speed": p.internal_solid_infill_speed_mms.to_string(),
        "top_surface_speed": p.top_surface_speed_mms.to_string(),
        "bridge_speed": p.bridge_speed_mms.to_string(),
        "internal_bridge_speed": p.internal_bridge_speed_mms.to_string(),
        "overhang_1_4_speed": p.overhang_speeds_mms[0].to_string(),
        "overhang_2_4_speed": p.overhang_speeds_mms[1].to_string(),
        "overhang_3_4_speed": p.overhang_speeds_mms[2].to_string(),
        "overhang_4_4_speed": p.overhang_speeds_mms[3].to_string(),
        "thick_bridges": if p.thick_bridges { "1" } else { "0" },
        "bridge_flow": format!("{:.2}", p.bridge_flow),
        "default_acceleration": p.default_acceleration_mms2.to_string(),
        "outer_wall_acceleration": p.outer_wall_acceleration_mms2.to_string(),
        "enable_support": if p.enable_support { "1" } else { "0" },
        "support_type": p.support_type,
        "support_style": p.support_style,
        "support_threshold_angle": p.support_threshold_angle_deg.to_string(),
        "support_top_z_distance": format!("{:.2}", p.support_top_z_distance_mm),
        "support_bottom_z_distance": format!("{:.2}", p.support_bottom_z_distance_mm),
        "support_interface_top_layers": p.support_interface_top_layers.to_string(),
        "support_interface_bottom_layers": p.support_interface_bottom_layers.to_string(),
        "support_interface_pattern": p.support_interface_pattern,
        "support_interface_spacing": format!("{:.2}", p.support_interface_spacing_mm),
        "support_object_xy_distance": format!("{:.2}", p.support_object_xy_distance_mm),
        "support_expansion": format!("{:.1}", p.support_expansion_mm),
        "support_object_first_layer_gap": format!("{:.2}", p.support_object_first_layer_gap_mm),
        "independent_support_layer_height": if p.independent_support_layer_height { "1" } else { "0" },
        "brim_type": p.brim_type,
        "brim_width": format!("{:.1}", p.brim_width_mm),
        "elefant_foot_compensation": format!("{:.2}", p.elefant_foot_compensation_mm)
    })
}

/// Builds a standalone Bambu Studio / OrcaSlicer User Filament Preset JSON document.
pub fn build_filament_preset_json(report: &OptimizationReport) -> Value {
    let f = &report.filament_preset;
    let compat_printer = report.request.nozzle.bambu_printer_preset_name();
    let mut obj = json!({
        "type": "filament",
        "name": f.preset_name,
        "from": "User",
        "inherits": f.inherits,
        "version": "2.2.0.0",
        "is_custom_defined": "0",
        "filament_settings_id": [f.preset_name],
        "filament_type": [f.filament_type],
        "filament_density": [format!("{:.2}", f.density_g_cm3)],
        "compatible_printers": [compat_printer],
        "nozzle_temperature_initial_layer": [f.nozzle_temp_initial_c.to_string()],
        "nozzle_temperature": [f.nozzle_temp_c.to_string()],
        "textured_plate_temp_initial_layer": [f.bed_temp_initial_c.to_string()],
        "textured_plate_temp": [f.bed_temp_c.to_string()],
        "hot_plate_temp_initial_layer": [f.bed_temp_initial_c.to_string()],
        "hot_plate_temp": [f.bed_temp_c.to_string()],
        "eng_plate_temp_initial_layer": [f.bed_temp_initial_c.to_string()],
        "eng_plate_temp": [f.bed_temp_c.to_string()],
        "cool_plate_temp_initial_layer": [f.bed_temp_initial_c.to_string()],
        "cool_plate_temp": [f.bed_temp_c.to_string()],
        "filament_max_volumetric_speed": [format!("{:.1}", f.max_volumetric_speed_mm3s)],
        "filament_flow_ratio": [format!("{:.3}", f.flow_ratio)],
        "enable_pressure_advance": ["1"],
        "pressure_advance": [format!("{:.3}", f.pressure_advance)],
        "fan_min_speed": [f.fan_min_percent.to_string()],
        "fan_cooling_layer_time": [f.fan_min_layer_time_s.to_string()],
        "fan_max_speed": [f.fan_max_percent.to_string()],
        "slow_down_layer_time": [f.fan_max_layer_time_s.to_string()],
        "slow_down_for_layer_cooling": [if f.slow_down_for_layer_cooling { "1" } else { "0" }],
        "overhang_fan_speed": [f.overhang_fan_percent.to_string()],
        "close_fan_the_first_x_layers": [f.close_fan_first_layers.to_string()],
        "additional_cooling_fan_speed": [f.p1s_aux_fan_percent.to_string()]
    });

    if !f.inherit_p1s_default_retraction
        && let Some(map) = obj.as_object_mut()
    {
        map.insert(
            "filament_retraction_length".into(),
            json!([format!("{:.2}", f.retraction_length_mm)]),
        );
        map.insert(
            "filament_retraction_speed".into(),
            json!([f.retraction_speed_mms.to_string()]),
        );
        map.insert(
            "filament_z_hop".into(),
            json!([format!("{:.2}", f.z_hop_mm)]),
        );
        map.insert("filament_z_hop_types".into(), json!([f.z_hop_type]));
    }
    obj
}

fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | ';' => '_',
            _ => c,
        })
        .collect()
}

pub fn default_process_preset_filename(report: &OptimizationReport) -> String {
    format!("{}.json", sanitize_filename(&report.process.preset_name))
}

pub fn default_filament_preset_filename(report: &OptimizationReport) -> String {
    format!(
        "{}.json",
        sanitize_filename(&report.filament_preset.preset_name)
    )
}

/// Writes a standalone Bambu Studio / OrcaSlicer Print Settings (Process) `.json` file to any chosen path.
pub fn export_standalone_process_preset_file(
    report: &OptimizationReport,
    output_json_path: &Path,
) -> Result<PathBuf> {
    if let Some(parent) = output_json_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let proc_json = serde_json::to_string_pretty(&build_process_preset_json(report))?;
    fs::write(output_json_path, proc_json)?;

    // Also write `.info` sidecar next to it if placed inside a slicer `process` folder
    if output_json_path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .map(|n| n.eq_ignore_ascii_case("process"))
        .unwrap_or(false)
    {
        let sidecar = output_json_path.with_extension("info");
        let _ = fs::write(
            sidecar,
            "sync_info = \nuser_id = \nsetting_id = \nbase_id = \nupdated_time = 0\n",
        );
    }
    Ok(output_json_path.to_path_buf())
}

/// Writes a standalone Bambu Studio / OrcaSlicer Filament Profile `.json` file to any chosen path.
pub fn export_standalone_filament_preset_file(
    report: &OptimizationReport,
    output_json_path: &Path,
) -> Result<PathBuf> {
    if let Some(parent) = output_json_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let fil_json = serde_json::to_string_pretty(&build_filament_preset_json(report))?;
    fs::write(output_json_path, fil_json)?;

    if output_json_path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .map(|n| n.eq_ignore_ascii_case("filament"))
        .unwrap_or(false)
    {
        let sidecar = output_json_path.with_extension("info");
        let _ = fs::write(
            sidecar,
            "sync_info = \nuser_id = \nsetting_id = \nbase_id = \nupdated_time = 0\n",
        );
    }
    Ok(output_json_path.to_path_buf())
}

/// Exports ONLY the standalone Print Settings (Process) preset into `<Destination>/presets/<Slicer>/process/`.
pub fn export_process_preset_to_destination(
    report: &OptimizationReport,
    target: SlicerTarget,
    override_root: Option<&Path>,
) -> Result<PathBuf> {
    let base_dir = discover_slicer_in(target, override_root).data_dir;
    let proc_dir = base_dir.join("process");
    fs::create_dir_all(&proc_dir)?;
    let out_path = proc_dir.join(default_process_preset_filename(report));
    export_standalone_process_preset_file(report, &out_path)
}

/// Exports ONLY the standalone Filament Profile preset into `<Destination>/presets/<Slicer>/filament/`.
pub fn export_filament_preset_to_destination(
    report: &OptimizationReport,
    target: SlicerTarget,
    override_root: Option<&Path>,
) -> Result<PathBuf> {
    let base_dir = discover_slicer_in(target, override_root).data_dir;
    let fil_dir = base_dir.join("filament");
    fs::create_dir_all(&fil_dir)?;
    let out_path = fil_dir.join(default_filament_preset_filename(report));
    export_standalone_filament_preset_file(report, &out_path)
}

/// Exports the optimized process + filament user presets into the user-specified destination folder
/// (`override_root`, or the saved user destination folder in `WorkspaceSettings` — never `%APPDATA%`).
pub fn export_presets_to_slicer(
    report: &OptimizationReport,
    target: SlicerTarget,
    override_root: Option<&Path>,
) -> Result<ExportedPresetFiles> {
    let profile_dirs = discover_slicer_in(target, override_root).user_profile_dirs;

    let proc_json = serde_json::to_string_pretty(&build_process_preset_json(report))?;
    let fil_json = serde_json::to_string_pretty(&build_filament_preset_json(report))?;

    let proc_fname = default_process_preset_filename(report);
    let fil_fname = default_filament_preset_filename(report);

    let sidecar_info = "sync_info = \nuser_id = \nsetting_id = \nbase_id = \nupdated_time = 0\n";

    let mut process_json_paths = Vec::new();
    let mut filament_json_paths = Vec::new();

    for dir in profile_dirs {
        let proc_dir = dir.join("process");
        let fil_dir = dir.join("filament");
        fs::create_dir_all(&proc_dir)?;
        fs::create_dir_all(&fil_dir)?;

        let p_path = proc_dir.join(&proc_fname);
        fs::write(&p_path, &proc_json)?;
        let p_info = proc_dir.join(format!(
            "{}.info",
            sanitize_filename(&report.process.preset_name)
        ));
        let _ = fs::write(p_info, sidecar_info);
        process_json_paths.push(p_path);

        let f_path = fil_dir.join(&fil_fname);
        fs::write(&f_path, &fil_json)?;
        let f_info = fil_dir.join(format!(
            "{}.info",
            sanitize_filename(&report.filament_preset.preset_name)
        ));
        let _ = fs::write(f_info, sidecar_info);
        filament_json_paths.push(f_path);
    }

    Ok(ExportedPresetFiles {
        target,
        process_json_paths,
        filament_json_paths,
    })
}

/// G-code post-processor compatible with Bambu Studio & OrcaSlicer `Post-processing scripts`:
/// Audits P1S + AMS + Creality Dryer safety rules and optionally clamps hazardous P1S Aux fan commands on ABS/ASA/PETG/TPU.
pub fn post_process_gcode(gcode_path: &Path, enforce_p1s_safety: bool) -> Result<GcodePostProcessResult> {
    let raw = fs::read_to_string(gcode_path)
        .with_context(|| format!("Failed to read G-code {}", gcode_path.display()))?;

    let mut detected_filament: Option<String> = None;
    let mut uses_ams_slot = false;
    let mut warnings = Vec::new();

    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("; filament_type =") {
            let val = rest.trim().trim_matches('"').split(';').next().unwrap_or("").trim();
            if !val.is_empty() {
                detected_filament = Some(val.to_ascii_uppercase());
            }
        }
        // Bambu AMS toolchange `M620 S0`..`S15` (whereas `M620 S255` is External Spool / Creality Dryer bypass)
        if let Some(rest) = trimmed.strip_prefix("M620 S") {
            let slot_tok = rest.split_whitespace().next().unwrap_or("");
            if let Ok(slot_num) = slot_tok.parse::<u32>()
                && slot_num < 254
            {
                uses_ams_slot = true;
            }
        }
    }

    let fil_upper = detected_filament.clone().unwrap_or_default();
    if fil_upper.contains("TPU") && uses_ams_slot {
        warnings.push(
            "CRITICAL P1S AMS ALERT: G-code selects an AMS slot (M620 S0-S3) with TPU! Feed directly from your Creality Dryer via External Spool (S255) to prevent an AMS hub jam."
                .to_string(),
        );
    }

    let clamp_aux_fan = enforce_p1s_safety
        && (fil_upper.contains("ABS")
            || fil_upper.contains("ASA")
            || fil_upper.contains("PETG")
            || fil_upper.contains("TPU"));

    let mut aux_fan_commands_clamped = 0usize;
    let mut out_lines: Vec<String> = Vec::with_capacity(raw.lines().count() + 12);

    out_lines.push("; === PrintingAssistant P1S + AMS + Creality Dryer Audit ===".to_string());
    out_lines.push(format!(
        "; Detected Material: {}",
        if fil_upper.is_empty() { "Unknown" } else { &fil_upper }
    ));
    for w in &warnings {
        out_lines.push(format!("; WARNING: {}", w));
    }
    out_lines.push("; ==========================================================".to_string());

    for line in raw.lines() {
        let trimmed = line.trim_start();
        // M106 P2 S<val> controls the Bambu Lab P1S Left-Wall Auxiliary Part Cooling Fan!
        if clamp_aux_fan && trimmed.starts_with("M106 P2 S") {
            let speed_str = trimmed
                .trim_start_matches("M106 P2 S")
                .split_whitespace()
                .next()
                .unwrap_or("0");
            if let Ok(spd) = speed_str.parse::<u32>()
                && spd > 0
            {
                aux_fan_commands_clamped += 1;
                out_lines.push(format!(
                    "M106 P2 S0 ; [PrintingAssistant] Clamped P1S Aux fan from S{} to S0 for {} warp protection",
                    spd, fil_upper
                ));
                continue;
            }
        }
        out_lines.push(line.to_string());
    }

    if aux_fan_commands_clamped > 0 {
        warnings.push(format!(
            "Clamped {} P1S Aux fan (M106 P2) commands to 0% to prevent asymmetric warping on {}.",
            aux_fan_commands_clamped, fil_upper
        ));
    }

    let mut final_text = out_lines.join("\n");
    final_text.push('\n');
    fs::write(gcode_path, final_text)?;

    let _ = Map::<String, Value>::new();

    Ok(GcodePostProcessResult {
        gcode_path: gcode_path.to_path_buf(),
        detected_filament,
        warnings,
        aux_fan_commands_clamped,
        modified: true,
    })
}

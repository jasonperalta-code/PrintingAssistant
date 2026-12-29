use crate::brand_specs::{
    FilamentBrandSpec, SpeedGrade, builtin_brand_catalog, default_brand_for_material,
};
use crate::hardware::{BuildPlate, CrealityDryerPlan, FeedRoute, FilamentType, P1sNozzle, PrintIntent};
use crate::mesh::{MeshAnalysis, TriangleMesh};
use crate::orientation::{OrientationCandidate, optimize_orientation};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptimizationRequest {
    pub nozzle: P1sNozzle,
    pub build_plate: BuildPlate,
    pub brand_spec: FilamentBrandSpec,
    pub feed_route: FeedRoute,
    pub intent: PrintIntent,
    /// Optional explicit layer height override (e.g., `Some(0.24)` for 0.24mm draft/flat-plate tuning).
    pub layer_height_override_mm: Option<f32>,
}

impl OptimizationRequest {
    pub fn with_material(
        nozzle: P1sNozzle,
        build_plate: BuildPlate,
        material: FilamentType,
        feed_route: FeedRoute,
        intent: PrintIntent,
    ) -> Self {
        Self {
            nozzle,
            build_plate,
            brand_spec: default_brand_for_material(material),
            feed_route,
            intent,
            layer_height_override_mm: None,
        }
    }

    pub fn material(&self) -> FilamentType {
        self.brand_spec.material
    }
}

impl Default for OptimizationRequest {
    fn default() -> Self {
        let default_brand = builtin_brand_catalog()
            .into_iter()
            .find(|b| b.id == "creality-ender-petg")
            .unwrap_or_else(|| default_brand_for_material(FilamentType::Petg));
        Self {
            nozzle: P1sNozzle::Nozzle04Hardened,
            build_plate: BuildPlate::TexturedPei,
            brand_spec: default_brand,
            feed_route: FeedRoute::CrealityDryerToAms,
            intent: PrintIntent::Balanced,
            layer_height_override_mm: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AlertSeverity {
    CriticalInterlock,
    Warning,
    Info,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChecklistItem {
    pub severity: AlertSeverity,
    pub title: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingRationale {
    pub category: String,
    pub setting: String,
    pub value: String,
    pub why: String,
}

/// Optional zero-scar AMS multi-material support interface recipe (e.g. PLA interface for PETG).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AmsDissimilarInterfaceOption {
    pub interface_material: String,
    pub top_z_distance_mm: f32,
    pub top_interface_spacing_mm: f32,
    pub top_interface_layers: u32,
    pub flushing_volume_mm3: [u32; 2],
    pub summary: String,
}

/// Optimized Bambu Studio / OrcaSlicer Process (Print) parameters.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessPresetOptimization {
    pub preset_name: String,
    pub inherits: String,
    pub layer_height_mm: f32,
    pub initial_layer_height_mm: f32,
    pub use_variable_layer_height: bool,
    pub line_width_mm: f32,
    pub initial_layer_line_width_mm: f32,
    pub outer_wall_line_width_mm: f32,
    pub inner_wall_line_width_mm: f32,
    pub top_surface_line_width_mm: f32,
    pub sparse_infill_line_width_mm: f32,
    pub wall_generator: String,
    pub wall_loops: u32,
    pub top_shell_layers: u32,
    pub bottom_shell_layers: u32,
    pub top_surface_pattern: String,
    pub internal_solid_infill_pattern: String,
    pub sparse_infill_density_percent: u32,
    pub sparse_infill_pattern: String,
    pub initial_layer_speed_mms: u32,
    pub initial_layer_infill_speed_mms: u32,
    pub outer_wall_speed_mms: u32,
    pub inner_wall_speed_mms: u32,
    pub sparse_infill_speed_mms: u32,
    pub internal_solid_infill_speed_mms: u32,
    pub top_surface_speed_mms: u32,
    pub bridge_speed_mms: u32,
    pub internal_bridge_speed_mms: u32,
    pub overhang_speeds_mms: [u32; 4],
    pub thick_bridges: bool,
    pub bridge_flow: f32,
    pub default_acceleration_mms2: u32,
    pub outer_wall_acceleration_mms2: u32,
    pub enable_support: bool,
    pub support_type: String,
    pub support_style: String,
    pub support_threshold_angle_deg: u32,
    pub support_top_z_distance_mm: f32,
    pub support_bottom_z_distance_mm: f32,
    pub support_interface_top_layers: u32,
    pub support_interface_bottom_layers: u32,
    pub support_interface_pattern: String,
    pub support_interface_spacing_mm: f32,
    pub support_object_xy_distance_mm: f32,
    pub support_expansion_mm: f32,
    pub support_object_first_layer_gap_mm: f32,
    pub independent_support_layer_height: bool,
    pub ams_dissimilar_interface: Option<AmsDissimilarInterfaceOption>,
    pub brim_type: String,
    pub brim_width_mm: f32,
    pub elefant_foot_compensation_mm: f32,
}

/// Optimized Bambu Studio / OrcaSlicer Filament parameters adapted to exact brand specifications.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilamentPresetOptimization {
    pub preset_name: String,
    pub inherits: String,
    pub brand_display: String,
    pub filament_type: String,
    pub density_g_cm3: f32,
    pub nozzle_temp_initial_c: u32,
    pub nozzle_temp_c: u32,
    pub bed_temp_initial_c: u32,
    pub bed_temp_c: u32,
    pub max_volumetric_speed_mm3s: f32,
    pub flow_ratio: f32,
    pub tuned_flow_range: [f32; 2],
    pub pressure_advance: f32,
    pub fan_min_percent: u32,
    pub fan_min_layer_time_s: u32,
    pub fan_max_percent: u32,
    pub fan_max_layer_time_s: u32,
    pub overhang_fan_percent: u32,
    pub slow_down_for_layer_cooling: bool,
    pub close_fan_first_layers: u32,
    /// Bambu Lab P1S left-side Auxiliary part cooling fan (`additional_cooling_fan_speed`).
    pub p1s_aux_fan_percent: u32,
    pub p1s_exhaust_fan_percent: u32,
    pub enclosure_venting_advice: String,
    pub inherit_p1s_default_retraction: bool,
    pub retraction_length_mm: f32,
    pub retraction_speed_mms: u32,
    pub z_hop_mm: f32,
    pub z_hop_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptimizationReport {
    pub model_name: String,
    pub request: OptimizationRequest,
    pub recommended_nozzle: P1sNozzle,
    pub nozzle_recommendation_reason: String,
    pub imported_orientation: OrientationCandidate,
    pub best_orientation: OrientationCandidate,
    pub top_orientations: Vec<OrientationCandidate>,
    pub overhang_reduction_percent: f32,
    pub estimated_print_time_minutes: f32,
    pub estimated_filament_grams: f32,
    pub process: ProcessPresetOptimization,
    pub filament_preset: FilamentPresetOptimization,
    pub dryer_plan: CrealityDryerPlan,
    pub checklist: Vec<ChecklistItem>,
    pub rationales: Vec<SettingRationale>,
}

/// Optional manual user fine-tuning overrides applied in the Standalone Tuning & Profiles workspace.
/// Works independently of any 3D model and propagates into both standalone preset exports and `.3mf` files.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UserTuningOverrides {
    pub nozzle_temp_initial_c: Option<u32>,
    pub nozzle_temp_c: Option<u32>,
    pub bed_temp_initial_c: Option<u32>,
    pub bed_temp_c: Option<u32>,
    pub flow_ratio: Option<f32>,
    pub pressure_advance: Option<f32>,
    pub max_volumetric_speed_mm3s: Option<f32>,
    pub fan_min_percent: Option<u32>,
    pub fan_max_percent: Option<u32>,
    pub overhang_fan_percent: Option<u32>,
    pub p1s_aux_fan_percent: Option<u32>,
    pub wall_loops: Option<u32>,
    pub top_shell_layers: Option<u32>,
    pub bottom_shell_layers: Option<u32>,
    pub sparse_infill_density_percent: Option<u32>,
    pub sparse_infill_pattern: Option<String>,
    pub top_surface_pattern: Option<String>,
    pub top_surface_speed_mms: Option<u32>,
    pub outer_wall_speed_mms: Option<u32>,
    pub inner_wall_speed_mms: Option<u32>,
    pub bridge_speed_mms: Option<u32>,
    pub enable_support: Option<bool>,
    pub support_style: Option<String>,
    pub support_top_z_distance_mm: Option<f32>,
    pub brim_type: Option<String>,
}

impl UserTuningOverrides {
    pub fn has_any(&self) -> bool {
        self.nozzle_temp_initial_c.is_some()
            || self.nozzle_temp_c.is_some()
            || self.bed_temp_initial_c.is_some()
            || self.bed_temp_c.is_some()
            || self.flow_ratio.is_some()
            || self.pressure_advance.is_some()
            || self.max_volumetric_speed_mm3s.is_some()
            || self.fan_min_percent.is_some()
            || self.fan_max_percent.is_some()
            || self.overhang_fan_percent.is_some()
            || self.p1s_aux_fan_percent.is_some()
            || self.wall_loops.is_some()
            || self.top_shell_layers.is_some()
            || self.bottom_shell_layers.is_some()
            || self.sparse_infill_density_percent.is_some()
            || self.sparse_infill_pattern.is_some()
            || self.top_surface_pattern.is_some()
            || self.top_surface_speed_mms.is_some()
            || self.outer_wall_speed_mms.is_some()
            || self.inner_wall_speed_mms.is_some()
            || self.bridge_speed_mms.is_some()
            || self.enable_support.is_some()
            || self.support_style.is_some()
            || self.support_top_z_distance_mm.is_some()
            || self.brim_type.is_some()
    }
}

fn merge_semicolon_keys(existing: &str, added: &[&str]) -> String {
    let mut keys: Vec<String> = existing
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    for &k in added {
        if !keys.iter().any(|e| e == k) {
            keys.push(k.to_string());
        }
    }
    keys.sort();
    keys.dedup();
    keys.join(";")
}

impl OptimizationReport {
    /// Applies any manual user tuning adjustments on top of the synthesized report.
    pub fn apply_user_tuning(&mut self, ov: &UserTuningOverrides) {
        if let Some(v) = ov.nozzle_temp_initial_c {
            self.filament_preset.nozzle_temp_initial_c = v;
        }
        if let Some(v) = ov.nozzle_temp_c {
            self.filament_preset.nozzle_temp_c = v;
        }
        if let Some(v) = ov.bed_temp_initial_c {
            self.filament_preset.bed_temp_initial_c = v;
        }
        if let Some(v) = ov.bed_temp_c {
            self.filament_preset.bed_temp_c = v;
        }
        if let Some(v) = ov.flow_ratio {
            self.filament_preset.flow_ratio = round3(v);
        }
        if let Some(v) = ov.pressure_advance {
            self.filament_preset.pressure_advance = round3(v);
        }
        if let Some(v) = ov.max_volumetric_speed_mm3s {
            self.filament_preset.max_volumetric_speed_mm3s = (v * 10.0).round() / 10.0;
        }
        if let Some(v) = ov.fan_min_percent {
            self.filament_preset.fan_min_percent = v;
        }
        if let Some(v) = ov.fan_max_percent {
            self.filament_preset.fan_max_percent = v;
        }
        if let Some(v) = ov.overhang_fan_percent {
            self.filament_preset.overhang_fan_percent = v;
        }
        if let Some(v) = ov.p1s_aux_fan_percent {
            self.filament_preset.p1s_aux_fan_percent = v;
        }
        if let Some(v) = ov.wall_loops {
            self.process.wall_loops = v;
        }
        if let Some(v) = ov.top_shell_layers {
            self.process.top_shell_layers = v;
        }
        if let Some(v) = ov.bottom_shell_layers {
            self.process.bottom_shell_layers = v;
        }
        if let Some(v) = ov.sparse_infill_density_percent {
            self.process.sparse_infill_density_percent = v;
        }
        if let Some(ref v) = ov.sparse_infill_pattern {
            self.process.sparse_infill_pattern = v.clone();
        }
        if let Some(ref v) = ov.top_surface_pattern {
            self.process.top_surface_pattern = v.clone();
        }
        if let Some(v) = ov.top_surface_speed_mms {
            self.process.top_surface_speed_mms = v;
        }
        if let Some(v) = ov.outer_wall_speed_mms {
            self.process.outer_wall_speed_mms = v;
        }
        if let Some(v) = ov.inner_wall_speed_mms {
            self.process.inner_wall_speed_mms = v;
        }
        if let Some(v) = ov.bridge_speed_mms {
            self.process.bridge_speed_mms = v;
        }
        if let Some(v) = ov.enable_support {
            self.process.enable_support = v;
        }
        if let Some(ref v) = ov.support_style {
            self.process.support_style = v.clone();
        }
        if let Some(v) = ov.support_top_z_distance_mm {
            self.process.support_top_z_distance_mm = round2(v);
        }
        if let Some(ref v) = ov.brim_type {
            self.process.brim_type = v.clone();
            if v == "no_brim" {
                self.process.brim_width_mm = 0.0;
            } else if self.process.brim_width_mm < 1.0 {
                self.process.brim_width_mm = 5.0;
            }
        }
    }

    /// Produces a full Bambu Studio & OrcaSlicer `Metadata/project_settings.config` dictionary,
    /// complete with `printer_settings_id`, `print_settings_id`, `filament_settings_id`,
    /// `inherits_group`, and `different_settings_to_system` (`[process, filament_1..N, printer]`)
    /// so the slicer GUI retains and highlights every embedded print setting and filament parameter upon opening!
    pub fn build_3mf_project_settings_config(
        &self,
        existing: Option<&Map<String, Value>>,
        include_process: bool,
        include_filament: bool,
    ) -> Map<String, Value> {
        let p = &self.process;
        let f = &self.filament_preset;
        let mut m = existing.cloned().unwrap_or_default();

        let slot_count = m
            .get("filament_settings_id")
            .and_then(|v| v.as_array())
            .map(|a| a.len())
            .unwrap_or(1)
            .max(1);

        let printer_preset = self.request.nozzle.bambu_printer_preset_name().to_string();
        let nozzle_var = self.request.nozzle.nozzle_variant_str().to_string();
        let nozzle_type = self.request.nozzle.nozzle_type_slicer_tag().to_string();

        // Core P1S Machine identity (never modifies G-code blocks, avoiding any Modified G-code security dialog)
        m.insert("printer_model".into(), json!("Bambu Lab P1S"));
        m.insert("printer_variant".into(), json!(nozzle_var));
        m.insert("printer_settings_id".into(), json!(printer_preset));
        m.insert(
            "nozzle_diameter".into(),
            json!([self.request.nozzle.nozzle_variant_str()]),
        );
        m.insert("nozzle_type".into(), json!(nozzle_type));
        m.insert(
            "curr_bed_type".into(),
            json!(self.request.build_plate.slicer_curr_bed_type()),
        );
        let printer_diff_keys: &[&str] = &["curr_bed_type", "nozzle_type"];

        let mut proc_diff_keys: Vec<&str> = Vec::new();
        if include_process {
            m.insert("print_settings_id".into(), json!(p.inherits));

            macro_rules! set_proc {
                ($key:literal, $val:expr) => {{
                    m.insert($key.into(), $val);
                    proc_diff_keys.push($key);
                }};
            }

            set_proc!("layer_height", json!(format!("{:.2}", p.layer_height_mm)));
            set_proc!(
                "initial_layer_print_height",
                json!(format!("{:.2}", p.initial_layer_height_mm))
            );
            set_proc!("line_width", json!(format!("{:.2}", p.line_width_mm)));
            set_proc!(
                "initial_layer_line_width",
                json!(format!("{:.2}", p.initial_layer_line_width_mm))
            );
            set_proc!(
                "outer_wall_line_width",
                json!(format!("{:.2}", p.outer_wall_line_width_mm))
            );
            set_proc!(
                "inner_wall_line_width",
                json!(format!("{:.2}", p.inner_wall_line_width_mm))
            );
            set_proc!(
                "top_surface_line_width",
                json!(format!("{:.2}", p.top_surface_line_width_mm))
            );
            set_proc!(
                "sparse_infill_line_width",
                json!(format!("{:.2}", p.sparse_infill_line_width_mm))
            );
            set_proc!("wall_generator", json!(p.wall_generator));
            set_proc!("wall_loops", json!(p.wall_loops.to_string()));
            set_proc!("top_shell_layers", json!(p.top_shell_layers.to_string()));
            set_proc!(
                "bottom_shell_layers",
                json!(p.bottom_shell_layers.to_string())
            );
            set_proc!("top_surface_pattern", json!(p.top_surface_pattern));
            set_proc!(
                "internal_solid_infill_pattern",
                json!(p.internal_solid_infill_pattern)
            );
            set_proc!(
                "sparse_infill_density",
                json!(format!("{}%", p.sparse_infill_density_percent))
            );
            set_proc!("sparse_infill_pattern", json!(p.sparse_infill_pattern));
            set_proc!(
                "initial_layer_speed",
                json!(p.initial_layer_speed_mms.to_string())
            );
            set_proc!(
                "initial_layer_infill_speed",
                json!(p.initial_layer_infill_speed_mms.to_string())
            );
            set_proc!("outer_wall_speed", json!(p.outer_wall_speed_mms.to_string()));
            set_proc!("inner_wall_speed", json!(p.inner_wall_speed_mms.to_string()));
            set_proc!(
                "sparse_infill_speed",
                json!(p.sparse_infill_speed_mms.to_string())
            );
            set_proc!(
                "internal_solid_infill_speed",
                json!(p.internal_solid_infill_speed_mms.to_string())
            );
            set_proc!(
                "top_surface_speed",
                json!(p.top_surface_speed_mms.to_string())
            );
            set_proc!("bridge_speed", json!(p.bridge_speed_mms.to_string()));
            set_proc!(
                "internal_bridge_speed",
                json!(p.internal_bridge_speed_mms.to_string())
            );
            set_proc!(
                "overhang_1_4_speed",
                json!(p.overhang_speeds_mms[0].to_string())
            );
            set_proc!(
                "overhang_2_4_speed",
                json!(p.overhang_speeds_mms[1].to_string())
            );
            set_proc!(
                "overhang_3_4_speed",
                json!(p.overhang_speeds_mms[2].to_string())
            );
            set_proc!(
                "overhang_4_4_speed",
                json!(p.overhang_speeds_mms[3].to_string())
            );
            set_proc!(
                "thick_bridges",
                json!(if p.thick_bridges { "1" } else { "0" })
            );
            set_proc!("bridge_flow", json!(format!("{:.2}", p.bridge_flow)));
            set_proc!(
                "default_acceleration",
                json!(p.default_acceleration_mms2.to_string())
            );
            set_proc!(
                "outer_wall_acceleration",
                json!(p.outer_wall_acceleration_mms2.to_string())
            );
            set_proc!(
                "enable_support",
                json!(if p.enable_support { "1" } else { "0" })
            );
            set_proc!("support_type", json!(p.support_type));
            set_proc!("support_style", json!(p.support_style));
            set_proc!(
                "support_threshold_angle",
                json!(p.support_threshold_angle_deg.to_string())
            );
            if p.enable_support {
                set_proc!("support_remove_small_overhang", json!("0"));
            }
            set_proc!(
                "support_top_z_distance",
                json!(format!("{:.2}", p.support_top_z_distance_mm))
            );
            set_proc!(
                "support_bottom_z_distance",
                json!(format!("{:.2}", p.support_bottom_z_distance_mm))
            );
            set_proc!(
                "support_interface_top_layers",
                json!(p.support_interface_top_layers.to_string())
            );
            set_proc!(
                "support_interface_bottom_layers",
                json!(p.support_interface_bottom_layers.to_string())
            );
            set_proc!(
                "support_interface_pattern",
                json!(p.support_interface_pattern)
            );
            set_proc!(
                "support_interface_spacing",
                json!(format!("{:.2}", p.support_interface_spacing_mm))
            );
            set_proc!(
                "support_object_xy_distance",
                json!(format!("{:.2}", p.support_object_xy_distance_mm))
            );
            set_proc!(
                "support_expansion",
                json!(format!("{:.1}", p.support_expansion_mm))
            );
            set_proc!(
                "support_object_first_layer_gap",
                json!(format!("{:.2}", p.support_object_first_layer_gap_mm))
            );
            set_proc!(
                "independent_support_layer_height",
                json!(if p.independent_support_layer_height {
                    "1"
                } else {
                    "0"
                })
            );
            set_proc!("brim_type", json!(p.brim_type));
            set_proc!("brim_width", json!(format!("{:.1}", p.brim_width_mm)));
            set_proc!(
                "elefant_foot_compensation",
                json!(format!("{:.2}", p.elefant_foot_compensation_mm))
            );
        }

        let mut fil_diff_keys: Vec<&str> = Vec::new();
        let rep_slots = |val: String| -> Value {
            Value::Array(vec![Value::String(val); slot_count])
        };

        if include_filament {
            m.insert("filament_settings_id".into(), rep_slots(f.inherits.clone()));
            m.insert("filament_type".into(), rep_slots(f.filament_type.clone()));
            m.insert(
                "filament_vendor".into(),
                rep_slots(self.request.brand_spec.brand.clone()),
            );

            macro_rules! set_fil {
                ($key:literal, $val:expr) => {{
                    m.insert($key.into(), rep_slots($val));
                    fil_diff_keys.push($key);
                }};
            }

            set_fil!("filament_density", format!("{:.2}", f.density_g_cm3));
            set_fil!(
                "nozzle_temperature_initial_layer",
                f.nozzle_temp_initial_c.to_string()
            );
            set_fil!("nozzle_temperature", f.nozzle_temp_c.to_string());
            set_fil!(
                "textured_plate_temp_initial_layer",
                f.bed_temp_initial_c.to_string()
            );
            set_fil!("textured_plate_temp", f.bed_temp_c.to_string());
            set_fil!(
                "hot_plate_temp_initial_layer",
                f.bed_temp_initial_c.to_string()
            );
            set_fil!("hot_plate_temp", f.bed_temp_c.to_string());
            set_fil!(
                "eng_plate_temp_initial_layer",
                f.bed_temp_initial_c.to_string()
            );
            set_fil!("eng_plate_temp", f.bed_temp_c.to_string());
            set_fil!(
                "cool_plate_temp_initial_layer",
                f.bed_temp_initial_c.to_string()
            );
            set_fil!("cool_plate_temp", f.bed_temp_c.to_string());
            set_fil!(
                "filament_max_volumetric_speed",
                format!("{:.1}", f.max_volumetric_speed_mm3s)
            );
            set_fil!("filament_flow_ratio", format!("{:.3}", f.flow_ratio));
            set_fil!("enable_pressure_advance", "1".to_string());
            set_fil!("pressure_advance", format!("{:.3}", f.pressure_advance));
            set_fil!("fan_min_speed", f.fan_min_percent.to_string());
            set_fil!(
                "fan_cooling_layer_time",
                f.fan_min_layer_time_s.to_string()
            );
            set_fil!("fan_max_speed", f.fan_max_percent.to_string());
            set_fil!(
                "slow_down_layer_time",
                f.fan_max_layer_time_s.to_string()
            );
            set_fil!(
                "slow_down_for_layer_cooling",
                if f.slow_down_for_layer_cooling {
                    "1".to_string()
                } else {
                    "0".to_string()
                }
            );
            set_fil!("overhang_fan_speed", f.overhang_fan_percent.to_string());
            set_fil!(
                "close_fan_the_first_x_layers",
                f.close_fan_first_layers.to_string()
            );
            set_fil!(
                "additional_cooling_fan_speed",
                f.p1s_aux_fan_percent.to_string()
            );

            if !f.inherit_p1s_default_retraction {
                set_fil!(
                    "filament_retraction_length",
                    format!("{:.2}", f.retraction_length_mm)
                );
                set_fil!(
                    "filament_retraction_speed",
                    f.retraction_speed_mms.to_string()
                );
                set_fil!("filament_z_hop", format!("{:.2}", f.z_hop_mm));
                set_fil!("filament_z_hop_types", f.z_hop_type.clone());
            }
        }

        // Synchronize `inherits_group` and `different_settings_to_system` (`[process, filament_1..N, printer]`)
        // so Bambu Studio and OrcaSlicer keep every single embedded override active in the GUI!
        let total_groups = slot_count + 2;
        let old_diffs: Vec<String> = m
            .get("different_settings_to_system")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .map(|x| x.as_str().unwrap_or("").to_string())
                    .collect()
            })
            .unwrap_or_default();

        let mut new_diffs = Vec::with_capacity(total_groups);
        let prev_proc_diff = old_diffs.first().map(String::as_str).unwrap_or("");
        new_diffs.push(Value::String(if include_process {
            merge_semicolon_keys(prev_proc_diff, &proc_diff_keys)
        } else {
            prev_proc_diff.to_string()
        }));

        for slot_idx in 0..slot_count {
            let prev_fil_diff = old_diffs
                .get(1 + slot_idx)
                .map(String::as_str)
                .unwrap_or("");
            new_diffs.push(Value::String(if include_filament {
                merge_semicolon_keys(prev_fil_diff, &fil_diff_keys)
            } else {
                prev_fil_diff.to_string()
            }));
        }

        let prev_printer_diff = if old_diffs.len() >= total_groups {
            old_diffs.last().map(String::as_str).unwrap_or("")
        } else {
            ""
        };
        new_diffs.push(Value::String(merge_semicolon_keys(
            prev_printer_diff,
            printer_diff_keys,
        )));
        m.insert("different_settings_to_system".into(), Value::Array(new_diffs));

        let old_inherits: Vec<String> = m
            .get("inherits_group")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .map(|x| x.as_str().unwrap_or("").to_string())
                    .collect()
            })
            .unwrap_or_default();
        let mut new_inherits = Vec::with_capacity(total_groups);
        new_inherits.push(Value::String(if include_process {
            p.inherits.clone()
        } else {
            old_inherits
                .first()
                .cloned()
                .unwrap_or_else(|| p.inherits.clone())
        }));
        for slot_idx in 0..slot_count {
            new_inherits.push(Value::String(if include_filament {
                f.inherits.clone()
            } else {
                old_inherits
                    .get(1 + slot_idx)
                    .cloned()
                    .unwrap_or_else(|| f.inherits.clone())
            }));
        }
        new_inherits.push(Value::String(
            self.request
                .nozzle
                .bambu_printer_preset_name()
                .to_string(),
        ));
        m.insert("inherits_group".into(), Value::Array(new_inherits));

        m
    }

    /// Produces the combined Bambu Studio / OrcaSlicer `Metadata/project_settings.config` key-value overrides.
    pub fn to_slicer_project_overrides(&self) -> Map<String, Value> {
        self.build_3mf_project_settings_config(None, true, true)
    }
}

/// Synthesizes a pure, geometry-neutral **Standalone Filament Profile & Print Settings Process Profile**
/// for the Bambu Lab P1S + AMS + Creality Dryer without requiring any 3D model to be loaded!
pub fn run_standalone_profile_tuning(req: &OptimizationRequest) -> OptimizationReport {
    // Neutral 35x35x35 mm reference block (no overhangs, no wide-flat plate override, no pockets, no cage cavity)
    let [x0, y0, z0] = [0.0f32, 0.0, 0.0];
    let [x1, y1, z1] = [35.0f32, 35.0, 35.0];
    let neutral_mesh = TriangleMesh {
        name: "Baseline".into(),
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
    };
    let mut rep = run_full_optimization(&neutral_mesh, req);
    rep.process.preset_name = format!(
        "PA P1S {:.2}mm {} {}",
        rep.process.layer_height_mm, req.brand_spec.brand, req.brand_spec.line
    );
    rep
}

pub fn run_full_optimization(mesh: &TriangleMesh, req: &OptimizationRequest) -> OptimizationReport {
    let material = req.material();
    let (best_orientation, top_orientations, imported_orientation) =
        optimize_orientation(mesh, req.nozzle, material, req.intent);

    let a = &best_orientation.analysis;
    let (recommended_nozzle, nozzle_recommendation_reason) = recommend_ideal_nozzle(a, req);

    let imp_oh = imported_orientation.analysis.overhang_area_45_mm2;
    let best_oh = a.overhang_area_45_mm2;
    let overhang_reduction_percent = if imp_oh > 1.0 {
        (((imp_oh - best_oh) / imp_oh) * 100.0).clamp(-100.0, 100.0)
    } else {
        0.0
    };

    let dryer_plan = CrealityDryerPlan::build_for_brand(&req.brand_spec, req.feed_route);
    let mut rationales = Vec::new();
    let mut checklist = Vec::new();

    // Resolve target layer height first so filament MVS & thermal coupling know if we are running thick 0.24mm passes!
    let target_layer_height_mm = resolve_target_layer_height(req, a);

    let filament_preset = synthesize_filament_preset(
        req,
        a,
        target_layer_height_mm,
        &dryer_plan,
        &mut rationales,
    );

    let process = synthesize_process_preset(
        &mesh.name,
        req,
        a,
        target_layer_height_mm,
        &best_orientation,
        &filament_preset,
        &dryer_plan,
        &mut rationales,
    );

    populate_hardware_checklist(
        &mesh.name,
        req,
        recommended_nozzle,
        &nozzle_recommendation_reason,
        a,
        &dryer_plan,
        &filament_preset,
        &mut checklist,
    );

    // Estimate material weight using exact brand density (e.g. 1.23 g/cm³ for Creality Ender PETG) & print time
    let shell_frac = ((process.wall_loops as f32 * process.line_width_mm * a.surface_area_mm2)
        / a.volume_mm3.max(1.0))
    .clamp(0.15, 0.85);
    let infill_frac = (1.0 - shell_frac) * (process.sparse_infill_density_percent as f32 / 100.0);
    let support_factor = if process.enable_support { 1.15 } else { 1.01 };
    let effective_plastic_mm3 =
        a.volume_mm3 * (shell_frac + infill_frac).clamp(0.18, 1.0) * support_factor;
    let estimated_filament_grams =
        (effective_plastic_mm3 / 1000.0) * req.brand_spec.density_g_cm3;

    let avg_flow_mm3s = (filament_preset.max_volumetric_speed_mm3s * 0.55)
        .min(
            process.inner_wall_speed_mms as f32
                * process.layer_height_mm
                * process.inner_wall_line_width_mm
                * 0.65,
        )
        .max(0.8);
    let estimated_print_time_minutes = 6.5 + (effective_plastic_mm3 / avg_flow_mm3s) / 60.0;

    OptimizationReport {
        model_name: mesh.name.clone(),
        request: req.clone(),
        recommended_nozzle,
        nozzle_recommendation_reason,
        imported_orientation,
        best_orientation,
        top_orientations,
        overhang_reduction_percent,
        estimated_print_time_minutes,
        estimated_filament_grams,
        process,
        filament_preset,
        dryer_plan,
        checklist,
        rationales,
    }
}

fn resolve_target_layer_height(req: &OptimizationRequest, a: &MeshAnalysis) -> f32 {
    let d = req.nozzle.diameter_mm();
    let (min_lh, max_lh) = req.nozzle.layer_height_bounds();
    if let Some(override_lh) = req.layer_height_override_mm {
        return round2(override_lh.clamp(min_lh, max_lh));
    }
    let raw_lh = match req.intent {
        PrintIntent::FineDetailSurface => d * 0.30,
        PrintIntent::Balanced => {
            if a.fine_detail_score > 0.45 {
                d * 0.40
            } else {
                d * 0.50
            }
        }
        PrintIntent::StructuralStrength => d * 0.50,
        PrintIntent::MinimalSupports => d * 0.40,
        PrintIntent::FastDraft => d * 0.60, // e.g., 0.24 mm on 0.4 mm nozzle
    };
    round2((raw_lh.clamp(min_lh, max_lh) / 0.02).round() * 0.02)
}

fn is_wide_flat_plate_geometry(a: &MeshAnalysis) -> bool {
    let max_xy = a.bbox_size_mm[0].max(a.bbox_size_mm[1]);
    a.flat_top_surface_area_mm2 >= 2_400.0
        || (max_xy >= 130.0 && a.flat_top_surface_area_mm2 >= 1_000.0)
}

fn recommend_ideal_nozzle(a: &MeshAnalysis, req: &OptimizationRequest) -> (P1sNozzle, String) {
    let max_dim = a.bbox_size_mm[0]
        .max(a.bbox_size_mm[1])
        .max(a.bbox_size_mm[2]);
    let material = req.material();

    if material == FilamentType::TpuSoft {
        return (
            P1sNozzle::Nozzle06Hardened,
            "0.6 mm Hardened nozzle reduces melt-zone backpressure for 85A-90A soft TPU, preventing extruder buckling."
                .to_string(),
        );
    }

    if (a.fine_detail_score >= 0.58 || max_dim <= 28.0)
        && !material.is_tpu()
        && req.intent != PrintIntent::FastDraft
    {
        return (
            P1sNozzle::Nozzle02Stainless,
            format!(
                "High micro-feature density (detail score {:.2}, max span {:.1} mm) benefits strongly from the 0.2 mm Stainless nozzle.",
                a.fine_detail_score, max_dim
            ),
        );
    }

    if a.volume_mm3 >= 140_000.0 && a.fine_detail_score < 0.22 && req.intent == PrintIntent::FastDraft {
        return (
            P1sNozzle::Nozzle08Hardened,
            format!(
                "Large structural volume ({:.0} cm³) with low micro-detail prints >2.2x faster with thicker, stronger walls on the 0.8 mm Hardened nozzle.",
                a.volume_mm3 / 1000.0
            ),
        );
    }

    if (a.volume_mm3 >= 55_000.0 && a.fine_detail_score < 0.32)
        || (req.intent == PrintIntent::StructuralStrength && max_dim >= 75.0)
    {
        return (
            P1sNozzle::Nozzle06Hardened,
            format!(
                "Medium-large functional geometry ({:.1} cm³) achieves superior inter-layer bond width and speed on the 0.6 mm Hardened nozzle.",
                a.volume_mm3 / 1000.0
            ),
        );
    }

    (
        P1sNozzle::Nozzle04Hardened,
        "0.4 mm Hardened Steel is the ideal P1S daily-driver balance of XY corner sharpness, overhang resolution, and multi-material durability."
            .to_string(),
    )
}

fn synthesize_filament_preset(
    req: &OptimizationRequest,
    a: &MeshAnalysis,
    layer_height_mm: f32,
    dryer: &CrealityDryerPlan,
    rationales: &mut Vec<SettingRationale>,
) -> FilamentPresetOptimization {
    let brand = &req.brand_spec;
    let material = brand.material;
    let d = req.nozzle.diameter_mm();
    let max_xy = a.bbox_size_mm[0].max(a.bbox_size_mm[1]);
    let wide_flat = is_wide_flat_plate_geometry(a);
    let near_full_bed = max_xy >= 215.0;
    let has_pockets = a.recessed_bottom_pocket_area_mm2 > 15.0;
    let is_thick_layer = layer_height_mm >= d * 0.58; // e.g., >= 0.24 mm on 0.4 mm nozzle

    // 1. Brand-Adaptive Nozzle Temperature:
    // - Standard (Non-HF) bed-slinger spools run near the TOP of their datasheet range on fast P1S moves
    //   to compensate for short melt-zone residence time (e.g. Creality Ender PETG 210-250°C -> 245°C L1 / 250°C run).
    // - High-Speed / HF spools run around 80-85% of their wider high-temp datasheet window.
    let ds_min = brand.datasheet_nozzle_temp_c[0];
    let ds_max = brand.datasheet_nozzle_temp_c[1];
    let mut noz_run = match brand.speed_grade {
        SpeedGrade::StandardBedSlinger => ds_max,
        SpeedGrade::HighSpeedCoreXY => ds_min + (((ds_max - ds_min) as f32 * 0.78).round() as u32),
    };
    let mut noz_init = noz_run.saturating_sub(5).max(ds_min);

    // Adhesion boost on first layer for wide flat plates or bottom pockets (e.g., 245 -> 250°C)
    if (wide_flat || has_pockets) && matches!(material, FilamentType::Petg | FilamentType::Pctg) {
        noz_init = ds_max;
    }

    // COUPLED THERMAL-RESIDENCE COUNTER-ADJUSTMENT (Turn 28 & 32):
    // When printing a wide flat plate, top/solid speeds are capped (60-70 mm/s) so hotend residence time increases!
    // Leaving a standard non-HF resin at 250-255°C makes it soupy/gummy, causing internal bridge sagging & sheet peeling.
    if wide_flat
        && brand.speed_grade == SpeedGrade::StandardBedSlinger
        && matches!(material, FilamentType::Petg | FilamentType::Pctg)
    {
        noz_run = ds_max.saturating_sub(7).max(ds_min); // 250°C -> 243°C (right inside 240-245°C!)
        rationales.push(SettingRationale {
            category: "Coupled Thermal / Residence".into(),
            setting: "Wide-Flat Slow-Pass Temp Drop".into(),
            value: format!("{}°C (from {}°C fast baseline)", noz_run, ds_max),
            why: format!(
                "Wide flat roof ({:.0} mm²) slows top/solid passes to 60-70 mm/s; dropping {} temp prevents soupy internal bridge sagging and nozzle 'booger' blobs.",
                a.flat_top_surface_area_mm2,
                brand.display_name()
            ),
        });
    } else if brand.speed_grade == SpeedGrade::StandardBedSlinger {
        rationales.push(SettingRationale {
            category: "Brand Spec Adaptation".into(),
            setting: "CoreXY Residence Temp Compensation".into(),
            value: format!("{}°C Run / {}°C L1", noz_run, noz_init),
            why: format!(
                "{} is rated {}-{}°C on slower printers; running at the upper end compensates for P1S CoreXY speed while inheriting conservative '{}'.",
                brand.display_name(),
                ds_min,
                ds_max,
                brand.base_slicer_preset
            ),
        });
    }

    // Hardened Steel nozzle thermal conductivity compensation:
    // On slow wide-flat prints, melt residence time is already long so apply only +2°C instead of +5°C to avoid PETG oozing!
    let raw_dt = req.nozzle.hardened_temp_offset_c() as u32;
    let dt = if wide_flat && matches!(material, FilamentType::Petg | FilamentType::Pctg) {
        raw_dt.min(2)
    } else {
        raw_dt
    };
    if dt > 0 {
        noz_init += dt.min(3);
        noz_run += dt;
        rationales.push(SettingRationale {
            category: "Nozzle Material".into(),
            setting: "Hardened Steel Temp Offset".into(),
            value: format!("+{}°C -> {}°C", dt, noz_run),
            why: "Compensates for lower thermal conductivity of P1S Hardened Steel nozzle tip vs Stainless.".into(),
        });
    }

    // 2. Brand-Adaptive Bed Temperature (with large-flat edge-warp & pocket Layer-1 boost!)
    let mut bed_init = brand.datasheet_bed_temp_c[0];
    let mut bed_run = brand.datasheet_bed_temp_c[0];
    if material.is_high_temp_warping() {
        bed_init = brand.datasheet_bed_temp_c[1];
        bed_run = brand.datasheet_bed_temp_c[1];
    } else if (wide_flat || near_full_bed || has_pockets)
        && matches!(material, FilamentType::Petg | FilamentType::Pctg)
    {
        // Boost from 70°C standard to 75-80°C for full-plate edge retention and Layer-1 pocket squish!
        bed_init = (brand.datasheet_bed_temp_c[0] + 5).min(brand.datasheet_bed_temp_c[1]);
        bed_run = if near_full_bed {
            bed_init
        } else {
            brand.datasheet_bed_temp_c[0]
        };
        rationales.push(SettingRationale {
            category: "Bed Adhesion".into(),
            setting: "First-Layer / Full-Plate Bed Temp Boost".into(),
            value: format!("{}°C L1 / {}°C Run", bed_init, bed_run),
            why: "Boosts Textured PEI grip against cooler plate borders and micro-recessed bottom pockets.".into(),
        });
    }
    if req.build_plate == BuildPlate::CoolPlateSuperTack && material.is_pla_family() {
        bed_init = 40;
        bed_run = 40;
    }

    // 3. Brand-Adaptive Max Volumetric Speed (with 0.24mm thick-layer step-down!)
    let mut mvs = brand.max_volumetric_speed_04mm * req.nozzle.flow_multiplier();
    if is_thick_layer && brand.speed_grade == SpeedGrade::StandardBedSlinger {
        // e.g. 12.0 mm³/s @ 0.20mm -> 10.5 mm³/s @ 0.24mm (20% thicker extrusion cross-section needs conservative melt ceiling!)
        mvs *= 0.875;
        rationales.push(SettingRationale {
            category: "Volumetric Flow".into(),
            setting: "Thick-Layer MVS Step-Down".into(),
            value: format!("{:.1} mm³/s (at {:.2} mm layer)", mvs, layer_height_mm),
            why: format!(
                "{:.2} mm layers push ~20% more plastic per pass than 0.20 mm; stepping {} MVS down prevents center-runway melt starvation.",
                layer_height_mm,
                brand.display_name()
            ),
        });
    } else {
        rationales.push(SettingRationale {
            category: "Volumetric Flow".into(),
            setting: "Brand Max Volumetric Speed".into(),
            value: format!("{:.1} mm³/s", mvs),
            why: format!(
                "Safe melt ceiling for {} ({}) through {} via {}.",
                brand.display_name(),
                brand.speed_grade.label(),
                req.nozzle.label(),
                dryer.effective_route.label()
            ),
        });
    }
    let max_volumetric_speed_mm3s = (mvs * 10.0).round() / 10.0;

    // 4. Cooling Curve, Layer-Time Trap Protection, P1S Aux Fan, and Enclosure Venting
    let (
        mut fan_min,
        min_layer_t,
        fan_max,
        max_layer_t,
        mut oh_fan,
        close_layers,
        mut aux_fan,
        exhaust_fan,
    ): (u32, u32, u32, u32, u32, u32, u32, u32) = match material {
        FilamentType::PlaBasic => (100, 30, 100, 8, 100, 1, 70, 70),
        FilamentType::PlaTough => (80, 30, 100, 8, 100, 1, 60, 60),
        FilamentType::PlaSilk => (70, 30, 90, 10, 100, 1, 40, 60),
        FilamentType::Petg => (30, 30, 80, 12, 95, 3, 0, 35),
        FilamentType::Pctg => (25, 30, 75, 12, 90, 3, 0, 30),
        FilamentType::Abs => (10, 30, 25, 12, 55, 4, 0, 0),
        FilamentType::Asa => (10, 30, 25, 12, 50, 4, 0, 0),
        FilamentType::Tpu95A => (50, 30, 80, 12, 90, 2, 0, 40),
        FilamentType::TpuSoft => (40, 30, 70, 12, 85, 2, 0, 40),
    };

    // LAYER-TIME COOLING TRAP COUNTER-ADJUSTMENT (Turn 28 & 32):
    // Wide full-bed layers take >30 seconds, so Bambu Studio drops fan speed all the way to `fan_min_speed` (30%),
    // leaving insufficient airflow to freeze internal bridges over gyroid infill!
    if wide_flat && matches!(material, FilamentType::Petg | FilamentType::Pctg) {
        fan_min = 55; // 50-60% sweet spot!
        oh_fan = 100;
        rationales.push(SettingRationale {
            category: "P1S Cooling Curve".into(),
            setting: "Layer-Time Min Fan Trap Override".into(),
            value: "55% Min Fan (up from 30%), 100% Overhang/Bridge, 0% Aux".into(),
            why: "Wide flat layers exceed 30s layer time, trapping the slicer at Min Fan; 55% freezes internal gyroid bridges flat without asymmetric Aux-fan warping.".into(),
        });
    } else if material.is_pla_family() && max_xy > 130.0 && aux_fan > 30 {
        aux_fan = 25;
    }

    // Apply real-world empirical closed-loop trims learned from Calibration Suite / Camera Stills!
    if brand.empirical_temp_trim_c != 0 {
        noz_run = (noz_run as i32 + brand.empirical_temp_trim_c).clamp(180, 310) as u32;
        rationales.push(SettingRationale {
            category: "Empirical Calibration".into(),
            setting: "Real-World Nozzle Temp Trim".into(),
            value: format!("{:+}°C -> {}°C", brand.empirical_temp_trim_c, noz_run),
            why: format!(
                "Learned from {} real-world calibration data point(s) on your P1S.",
                brand.calibration_data_points.max(1)
            ),
        });
    }
    if brand.empirical_min_fan_boost_pct > 0 {
        fan_min = (fan_min + brand.empirical_min_fan_boost_pct).min(fan_max);
    }

    let enclosure_venting_advice = if material.is_high_temp_warping() {
        "Keep P1S front door and top glass SEALED (heat-soak bed at 100°C for 15 min before printing).".to_string()
    } else if matches!(material, FilamentType::Petg | FilamentType::Pctg) {
        if near_full_bed {
            "Keep P1S front door closed or barely cracked (with 5-min 75-80°C bed heat-soak) to prevent outer-edge warping near cooler plate borders.".to_string()
        } else {
            "Crack P1S front door or vent top glass so chamber air stays cool enough for crisp 95-100% overhang/bridge freezing.".to_string()
        }
    } else if material.is_pla_family() {
        "Open P1S front door or prop top glass riser whenever bed >= 50°C to prevent extruder heat-creep clogs.".to_string()
    } else {
        "Standard P1S chamber ventilation; keep Aux fan at 0%.".to_string()
    };

    // 5. Pressure Advance & Retraction (Inherit P1S defaults initially on PETG/PLA per Turn 2!)
    let mut pa = brand.baseline_pressure_advance_04mm;
    match req.nozzle {
        P1sNozzle::Nozzle02Stainless => pa *= 2.1,
        P1sNozzle::Nozzle06Hardened => pa *= 0.72,
        P1sNozzle::Nozzle08Hardened => pa *= 0.55,
        _ => {}
    }

    let (inherit_p1s_default_retraction, retr_len, retr_spd, z_hop, z_hop_type) = if material.is_tpu() {
        let len = if material == FilamentType::TpuSoft { 0.3 } else { 0.4 };
        let spd = if material == FilamentType::TpuSoft { 15 } else { 20 };
        (false, len, spd, 0.0, "Normal")
    } else {
        // Turn 2 insight: Leave retraction at P1S default (0.8 mm @ 30 mm/s, 0.4 mm Auto/Spiral Z-hop)
        // because PETG/PLA stringing is moisture & temperature driven rather than retraction driven!
        (true, 0.8, 30, 0.4, "Auto")
    };

    let preset_name = format!(
        "PA P1S {} {} ({:.1}mm {})",
        brand.brand,
        brand.line,
        req.nozzle.diameter_mm(),
        if req.nozzle.is_hardened() { "HS" } else { "SS" }
    );

    FilamentPresetOptimization {
        preset_name,
        inherits: req.nozzle.system_filament_inherit_name(&brand.base_slicer_preset),
        brand_display: brand.display_name(),
        filament_type: material.slicer_filament_type_tag().to_string(),
        density_g_cm3: brand.density_g_cm3,
        nozzle_temp_initial_c: noz_init,
        nozzle_temp_c: noz_run,
        bed_temp_initial_c: bed_init,
        bed_temp_c: bed_run,
        max_volumetric_speed_mm3s,
        flow_ratio: brand.baseline_flow_ratio,
        tuned_flow_range: brand.tuned_flow_range,
        pressure_advance: round3(pa),
        fan_min_percent: fan_min,
        fan_min_layer_time_s: min_layer_t,
        fan_max_percent: fan_max,
        fan_max_layer_time_s: max_layer_t,
        overhang_fan_percent: oh_fan,
        slow_down_for_layer_cooling: true,
        close_fan_first_layers: close_layers,
        p1s_aux_fan_percent: aux_fan,
        p1s_exhaust_fan_percent: exhaust_fan,
        enclosure_venting_advice,
        inherit_p1s_default_retraction,
        retraction_length_mm: retr_len,
        retraction_speed_mms: retr_spd,
        z_hop_mm: z_hop,
        z_hop_type: z_hop_type.to_string(),
    }
}

#[allow(clippy::too_many_arguments)]
fn synthesize_process_preset(
    model_name: &str,
    req: &OptimizationRequest,
    a: &MeshAnalysis,
    layer_height_mm: f32,
    best_orient: &OrientationCandidate,
    fil: &FilamentPresetOptimization,
    dryer: &CrealityDryerPlan,
    rationales: &mut Vec<SettingRationale>,
) -> ProcessPresetOptimization {
    let d = req.nozzle.diameter_mm();
    let (min_lh, max_lh) = req.nozzle.layer_height_bounds();
    let material = req.material();
    let brand = &req.brand_spec;
    let wide_flat = is_wide_flat_plate_geometry(a);
    let max_xy = a.bbox_size_mm[0].max(a.bbox_size_mm[1]);
    let near_full_bed = max_xy >= 215.0;
    let has_pockets = a.recessed_bottom_pocket_area_mm2 > 15.0;

    let initial_layer_height_mm = round2((d * 0.50).clamp(min_lh, max_lh));
    let use_variable_layer_height = a.shallow_top_stairstep_area_mm2 > (a.surface_area_mm2 * 0.04)
        && req.intent != PrintIntent::FastDraft;

    // Line widths:
    // - Initial layer widened to 1.25x nozzle (0.50 mm on 0.4 mm nozzle) for deep Textured PEI squish (Turn 22)!
    // - Top surface narrowed to 1.02x nozzle (0.41 mm on 0.4 mm nozzle) on wide flat plates / thick 0.24mm layers (Turn 32)!
    let line_width_mm = round2(d * 1.05);
    let initial_layer_line_width_mm = round2(d * 1.25);
    let outer_wall_line_width_mm = if req.intent == PrintIntent::FineDetailSurface {
        round2(d * 1.00)
    } else if req.intent == PrintIntent::StructuralStrength {
        round2(d * 1.12)
    } else {
        round2(d * 1.05)
    };
    let inner_wall_line_width_mm = if req.intent == PrintIntent::StructuralStrength {
        round2(d * 1.20)
    } else {
        round2(d * 1.12)
    };
    let top_surface_line_width_mm = if wide_flat || layer_height_mm >= d * 0.58 {
        round2(d * 1.02) // 0.41 mm on 0.4 mm nozzle (inside 0.40-0.42 mm!)
    } else {
        round2(d * 1.04)
    };
    let sparse_infill_line_width_mm = round2(d * 1.15);

    let wall_generator = if a.fine_detail_score >= 0.35 || req.nozzle == P1sNozzle::Nozzle02Stainless {
        "arachne".to_string()
    } else {
        "classic".to_string()
    };

    // Wall loops:
    // Note Turn 10 functional check: if an upright neck/hook has a Z cross-section bottleneck (<0.45),
    // automatically reinforce to >= 4 wall loops even in Balanced mode so upright hooks don't snap across layer lines!
    let neck_needs_walls = a.min_load_cross_section_ratio < 0.45;
    let wall_loops = match req.intent {
        PrintIntent::StructuralStrength => {
            if d >= 0.6 { 4 } else { 5 }
        }
        PrintIntent::FastDraft if !neck_needs_walls => 2,
        _ => {
            if neck_needs_walls || d <= 0.2 {
                4
            } else {
                3
            }
        }
    };

    // Top shell layers: >= 5 layers (~1.0-1.20 mm) on wide flat plates to prevent pillowing over gyroid!
    let min_top_thickness_mm = if wide_flat || req.intent == PrintIntent::StructuralStrength {
        1.18
    } else {
        0.85
    };
    let top_shell_layers = ((min_top_thickness_mm / layer_height_mm).ceil() as u32)
        .max(if wide_flat { 5 } else { 3 })
        .clamp(3, 9);
    let bottom_shell_layers = top_shell_layers.saturating_sub(1).max(3);

    // Top & Internal Solid Surface Pattern:
    // NEVER use `monotonicline` (`Monotonic line`)! Always use `monotonic` (continuous connected zig-zag)
    // so turnaround loops stay anchored and cannot peel up in sheets (Turn 30)!
    let top_surface_pattern = "monotonic".to_string();
    let internal_solid_infill_pattern = "monotonic".to_string();

    // Infill Density & Pattern:
    // On wide flat PETG plates, bump Gyroid from 15% to 22% (inside 20-25%!) so internal bridges don't sag!
    let (mut sparse_infill_density_percent, sparse_infill_pattern) = match (material, req.intent) {
        (FilamentType::Tpu95A | FilamentType::TpuSoft, PrintIntent::StructuralStrength) => {
            (25, "gyroid".to_string())
        }
        (FilamentType::Tpu95A | FilamentType::TpuSoft, _) => (12, "gyroid".to_string()),
        (FilamentType::Petg | FilamentType::Pctg, PrintIntent::StructuralStrength) => {
            (30, "gyroid".to_string())
        }
        (FilamentType::Petg | FilamentType::Pctg, _) => (18, "gyroid".to_string()),
        (_, PrintIntent::StructuralStrength) => (35, "gyroid".to_string()),
        (_, PrintIntent::FastDraft) => (12, "adaptivecubic".to_string()),
        _ => (15, "crosshatch".to_string()),
    };
    if wide_flat && sparse_infill_density_percent < 22 && !material.is_tpu() {
        sparse_infill_density_percent = 22;
        rationales.push(SettingRationale {
            category: "Top-Surface Foundation".into(),
            setting: "Anti-Tearing / Anti-Peeling Roof Stack".into(),
            value: format!(
                "Monotonic (NOT Monotonic line), {}% {}, {} top shells ({:.2} mm)",
                sparse_infill_density_percent,
                sparse_infill_pattern,
                top_shell_layers,
                top_shell_layers as f32 * layer_height_mm
            ),
            why: "Continuous Monotonic loops anchor line ends against sheet-peeling while 22% infill + 5 top shells eliminate pillowing (use 12-15% Lightning infill instead of 0% if hollow weight savings are required).".into(),
        });
    }

    // Speeds (Volumetric Ceiling + Non-HF Top-Surface Tearing Guard + First-Layer Bite):
    let vol_cap_outer =
        (fil.max_volumetric_speed_mm3s / (layer_height_mm * outer_wall_line_width_mm)) as u32;
    let vol_cap_inner =
        (fil.max_volumetric_speed_mm3s / (layer_height_mm * inner_wall_line_width_mm)) as u32;
    let vol_cap_infill =
        (fil.max_volumetric_speed_mm3s / (layer_height_mm * sparse_infill_line_width_mm)) as u32;
    let vol_cap_top =
        (fil.max_volumetric_speed_mm3s / (layer_height_mm * top_surface_line_width_mm)) as u32;

    let tall_damping: f32 = if a.aspect_ratio_height_to_base > 4.0 {
        0.58
    } else if a.aspect_ratio_height_to_base > 2.6 {
        0.78
    } else {
        1.0
    };

    let (initial_layer_speed_mms, initial_layer_infill_speed_mms) = if material.is_tpu() {
        (25, 30)
    } else if matches!(material, FilamentType::Petg | FilamentType::Pctg) || has_pockets || wide_flat {
        (30, 50) // Turn 22 & 24 slow initial layer bite!
    } else {
        (45, 80)
    };

    let is_non_hf_petg = matches!(material, FilamentType::Petg | FilamentType::Pctg)
        && brand.speed_grade == SpeedGrade::StandardBedSlinger;

    let (base_outer, base_inner, base_infill, base_solid, base_top) = match material {
        FilamentType::PlaSilk => (50, 150, 200, 120, 90),
        FilamentType::Tpu95A => (45, 50, 55, 45, 45),
        FilamentType::TpuSoft => (25, 28, 30, 25, 25),
        FilamentType::Petg | FilamentType::Pctg => {
            if wide_flat || is_non_hf_petg {
                // Turn 14, 28, 32: Cap top surface at 60-75 mm/s and internal solid at 70 mm/s so P1S never tears the wide center!
                let top_cap = if wide_flat { 60 } else { 75 };
                (105, 160, 190, 70, top_cap)
            } else {
                (130, 200, 230, 120, 100)
            }
        }
        FilamentType::Abs | FilamentType::Asa => (130, 210, 240, 140, 120),
        _ => match req.intent {
            PrintIntent::FineDetailSurface => (85, 180, 230, 120, 90),
            PrintIntent::StructuralStrength => (110, 180, 220, 130, 100),
            PrintIntent::FastDraft => (180, 270, 300, 180, 140),
            _ => (130, 230, 270, 150, 120),
        },
    };

    let outer_wall_speed_mms = ((base_outer.min(vol_cap_outer) as f32) * tall_damping)
        .round()
        .clamp(20.0, 250.0) as u32;
    let inner_wall_speed_mms = ((base_inner.min(vol_cap_inner) as f32) * tall_damping)
        .round()
        .clamp(25.0, 320.0) as u32;
    let sparse_infill_speed_mms = ((base_infill.min(vol_cap_infill) as f32) * tall_damping)
        .round()
        .clamp(25.0, 350.0) as u32;
    let internal_solid_infill_speed_mms = ((base_solid.min(vol_cap_inner) as f32) * tall_damping)
        .round()
        .clamp(25.0, 250.0) as u32;
    let top_surface_speed_mms = ((base_top.min(vol_cap_top) as f32) * tall_damping)
        .round()
        .clamp(20.0, 200.0) as u32;

    // Turn 12 & 28 Bridge and Steep Overhang Speeds + Anti-Noodle Bridge Flow:
    let bridge_speed_mms = if material.is_tpu() { 22 } else { 28 }; // 25-30 mm/s sweet spot
    let internal_bridge_speed_mms = if material.is_tpu() { 25 } else { 35 }; // 30-40 mm/s over gyroid
    let overhang_speeds_mms = if material.is_tpu() {
        [30, 25, 20, 15]
    } else {
        // 10-25%, 25-50%, 50-75% (25 mm/s), 75-100% (15 mm/s)
        [55, 38, 25, 15]
    };
    let thick_bridges = false; // Uncheck Thick bridges to prevent sagging cylindrical noodles!
    let bridge_flow = if matches!(material, FilamentType::Petg | FilamentType::Pctg) {
        0.93
    } else {
        0.95
    };

    let default_acceleration_mms2 = if material.is_tpu() {
        2500
    } else if a.aspect_ratio_height_to_base > 3.5 {
        5000
    } else {
        10_000
    };
    let outer_wall_acceleration_mms2 = if material.is_tpu() {
        1500
    } else if req.intent == PrintIntent::FineDetailSurface || material == FilamentType::PlaSilk {
        3000
    } else {
        5000
    };

    // Clean-Snap Support & Interface Architecture (Turns 4-12):
    let crit_overhang_area = if material.critical_overhang_deg() >= 45.0 {
        a.overhang_area_45_mm2
    } else {
        a.overhang_area_35_mm2
    };
    let enable_support = crit_overhang_area > 18.0 || a.bridge_candidate_area_mm2 > 65.0;
    let support_type = if material.is_tpu()
        || (best_orient.printing_angle_deg > 10.0 && a.fine_detail_score < 0.3)
    {
        "normal(auto)".to_string()
    } else {
        "tree(auto)".to_string()
    };

    // Enclosed Cage Cavity Rule (Turn 10):
    // Switch away from `Tree Hybrid` to `tree_slim` whenever overhangs sit inside surrounding vertical pillars,
    // preventing a giant solid normal-support column from filling the cage interior!
    let support_style = if support_type.starts_with("tree") {
        if a.has_enclosed_support_cavity {
            rationales.push(SettingRationale {
                category: "Supports".into(),
                setting: "Enclosed-Interior Tree Slim Style".into(),
                value: "tree_slim (Avoids Tree Hybrid)".into(),
                why: "Interior overhangs are surrounded by outer vertical walls/pillars; Tree Slim grows hollow extractable branches instead of filling the interior with a bulky Tree Hybrid block.".into(),
            });
            "tree_slim".to_string()
        } else {
            "tree_organic".to_string()
        }
    } else {
        "default".to_string()
    };

    let support_threshold_angle_deg = (90.0 - material.critical_overhang_deg()).round() as u32;

    // Calibrated Top/Bottom Z Distance & Single-Sheet Rectilinear Interface Pad:
    let (
        base_top_z_mm,
        support_bottom_z_distance_mm,
        mut support_interface_spacing_mm,
    ): (f32, f32, f32) = match material {
        FilamentType::Petg | FilamentType::Pctg => {
            if req.intent == PrintIntent::MinimalSupports {
                let top_z = if layer_height_mm <= 0.17 { 0.24 } else { 0.28 };
                (top_z, 0.28, 0.00)
            } else {
                let top_z = if layer_height_mm <= 0.17 { 0.22 } else { 0.23 };
                (round2(top_z), 0.28, 0.15)
            }
        }
        FilamentType::Tpu95A | FilamentType::TpuSoft => {
            (round2((layer_height_mm * 1.45).clamp(0.24, 0.36)), 0.28, 0.20)
        }
        _ => (round2((layer_height_mm * 1.05).clamp(0.14, 0.24)), 0.20, 0.15),
    };
    let support_top_z_distance_mm = round2(
        (base_top_z_mm + brand.empirical_support_top_z_offset_mm).clamp(0.12, 0.40),
    );
    if brand.empirical_support_top_z_offset_mm.abs() > 0.005 {
        if brand.empirical_support_top_z_offset_mm > 0.01 {
            support_interface_spacing_mm = support_interface_spacing_mm.max(0.18);
        }
        rationales.push(SettingRationale {
            category: "Empirical Calibration".into(),
            setting: "Real-World Support Top Z Offset".into(),
            value: format!(
                "{:+.2} mm -> {:.2} mm",
                brand.empirical_support_top_z_offset_mm, support_top_z_distance_mm
            ),
            why: "Adjusted from empirical Clean-Snap Support Coupon release feedback.".into(),
        });
    }

    let support_interface_top_layers = 3;
    let support_interface_bottom_layers = 2;
    let support_interface_pattern = "rectilinear".to_string();
    let support_object_xy_distance_mm = if matches!(material, FilamentType::Petg | FilamentType::Pctg) {
        0.50 // Protects adjacent vertical cage pillars from lateral PETG fusing!
    } else {
        0.38
    };
    // Turn 6 Layer-1 Ring Collision Rule: keep tree support expansion at 4.5 mm with 0.45 mm first-layer gap!
    let support_expansion_mm = if enable_support && support_type.starts_with("tree") {
        4.5
    } else {
        0.0
    };
    let support_object_first_layer_gap_mm = 0.45;
    let independent_support_layer_height = false;

    let ams_dissimilar_interface = if enable_support && dryer.ams_compatible {
        if matches!(material, FilamentType::Petg | FilamentType::Pctg) {
            Some(AmsDissimilarInterfaceOption {
                interface_material: "Standard PLA".into(),
                top_z_distance_mm: 0.0,
                top_interface_spacing_mm: 0.0,
                top_interface_layers: 3,
                flushing_volume_mm3: [600, 800],
                summary: "AMS Zero-Scar Option: Load Standard PLA as Support/raft interface filament with 0.00 mm Top Z, 0.00 mm spacing, 3 interface layers, 600-800 mm³ flushing volume, and P1S front door cracked.".into(),
            })
        } else if material.is_pla_family() {
            Some(AmsDissimilarInterfaceOption {
                interface_material: "PETG".into(),
                top_z_distance_mm: 0.0,
                top_interface_spacing_mm: 0.0,
                top_interface_layers: 3,
                flushing_volume_mm3: [600, 800],
                summary: "AMS Zero-Scar Option: Load PETG as Support/raft interface filament with 0.00 mm Top Z, 0.00 mm spacing, 3 interface layers, and 600-800 mm³ flushing volume.".into(),
            })
        } else {
            None
        }
    } else {
        None
    };

    if enable_support {
        rationales.push(SettingRationale {
            category: "Supports & Interface".into(),
            setting: "Clean-Snap Interface Pad".into(),
            value: format!(
                "{} ({}) | Top Z {:.2} mm, Btm Z {:.2} mm, 3x Rectilinear @ {:.2} mm spacing, XY {:.2} mm",
                support_type,
                support_style,
                support_top_z_distance_mm,
                support_bottom_z_distance_mm,
                support_interface_spacing_mm,
                support_object_xy_distance_mm
            ),
            why: "Peels off as one cohesive sheet without welding to the part while flattening underside lines; Thick bridges disabled (0.93 flow).".into(),
        });
    }

    // Model Brim vs Support Brim Strategy (Turns 7-10 & Turn 24):
    // 1. Near-full-bed plates (>= 215 mm) MUST use `no_brim` so an outer brim doesn't collide with plate borders / P1S cutter corner!
    // 2. Non-ABS/ASA parts with generous >= 350 mm² flat base contact & squat aspect ratio <= 2.8 use `no_brim`
    //    (avoiding gummy PETG trimming around small perimeter tabs, while tree trunks keep their own 4.5 mm `support_expansion`!).
    let (brim_type, brim_width_mm) = if near_full_bed {
        rationales.push(SettingRationale {
            category: "Bed Adhesion".into(),
            setting: "Full-Plate Brim Suppression".into(),
            value: "no_brim".into(),
            why: "Model spans near the 256×256 mm P1S border/cutter zone; disabling outer model brim prevents boundary collisions (rely on 75-80°C heat-soak instead).".into(),
        });
        ("no_brim".to_string(), 0.0)
    } else if a.bed_contact_area_mm2 < 120.0
        || a.aspect_ratio_height_to_base > 2.8
        || (material.is_high_temp_warping() && max_xy > 70.0)
    {
        (
            "outer_only".to_string(),
            if material.is_high_temp_warping() { 8.0 } else { 5.0 },
        )
    } else if material.is_high_temp_warping() {
        ("mouse_ear".to_string(), 6.0)
    } else {
        ("no_brim".to_string(), 0.0)
    };

    let elefant_foot_compensation_mm = if req.build_plate == BuildPlate::TexturedPei {
        0.08
    } else {
        0.15
    };

    let clean_model: String = model_name
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
        .take(18)
        .collect();
    let preset_name = format!(
        "PA P1S {:.2}mm {} ({})",
        layer_height_mm,
        brand.brand,
        if clean_model.is_empty() { "Model" } else { &clean_model }
    );

    ProcessPresetOptimization {
        preset_name,
        inherits: req.nozzle.base_process_inherit_name(layer_height_mm),
        layer_height_mm,
        initial_layer_height_mm,
        use_variable_layer_height,
        line_width_mm,
        initial_layer_line_width_mm,
        outer_wall_line_width_mm,
        inner_wall_line_width_mm,
        top_surface_line_width_mm,
        sparse_infill_line_width_mm,
        wall_generator,
        wall_loops,
        top_shell_layers,
        bottom_shell_layers,
        top_surface_pattern,
        internal_solid_infill_pattern,
        sparse_infill_density_percent,
        sparse_infill_pattern,
        initial_layer_speed_mms,
        initial_layer_infill_speed_mms,
        outer_wall_speed_mms,
        inner_wall_speed_mms,
        sparse_infill_speed_mms,
        internal_solid_infill_speed_mms,
        top_surface_speed_mms,
        bridge_speed_mms,
        internal_bridge_speed_mms,
        overhang_speeds_mms,
        thick_bridges,
        bridge_flow,
        default_acceleration_mms2,
        outer_wall_acceleration_mms2,
        enable_support,
        support_type,
        support_style,
        support_threshold_angle_deg,
        support_top_z_distance_mm,
        support_bottom_z_distance_mm,
        support_interface_top_layers,
        support_interface_bottom_layers,
        support_interface_pattern,
        support_interface_spacing_mm,
        support_object_xy_distance_mm,
        support_expansion_mm,
        support_object_first_layer_gap_mm,
        independent_support_layer_height,
        ams_dissimilar_interface,
        brim_type,
        brim_width_mm,
        elefant_foot_compensation_mm,
    }
}

#[allow(clippy::too_many_arguments)]
fn populate_hardware_checklist(
    model_name: &str,
    req: &OptimizationRequest,
    recommended_nozzle: P1sNozzle,
    nozzle_reason: &str,
    a: &MeshAnalysis,
    dryer: &CrealityDryerPlan,
    fil: &FilamentPresetOptimization,
    checklist: &mut Vec<ChecklistItem>,
) {
    let brand = &req.brand_spec;
    let material = brand.material;

    // 1. AMS / Creality Dryer TPU Interlock or Brand Drying Protocol
    if dryer.route_overridden_for_safety {
        checklist.push(ChecklistItem {
            severity: AlertSeverity::CriticalInterlock,
            title: "Bypass Bambu AMS — Feed TPU Directly from Creality Dryer".into(),
            detail: format!(
                "{} jams Bambu AMS internal hub gears. Route PTFE directly from your Creality Filament Dryer (active at {}°C) into the P1S rear extruder inlet (select External Spool in slicer).",
                brand.display_name(),
                dryer.drying_temp_c
            ),
        });
    } else {
        checklist.push(ChecklistItem {
            severity: AlertSeverity::Info,
            title: format!(
                "Creality Dryer ({}) — {}-{}°C for {:.0}-{:.0}h -> {}",
                brand.display_name(),
                brand.drying_temp_c[0],
                brand.drying_temp_c[1],
                brand.drying_hours[0],
                brand.drying_hours[1],
                dryer.effective_route.label()
            ),
            detail: dryer.instructions.join(" "),
        });
    }

    // 2. 0.2mm Nozzle + TPU Clog Interlock
    if req.nozzle == P1sNozzle::Nozzle02Stainless && material.is_tpu() {
        checklist.push(ChecklistItem {
            severity: AlertSeverity::CriticalInterlock,
            title: "Swap 0.2 mm Nozzle Before Printing TPU".into(),
            detail: "Flexible TPU buckles under the backpressure of a 0.2 mm orifice. Swap to your 0.4 mm or 0.6 mm Hardened nozzle.".into(),
        });
    } else if recommended_nozzle != req.nozzle
        && !(recommended_nozzle == P1sNozzle::Nozzle04Hardened
            && req.nozzle == P1sNozzle::Nozzle04Stainless)
    {
        checklist.push(ChecklistItem {
            severity: AlertSeverity::Info,
            title: format!("Optional Nozzle Upgrade: {}", recommended_nozzle.label()),
            detail: nozzle_reason.to_string(),
        });
    }

    // 3. Recessed Bottom Pockets / Layer-1 Spaghetti Guard (Turns 19-22)!
    if a.recessed_bottom_pocket_area_mm2 > 15.0 {
        checklist.push(ChecklistItem {
            severity: AlertSeverity::Warning,
            title: "Inspect Layer 1 in Slicer Preview — Near-Bed Recessed Pockets Detected".into(),
            detail: format!(
                "Detected {:.0} mm² of downward faces sitting 0.16–1.60 mm above Z=0. Scrub to Layer 1 in Preview: if those pockets float without support, use Lay on Face (F), Cut 0.4 mm, or enable supports; scrub Textured PEI with warm water + plain dish soap and wipe nozzle at 200°C.",
                a.recessed_bottom_pocket_area_mm2
            ),
        });
    }

    // 4. Wide Flat Plate Cut-Patch Validation & Plate Wash Tip (Turns 28 & 32)
    if is_wide_flat_plate_geometry(a) {
        checklist.push(ChecklistItem {
            severity: AlertSeverity::Info,
            title: "Wide Flat Plate Detected — Validate with a 50×50 mm Cut Patch First".into(),
            detail: format!(
                "Before committing to the full {:.0}×{:.0} mm plate, wash Textured PEI with dish soap + warm water, heat-soak bed at {}°C for 5 min, and optionally test top-surface fusion on a 50×50 mm Cut patch.",
                a.bbox_size_mm[0], a.bbox_size_mm[1], fil.bed_temp_initial_c
            ),
        });
    }

    // 5. P1S Enclosure Venting & Functional Softening Temperature Warning (Turn 10!)
    checklist.push(ChecklistItem {
        severity: if material.is_pla_family() && fil.bed_temp_c >= 50 || material.is_high_temp_warping() {
            AlertSeverity::Warning
        } else {
            AlertSeverity::Info
        },
        title: format!(
            "P1S Enclosure & Thermal Limit (Softens ~{}°C)",
            brand.softening_temp_c
        ),
        detail: format!(
            "{} Functional heat limit: {} softens near {}°C (do not submerge in >{}°C hot liquids/wax pots; switch to ABS/ASA/PC for high-heat immersion for '{}').",
            fil.enclosure_venting_advice,
            brand.display_name(),
            brand.softening_temp_c,
            brand.softening_temp_c,
            model_name
        ),
    });

    // 6. Smooth/Engineering Plate Release Agent Guard
    if matches!(
        material,
        FilamentType::Petg | FilamentType::Pctg | FilamentType::Tpu95A | FilamentType::TpuSoft
    ) && matches!(
        req.build_plate,
        BuildPlate::SmoothPeiHighTemp | BuildPlate::EngineeringPlate
    ) {
        checklist.push(ChecklistItem {
            severity: AlertSeverity::Warning,
            title: "Apply Thin Glue Stick Release Layer & Cool Completely Before Removal".into(),
            detail: format!(
                "{} welds to smooth PEI/Engineering sheets. Apply thin glue stick and let plate cool to room temperature before flexing.",
                brand.display_name()
            ),
        });
    }

    // 7. P1S Build Volume & Front-Left AMS Cutter Exclusion Check
    if !a.fits_p1s_full_bed_bypass {
        checklist.push(ChecklistItem {
            severity: AlertSeverity::CriticalInterlock,
            title: "Model Exceeds P1S 256 × 256 × 256 mm Build Volume".into(),
            detail: format!(
                "Oriented dimensions ({:.1} × {:.1} × {:.1} mm) exceed P1S travel limits.",
                a.bbox_size_mm[0], a.bbox_size_mm[1], a.bbox_size_mm[2]
            ),
        });
    } else if !a.fits_p1s_standard {
        checklist.push(ChecklistItem {
            severity: AlertSeverity::Warning,
            title: "P1S Front-Left 18 × 28 mm Filament Cutter Exclusion Zone".into(),
            detail: "Footprint enters the front-left AMS cutter lever zone unless repositioned or printed single-spool with cutter bypass.".into(),
        });
    }
}

#[inline]
fn round2(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

#[inline]
fn round3(v: f32) -> f32 {
    (v * 1000.0).round() / 1000.0
}

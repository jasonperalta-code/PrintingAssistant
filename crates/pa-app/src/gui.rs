use crate::cli::install_orca_plugin_to;
use eframe::egui::epaint::{Mesh as EguiMesh, Vertex as EguiVertex, WHITE_UV};
use eframe::egui::{
    self, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2,
};
use pa_core::{
    AlertSeverity, BuildPlate, CalibrationCouponKind, CameraStructureEvaluation,
    CornerPaObservation, DefectSymptom, EmpiricalTestObservation, FeedRoute, FilamentBrandSpec,
    FilamentType, GeneratedCalibrationCoupon, LoadedBuildPart, LoadedProject, Mat3,
    OptimizationReport, OptimizationRequest, P1S_BED_X, P1S_BED_Y, P1S_CUTTER_EXCLUSION_X,
    P1S_CUTTER_EXCLUSION_Y, P1sNozzle, PrintIntent, ProjectFormat, SlicerTarget, SpeedGrade,
    SupportSnapObservation, ThreeMfExportOptions, TopSurfaceObservation, TriangleMesh,
    UserTuningOverrides, Vec3, WorkspaceSettings, apply_defect_remediation,
    capture_and_evaluate_p1s_still, default_filament_preset_filename,
    default_process_preset_filename, diagnose_defect, discover_slicer_in,
    evaluate_still_image_file, export_filament_preset_to_destination, export_presets_to_slicer,
    export_process_preset_to_destination, export_standalone_filament_preset_file,
    export_standalone_process_preset_file, generate_calibration_coupon_3mf, launch_in_slicer,
    load_full_brand_catalog_in, load_project, parse_brand_spec_from_listing_text,
    record_and_apply_calibration_point, recommended_brand_calibration_sequence,
    run_full_optimization, run_standalone_profile_tuning, save_custom_brand_spec_in,
    write_optimized_3mf_with_options,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const BAMBU_GREEN: Color32 = Color32::from_rgb(0, 174, 66);
const BAMBU_GREEN_DARK: Color32 = Color32::from_rgb(18, 72, 40);
const PANEL_BG: Color32 = Color32::from_rgb(22, 24, 29);
const CARD_BG: Color32 = Color32::from_rgb(31, 34, 42);
const MODIFIER_CARD_BG: Color32 = Color32::from_rgb(26, 36, 34);
const OVERHANG_RED: Color32 = Color32::from_rgb(235, 78, 68);
const AMBER_ACCENT: Color32 = Color32::from_rgb(255, 196, 87);

/// Primary top-level front-facing workspaces:
/// - Model & .3MF modification is cleanly separated from Tuning & Profiles
/// - Calibration Suite is its own dedicated top-level tab
/// - Camera & Diagnostics has its own dedicated workspace
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WorkspaceSection {
    ModelAnd3mfBuilder,
    TuningAndProfiles,
    CalibrationSuite,
    CameraAndDiagnostics,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiagnosticsSubTab {
    CameraCheck,
    DefectTroubleshooter,
    HardwareAndSlicerPlugin,
}

pub struct PrintingAssistantApp {
    workspace: WorkspaceSettings,
    brand_catalog: Vec<FilamentBrandSpec>,
    listing_paste_text: String,

    // Top-level navigation
    section: WorkspaceSection,
    diag_subtab: DiagnosticsSubTab,

    // Loaded 3D model state (kept completely separate from standalone tuning & calibration coupons)
    source_path: Option<PathBuf>,
    project: Option<LoadedProject>,
    model_report: Option<OptimizationReport>,
    selected_candidate_idx: usize,

    // Dedicated `.3MF File Modifiers` state (explicitly controls what mutates the output .3MF)
    modify_3mf_orientation: bool,
    embed_3mf_process_settings: bool,
    embed_3mf_filament_profile: bool,

    // Standalone Tuning & Profile state (always available even with zero 3D model loaded!)
    request: OptimizationRequest,
    standalone_report: OptimizationReport,
    couple_tuning_with_loaded_model: bool,
    user_tuning: UserTuningOverrides,

    // High-Yield Calibration Suite state (never clobbers `project`)
    selected_coupon_kind: CalibrationCouponKind,
    last_generated_coupon: Option<GeneratedCalibrationCoupon>,
    cal_obs: EmpiricalTestObservation,
    cal_mvs_input: String,
    cal_matte_speed_input: String,
    cal_20x_input: String,
    cal_20y_input: String,
    last_cal_adjustments: Vec<String>,

    // Occasional Still-Only Camera Check state
    camera_progress_pct: u8,
    save_camera_stills: bool,
    occasional_timer_enabled: bool,
    next_occasional_still_at: Option<Instant>,
    last_camera_eval: Option<CameraStructureEvaluation>,

    // Artifact-free 3D viewport camera state
    cam_yaw: f32,
    cam_pitch: f32,
    cam_zoom: f32,
    cam_pan: Vec2,
    highlight_overhangs: bool,
    show_imported_comparison: bool,

    status_banner: Option<(bool, String)>,
}

impl PrintingAssistantApp {
    pub fn new(cc: &eframe::CreationContext<'_>, initial_file: Option<PathBuf>) -> Self {
        configure_dark_theme(&cc.egui_ctx);
        let workspace = WorkspaceSettings::load();
        let brand_catalog = load_full_brand_catalog_in(Some(&workspace.destination_dir));
        let mut request = OptimizationRequest::default();
        if let Some(first) = brand_catalog.first() {
            request.brand_spec = first.clone();
        }
        let standalone_report = run_standalone_profile_tuning(&request);

        let mut app = Self {
            workspace,
            brand_catalog,
            listing_paste_text: String::new(),
            section: WorkspaceSection::ModelAnd3mfBuilder,
            diag_subtab: DiagnosticsSubTab::CameraCheck,
            source_path: None,
            project: None,
            model_report: None,
            selected_candidate_idx: 0,
            modify_3mf_orientation: true,
            embed_3mf_process_settings: true,
            embed_3mf_filament_profile: true,
            request,
            standalone_report,
            couple_tuning_with_loaded_model: true,
            user_tuning: UserTuningOverrides::default(),
            selected_coupon_kind: CalibrationCouponKind::MasterHighYieldPlate,
            last_generated_coupon: None,
            cal_obs: EmpiricalTestObservation::default(),
            cal_mvs_input: String::new(),
            cal_matte_speed_input: String::new(),
            cal_20x_input: String::new(),
            cal_20y_input: String::new(),
            last_cal_adjustments: Vec::new(),
            camera_progress_pct: 55,
            save_camera_stills: true,
            occasional_timer_enabled: false,
            next_occasional_still_at: None,
            last_camera_eval: None,
            cam_yaw: -0.48,
            cam_pitch: 0.62,
            cam_zoom: 1.0,
            cam_pan: Vec2::ZERO,
            highlight_overhangs: true,
            show_imported_comparison: false,
            status_banner: None,
        };

        if let Some(path) = initial_file {
            app.load_file(&path);
        }
        app
    }

    fn set_destination_folder(&mut self, folder: PathBuf) {
        self.workspace.destination_dir = folder.clone();
        if let Err(e) = std::fs::create_dir_all(&folder) {
            self.status_banner = Some((
                false,
                format!("Could not create folder {}: {}", folder.display(), e),
            ));
            return;
        }
        let _ = self.workspace.save();
        self.brand_catalog = load_full_brand_catalog_in(Some(&folder));
        if let Some(updated_match) = self
            .brand_catalog
            .iter()
            .find(|b| b.id == self.request.brand_spec.id)
        {
            self.request.brand_spec = updated_match.clone();
        }
        self.recompute_all();
        self.status_banner = Some((
            true,
            format!(
                "Destination folder set to: {} (Zero AppData writes).",
                folder.display()
            ),
        ));
    }

    fn reset_camera_view(&mut self) {
        self.cam_yaw = -0.48;
        self.cam_pitch = 0.62;
        self.cam_zoom = 1.0;
        self.cam_pan = Vec2::ZERO;
    }

    fn load_file(&mut self, path: &Path) {
        match load_project(path) {
            Ok(proj) => {
                let name = proj.name.clone();
                let tris = proj.mesh.triangles.len();
                let part_count = proj.parts.len();
                self.source_path = Some(path.to_path_buf());
                // Smart default: when loading a multi-part .3mf plate (like a 4-object pre-arranged plate),
                // preserve the existing plate layout by default unless the user toggles orientation modification ON!
                let is_multipart_plate =
                    proj.source_format == ProjectFormat::ThreeMf && part_count > 1;
                self.project = Some(proj);
                self.selected_candidate_idx = 0;
                self.show_imported_comparison = false;
                self.reset_camera_view();
                self.recompute_all();

                if is_multipart_plate {
                    self.modify_3mf_orientation = false;
                } else if let Some(ref rep) = self.model_report {
                    self.modify_3mf_orientation = rep.best_orientation.rotation != Mat3::IDENTITY;
                }

                self.section = WorkspaceSection::ModelAnd3mfBuilder;
                self.status_banner = Some((
                    true,
                    format!(
                        "Loaded '{}' ({} part{}, {} triangles) — Print Settings & {} Filament Profile ready to embed into .3MF.",
                        name,
                        part_count,
                        if part_count == 1 { "" } else { "s" },
                        tris,
                        self.request.brand_spec.display_name()
                    ),
                ));
            }
            Err(err) => {
                self.status_banner =
                    Some((false, format!("Failed to open {}: {}", path.display(), err)));
            }
        }
    }

    fn load_demo_bracket(&mut self) {
        let mesh = build_demo_cantilever_bracket();
        let part = LoadedBuildPart {
            object_id: "1".into(),
            name: mesh.name.clone(),
            mesh: mesh.clone(),
        };
        self.source_path = None;
        self.project = Some(LoadedProject {
            source_format: ProjectFormat::Stl,
            name: mesh.name.clone(),
            mesh,
            parts: vec![part],
            embedded_project_settings: None,
        });
        self.selected_candidate_idx = 0;
        self.modify_3mf_orientation = true;
        self.show_imported_comparison = false;
        self.reset_camera_view();
        self.recompute_all();
        self.section = WorkspaceSection::ModelAnd3mfBuilder;
        self.status_banner = Some((
            true,
            format!(
                "Loaded built-in Demo Overhanging Bracket tuned for {}.",
                self.request.brand_spec.display_name()
            ),
        ));
    }

    fn recompute_all(&mut self) {
        let mut standalone = run_standalone_profile_tuning(&self.request);
        standalone.apply_user_tuning(&self.user_tuning);
        self.standalone_report = standalone;

        if let Some(ref proj) = self.project {
            let mut mrep = run_full_optimization(&proj.mesh, &self.request);
            mrep.apply_user_tuning(&self.user_tuning);
            if self.selected_candidate_idx >= mrep.top_orientations.len() {
                self.selected_candidate_idx = 0;
            }
            self.model_report = Some(mrep);
        } else {
            self.model_report = None;
        }
    }

    /// Returns the active profile report used in the Tuning workspace & standalone exports.
    fn active_tuning_report(&self) -> &OptimizationReport {
        if self.couple_tuning_with_loaded_model
            && let Some(ref mrep) = self.model_report
        {
            return mrep;
        }
        &self.standalone_report
    }

    /// Returns the report that will be embedded into `.3MF` exports (couples model rules + any manual tuning).
    fn active_3mf_report(&self) -> &OptimizationReport {
        self.model_report.as_ref().unwrap_or(&self.standalone_report)
    }

    fn selected_candidate_rotation(&self) -> Mat3 {
        let Some(ref rep) = self.model_report else {
            return Mat3::IDENTITY;
        };
        rep.top_orientations
            .get(self.selected_candidate_idx)
            .map(|c| c.rotation)
            .unwrap_or(rep.best_orientation.rotation)
    }

    fn effective_preview_rotation(&self) -> Option<Mat3> {
        if self.show_imported_comparison || !self.modify_3mf_orientation {
            None
        } else {
            Some(self.selected_candidate_rotation())
        }
    }

    fn write_current_3mf_to(&mut self, target: &Path) -> Result<(), String> {
        let Some(ref proj) = self.project else {
            return Err("No 3D model is currently loaded.".into());
        };
        let rep = self.active_3mf_report().clone();
        let rot = self.selected_candidate_rotation();
        let opts = ThreeMfExportOptions {
            source_path: self.source_path.as_deref(),
            modify_orientation: self.modify_3mf_orientation,
            rotation: rot,
            parts: Some(&proj.parts),
            include_process_settings: self.embed_3mf_process_settings,
            include_filament_profile: self.embed_3mf_filament_profile,
            report: Some(&rep),
        };
        write_optimized_3mf_with_options(target, &proj.mesh, &opts).map_err(|e| e.to_string())
    }

    fn save_optimized_3mf_interactive(&mut self) -> Option<PathBuf> {
        let proj_name = self.project.as_ref()?.name.clone();
        let _ = std::fs::create_dir_all(&self.workspace.destination_dir);
        let default_name = format!("{}_P1S_optimized.3mf", proj_name);
        let target = rfd::FileDialog::new()
            .set_directory(&self.workspace.destination_dir)
            .set_file_name(&default_name)
            .add_filter("3MF Slicer Project", &["3mf"])
            .save_file()?;

        match self.write_current_3mf_to(&target) {
            Ok(()) => {
                let mut included = Vec::new();
                if self.modify_3mf_orientation {
                    included.push("Orientation");
                } else {
                    included.push("Original Layout");
                }
                if self.embed_3mf_process_settings {
                    included.push("Print Settings");
                }
                if self.embed_3mf_filament_profile {
                    included.push("Filament Profile");
                }
                self.status_banner = Some((
                    true,
                    format!(
                        "Saved .3MF [{}] -> {}",
                        included.join(" + "),
                        target.display()
                    ),
                ));
                Some(target)
            }
            Err(e) => {
                self.status_banner = Some((false, format!("Failed saving .3MF: {}", e)));
                None
            }
        }
    }

    fn quick_save_and_open_in(&mut self, target_slicer: SlicerTarget) {
        let Some(ref proj) = self.project else {
            return;
        };
        let _ = std::fs::create_dir_all(&self.workspace.destination_dir);
        let out_path = self
            .workspace
            .destination_dir
            .join(format!("{}_P1S_optimized.3mf", proj.name));
        if let Err(e) = self.write_current_3mf_to(&out_path) {
            self.status_banner = Some((false, format!("Could not write .3MF: {}", e)));
            return;
        }
        match launch_in_slicer(target_slicer, &out_path) {
            Ok(exe) => {
                self.status_banner = Some((
                    true,
                    format!(
                        "Opened {} (with embedded Print & Filament profiles) in {} ({})",
                        out_path.display(),
                        target_slicer.label(),
                        exe.display()
                    ),
                ));
            }
            Err(e) => {
                self.status_banner = Some((
                    false,
                    format!(
                        "Saved {}, but could not auto-launch {}: {}",
                        out_path.display(),
                        target_slicer.label(),
                        e
                    ),
                ));
            }
        }
    }

    fn save_standalone_filament_interactive(&mut self) {
        let rep = self.active_tuning_report().clone();
        let _ = std::fs::create_dir_all(&self.workspace.destination_dir);
        let default_name = default_filament_preset_filename(&rep);
        if let Some(target) = rfd::FileDialog::new()
            .set_directory(&self.workspace.destination_dir)
            .set_file_name(&default_name)
            .add_filter("Bambu / Orca Filament Preset (.json)", &["json"])
            .save_file()
        {
            match export_standalone_filament_preset_file(&rep, &target) {
                Ok(p) => {
                    self.status_banner = Some((
                        true,
                        format!("Saved standalone Filament Profile -> {}", p.display()),
                    ));
                }
                Err(e) => {
                    self.status_banner =
                        Some((false, format!("Filament profile export failed: {}", e)));
                }
            }
        }
    }

    fn save_standalone_process_interactive(&mut self) {
        let rep = self.active_tuning_report().clone();
        let _ = std::fs::create_dir_all(&self.workspace.destination_dir);
        let default_name = default_process_preset_filename(&rep);
        if let Some(target) = rfd::FileDialog::new()
            .set_directory(&self.workspace.destination_dir)
            .set_file_name(&default_name)
            .add_filter("Bambu / Orca Print Settings Preset (.json)", &["json"])
            .save_file()
        {
            match export_standalone_process_preset_file(&rep, &target) {
                Ok(p) => {
                    self.status_banner = Some((
                        true,
                        format!("Saved standalone Print Settings -> {}", p.display()),
                    ));
                }
                Err(e) => {
                    self.status_banner =
                        Some((false, format!("Print settings export failed: {}", e)));
                }
            }
        }
    }

    fn trigger_single_p1s_camera_still(&mut self) {
        let _ = self.workspace.save();
        let analysis = self
            .model_report
            .as_ref()
            .map(|r| &r.best_orientation.analysis);
        match capture_and_evaluate_p1s_still(
            &self.workspace.p1s_lan_ip,
            &self.workspace.p1s_access_code,
            analysis,
            &self.request.brand_spec,
            Some(self.camera_progress_pct),
            self.save_camera_stills,
            Some(&self.workspace.destination_dir),
        ) {
            Ok(eval) => {
                self.status_banner = Some((
                    true,
                    format!(
                        "Captured 1 occasional P1S chamber still ({}×{}) and closed socket immediately.",
                        eval.frame_dimensions[0], eval.frame_dimensions[1]
                    ),
                ));
                self.last_camera_eval = Some(eval);
            }
            Err(e) => {
                self.status_banner =
                    Some((false, format!("P1S single-still capture failed: {}", e)));
            }
        }
    }
}

impl eframe::App for PrintingAssistantApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if let Some(first) = dropped.first() {
            self.load_file(first);
        }

        if self.occasional_timer_enabled {
            let interval = Duration::from_secs(
                (self.workspace.occasional_still_interval_minutes.max(5) as u64) * 60,
            );
            let now = Instant::now();
            match self.next_occasional_still_at {
                None => {
                    self.next_occasional_still_at = Some(now + interval);
                    ctx.request_repaint_after(interval);
                }
                Some(deadline) if now >= deadline => {
                    self.trigger_single_p1s_camera_still();
                    self.next_occasional_still_at = Some(Instant::now() + interval);
                    ctx.request_repaint_after(interval);
                }
                Some(deadline) => {
                    ctx.request_repaint_after(deadline.saturating_duration_since(now));
                }
            }
        }

        // Top Global Header + Primary 4-Section Navigation Bar
        egui::TopBottomPanel::top("top_header")
            .frame(egui::Frame::NONE.fill(PANEL_BG).inner_margin(10.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("P1S Printing Assistant")
                            .font(FontId::proportional(19.0))
                            .strong()
                            .color(BAMBU_GREEN),
                    );
                    ui.separator();

                    // Primary Front-Facing Section Switcher
                    let nav_items = [
                        (
                            WorkspaceSection::ModelAnd3mfBuilder,
                            "1. Model & .3MF Builder",
                        ),
                        (
                            WorkspaceSection::TuningAndProfiles,
                            "2. Tuning & Standalone Profiles",
                        ),
                        (WorkspaceSection::CalibrationSuite, "3. Calibration Suite"),
                        (
                            WorkspaceSection::CameraAndDiagnostics,
                            "4. Camera & Diagnostics",
                        ),
                    ];
                    for (sec, title) in nav_items {
                        let is_active = self.section == sec;
                        let btn = egui::Button::new(
                            RichText::new(title)
                                .size(13.5)
                                .strong()
                                .color(if is_active {
                                    Color32::WHITE
                                } else {
                                    Color32::from_gray(200)
                                }),
                        )
                        .fill(if is_active {
                            BAMBU_GREEN
                        } else {
                            Color32::from_rgb(36, 40, 49)
                        })
                        .corner_radius(CornerRadius::same(6));
                        if ui.add(btn).clicked() {
                            self.section = sec;
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Choose Folder...").clicked()
                            && let Some(picked) = rfd::FileDialog::new()
                                .set_directory(&self.workspace.destination_dir)
                                .pick_folder()
                        {
                            self.set_destination_folder(picked);
                        }
                        ui.label(
                            RichText::new(format!(
                                "Destination: {}",
                                self.workspace.destination_dir.display()
                            ))
                            .size(11.5)
                            .color(Color32::from_gray(175)),
                        );
                    });
                });

                if let Some((ok, ref msg)) = self.status_banner {
                    ui.add_space(5.0);
                    let bg = if ok {
                        Color32::from_rgb(20, 58, 35)
                    } else {
                        Color32::from_rgb(75, 26, 26)
                    };
                    egui::Frame::NONE
                        .fill(bg)
                        .corner_radius(CornerRadius::same(5))
                        .inner_margin(6.0)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(msg).size(12.5).color(Color32::WHITE));
                            });
                        });
                }
            });

        // Main Workspace Area — renders ONLY the selected top-level workspace cleanly
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgb(26, 29, 35))
                    .inner_margin(12.0),
            )
            .show(ctx, |ui| match self.section {
                WorkspaceSection::ModelAnd3mfBuilder => self.draw_model_and_3mf_workspace(ui),
                WorkspaceSection::TuningAndProfiles => self.draw_tuning_and_profiles_workspace(ui),
                WorkspaceSection::CalibrationSuite => self.draw_calibration_suite_workspace(ui),
                WorkspaceSection::CameraAndDiagnostics => {
                    self.draw_camera_and_diagnostics_workspace(ui)
                }
            });
    }
}

impl PrintingAssistantApp {
    // =========================================================================
    // WORKSPACE 1: MODEL & .3MF BUILDER (Separates 3D Model + .3MF Modifiers)
    // =========================================================================
    fn draw_model_and_3mf_workspace(&mut self, ui: &mut egui::Ui) {
        // Top Model Loader & Active Tuning Link Strip
        egui::Frame::NONE
            .fill(CARD_BG)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Open .3MF / .STL...")
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(BAMBU_GREEN),
                        )
                        .clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .add_filter("3D Models (.3mf, .stl)", &["3mf", "stl"])
                            .pick_file()
                    {
                        self.load_file(&path);
                    }
                    if ui.button("Load Demo Bracket").clicked() {
                        self.load_demo_bracket();
                    }

                    ui.separator();
                    ui.label(
                        RichText::new("Active Profile Feeding Into .3MF:")
                            .size(12.0)
                            .color(Color32::from_gray(175)),
                    );

                    // Quick brand & nozzle selectors synced directly with Tuning tab
                    let mut changed = false;
                    let brand_lbl = self.request.brand_spec.display_name();
                    egui::ComboBox::from_id_salt("model_bar_brand")
                        .selected_text(&brand_lbl)
                        .width(220.0)
                        .show_ui(ui, |ui| {
                            for b in &self.brand_catalog {
                                if ui
                                    .selectable_label(
                                        self.request.brand_spec.id == b.id,
                                        b.display_name(),
                                    )
                                    .clicked()
                                {
                                    self.request.brand_spec = b.clone();
                                    changed = true;
                                }
                            }
                        });
                    egui::ComboBox::from_id_salt("model_bar_nozzle")
                        .selected_text(self.request.nozzle.label())
                        .width(205.0)
                        .show_ui(ui, |ui| {
                            for n in P1sNozzle::ALL {
                                if ui
                                    .selectable_value(&mut self.request.nozzle, n, n.label())
                                    .changed()
                                {
                                    changed = true;
                                }
                            }
                        });
                    if changed {
                        self.recompute_all();
                    }

                    if ui.button("Edit Tuning & Standalone Profiles ->").clicked() {
                        self.section = WorkspaceSection::TuningAndProfiles;
                    }
                });
            });

        ui.add_space(8.0);

        if self.project.is_none() || self.model_report.is_none() {
            egui::Frame::NONE
                .fill(CARD_BG)
                .corner_radius(CornerRadius::same(10))
                .inner_margin(32.0)
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(36.0);
                        ui.label(
                            RichText::new("Drop a .3MF or .STL Model Here to Inspect & Build an Optimized .3MF")
                                .size(20.0)
                                .strong()
                                .color(Color32::WHITE),
                        );
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new(
                                "• Want to tune or export standalone Filament Profiles & Print Settings without a model? Open '2. Tuning & Standalone Profiles' above.\n• Want to print minimal-filament P1S test coupons? Open '3. Calibration Suite' above.",
                            )
                            .size(13.5)
                            .color(Color32::from_gray(180)),
                        );
                        ui.add_space(18.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Go to Standalone Tuning & Profiles")
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(Color32::from_rgb(48, 56, 70)),
                                )
                                .clicked()
                            {
                                self.section = WorkspaceSection::TuningAndProfiles;
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Go to Calibration Suite")
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(Color32::from_rgb(48, 56, 70)),
                                )
                                .clicked()
                            {
                                self.section = WorkspaceSection::CalibrationSuite;
                            }
                        });
                        ui.add_space(36.0);
                    });
                });
            return;
        }

        // Two-column layout:
        // Left (~58%): Crisp Artifact-Free 3D Bambu Textured PEI Viewport + Geometry Summary
        // Right (~42%): Dedicated ".3MF FILE MODIFIERS & EXPORT" Section (everything that mutates the .3MF!)
        let avail_w = ui.available_width();
        let left_w = (avail_w * 0.57).max(420.0);
        let right_w = (avail_w - left_w - 12.0).max(320.0);

        ui.horizontal_top(|ui| {
            // LEFT COLUMN: 3D Build Plate Viewport & Orientation Table
            ui.allocate_ui(Vec2::new(left_w, ui.available_height()), |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("model_left_scroll")
                    .show(ui, |ui| {
                        // Viewport Camera Controls Bar
                        egui::Frame::NONE
                            .fill(Color32::from_rgb(19, 21, 26))
                            .corner_radius(CornerRadius::same(8))
                            .stroke(Stroke::new(1.0_f32, Color32::from_gray(52)))
                            .inner_margin(8.0)
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new("Bambu Textured PEI (256×256)")
                                            .strong()
                                            .size(12.5)
                                            .color(BAMBU_GREEN),
                                    );
                                    if ui.small_button("Iso").clicked() {
                                        self.cam_yaw = -0.48;
                                        self.cam_pitch = 0.62;
                                        self.cam_pan = Vec2::ZERO;
                                    }
                                    if ui.small_button("Top").clicked() {
                                        self.cam_yaw = 0.0;
                                        self.cam_pitch = 1.52;
                                        self.cam_pan = Vec2::ZERO;
                                    }
                                    if ui.small_button("Front").clicked() {
                                        self.cam_yaw = 0.0;
                                        self.cam_pitch = 0.08;
                                        self.cam_pan = Vec2::ZERO;
                                    }
                                    if ui.small_button("Right").clicked() {
                                        self.cam_yaw = -std::f32::consts::FRAC_PI_2;
                                        self.cam_pitch = 0.12;
                                        self.cam_pan = Vec2::ZERO;
                                    }
                                    if ui.small_button("Fit").clicked() {
                                        self.reset_camera_view();
                                    }
                                    ui.separator();
                                    ui.checkbox(&mut self.highlight_overhangs, "Red >45° Overhangs");
                                    ui.checkbox(&mut self.show_imported_comparison, "Preview Original (0°)");
                                });

                                let vp_h = (ui.available_height() * 0.56).clamp(290.0, 440.0);
                                let (rect, response) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width(), vp_h),
                                    Sense::click_and_drag(),
                                );

                                if response.dragged_by(egui::PointerButton::Primary) {
                                    let d = response.drag_delta();
                                    self.cam_yaw += d.x * 0.010;
                                    self.cam_pitch = (self.cam_pitch + d.y * 0.009).clamp(0.02, 1.54);
                                }
                                if response.dragged_by(egui::PointerButton::Secondary)
                                    || response.dragged_by(egui::PointerButton::Middle)
                                {
                                    self.cam_pan += response.drag_delta();
                                }
                                if response.hovered() {
                                    let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                                    if scroll.abs() > 0.1 {
                                        self.cam_zoom =
                                            (self.cam_zoom * (1.0 + scroll * 0.0015)).clamp(0.35, 4.5);
                                    }
                                }

                                if let Some(ref proj) = self.project {
                                    let eff_rot = self.effective_preview_rotation();
                                    draw_3d_p1s_preview(
                                        ui.painter_at(rect),
                                        rect,
                                        proj,
                                        eff_rot,
                                        self.cam_yaw,
                                        self.cam_pitch,
                                        self.cam_zoom,
                                        self.cam_pan,
                                        self.highlight_overhangs,
                                    );
                                }

                                ui.horizontal(|ui| {
                                    if let Some(ref proj) = self.project {
                                        ui.label(
                                            RichText::new(format!(
                                                "Left-drag: Orbit  •  Right-drag: Pan  •  Scroll: Zoom  •  {} object(s), {} triangles",
                                                proj.parts.len(),
                                                proj.mesh.triangles.len()
                                            ))
                                            .size(11.0)
                                            .color(Color32::from_gray(150)),
                                        );
                                    }
                                });
                            });

                        ui.add_space(8.0);

                        // Model Geometry At-a-Glance KPI Cards
                        if let Some(ref rep) = self.model_report {
                            let active_cand = if self.modify_3mf_orientation {
                                rep.top_orientations
                                    .get(self.selected_candidate_idx)
                                    .unwrap_or(&rep.best_orientation)
                            } else {
                                &rep.imported_orientation
                            };
                            let a = &active_cand.analysis;

                            egui::Frame::NONE
                                .fill(CARD_BG)
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(10.0)
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "Model Summary — {} ({:.1} × {:.1} × {:.1} mm)",
                                            rep.model_name,
                                            a.bbox_size_mm[0],
                                            a.bbox_size_mm[1],
                                            a.bbox_size_mm[2]
                                        ))
                                        .strong()
                                        .color(Color32::WHITE),
                                    );
                                    ui.add_space(4.0);
                                    ui.columns(4, |cols| {
                                        metric_tile(
                                            &mut cols[0],
                                            "Est. Time / Weight",
                                            &format!(
                                                "~{:.0}m / {:.1}g",
                                                rep.estimated_print_time_minutes,
                                                rep.estimated_filament_grams
                                            ),
                                            BAMBU_GREEN,
                                        );
                                        metric_tile(
                                            &mut cols[1],
                                            "PEI Bed Contact",
                                            &format!("{:.0} mm²", a.bed_contact_area_mm2),
                                            Color32::WHITE,
                                        );
                                        metric_tile(
                                            &mut cols[2],
                                            ">45° Overhang",
                                            &format!("{:.0} mm²", a.overhang_area_45_mm2),
                                            if a.overhang_area_45_mm2 > 120.0 {
                                                AMBER_ACCENT
                                            } else {
                                                BAMBU_GREEN
                                            },
                                        );
                                        metric_tile(
                                            &mut cols[3],
                                            "Wide Flat Roof",
                                            &format!("{:.0} mm²", a.flat_top_surface_area_mm2),
                                            Color32::WHITE,
                                        );
                                    });
                                });
                        }
                    });
            });

            ui.add_space(10.0);

            // RIGHT COLUMN: DEDICATED ".3MF FILE MODIFIERS & EXPORT" SECTION
            ui.allocate_ui(Vec2::new(right_w, ui.available_height()), |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("model_right_scroll")
                    .show(ui, |ui| {
                        let part_count = self.project.as_ref().map(|p| p.parts.len()).unwrap_or(1);

                        egui::Frame::NONE
                            .fill(MODIFIER_CARD_BG)
                            .stroke(Stroke::new(1.5_f32, BAMBU_GREEN))
                            .corner_radius(CornerRadius::same(9))
                            .inner_margin(12.0)
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(".3MF FILE MODIFIERS & EXPORT")
                                        .size(15.0)
                                        .strong()
                                        .color(BAMBU_GREEN),
                                );
                                ui.label(
                                    RichText::new(
                                        "Choose exactly which changes and profiles are written into your .3MF project file:",
                                    )
                                    .size(12.0)
                                    .color(Color32::from_gray(195)),
                                );
                                ui.separator();

                                // 1. Orientation Modifier Toggle + Candidate Picker
                                ui.checkbox(
                                    &mut self.modify_3mf_orientation,
                                    RichText::new("1. Modify Geometry Orientation / Printing Angle in .3MF")
                                        .strong(),
                                );
                                if part_count > 1 && !self.modify_3mf_orientation {
                                    ui.label(
                                        RichText::new(format!(
                                            "   Preserving your {}-part plate arrangement untouched on Z=0.",
                                            part_count
                                        ))
                                        .size(11.5)
                                        .color(BAMBU_GREEN),
                                    );
                                } else if part_count > 1 && self.modify_3mf_orientation {
                                    ui.label(
                                        RichText::new(format!(
                                            "   Multi-part safe mode: rotates each of the {} parts in place on Z=0.",
                                            part_count
                                        ))
                                        .size(11.5)
                                        .color(AMBER_ACCENT),
                                    );
                                }

                                if self.modify_3mf_orientation
                                    && let Some(ref rep) = self.model_report
                                {
                                    ui.add_space(4.0);
                                    egui::ComboBox::from_id_salt("3mf_orient_pick")
                                        .selected_text(
                                            rep.top_orientations
                                                .get(self.selected_candidate_idx)
                                                .map(|c| {
                                                    format!(
                                                        "{} (Score {:.1})",
                                                        c.label, c.total_score
                                                    )
                                                })
                                                .unwrap_or_else(|| rep.best_orientation.label.clone()),
                                        )
                                        .width(right_w - 36.0)
                                        .show_ui(ui, |ui| {
                                            for (idx, cand) in rep.top_orientations.iter().enumerate() {
                                                let lbl = format!(
                                                    "{}{} — Score {:.1} | OH {:.0} mm² | H {:.1} mm",
                                                    if idx == 0 { "★ " } else { "" },
                                                    cand.label,
                                                    cand.total_score,
                                                    cand.analysis.overhang_area_45_mm2,
                                                    cand.analysis.bbox_size_mm[2]
                                                );
                                                if ui
                                                    .selectable_label(
                                                        self.selected_candidate_idx == idx,
                                                        lbl,
                                                    )
                                                    .clicked()
                                                {
                                                    self.selected_candidate_idx = idx;
                                                    self.show_imported_comparison = false;
                                                }
                                            }
                                        });
                                }

                                ui.add_space(8.0);

                                // 2. Embedded Print Settings (Process) Toggle + Summary
                                ui.checkbox(
                                    &mut self.embed_3mf_process_settings,
                                    RichText::new("2. Embed Optimized Print Settings (Process) in .3MF")
                                        .strong(),
                                );
                                {
                                    let p = &self.active_3mf_report().process;
                                    ui.label(
                                        RichText::new(format!(
                                            "   {:.2}mm layer • {} walls • {} top shells ({}) • {}% {} • Supports {} ({})",
                                            p.layer_height_mm,
                                            p.wall_loops,
                                            p.top_shell_layers,
                                            p.top_surface_pattern,
                                            p.sparse_infill_density_percent,
                                            p.sparse_infill_pattern,
                                            if p.enable_support { "ON" } else { "OFF" },
                                            p.support_style
                                        ))
                                        .size(11.5)
                                        .color(Color32::from_gray(195)),
                                    );
                                }

                                ui.add_space(8.0);

                                // 3. Embedded Filament Profile Toggle + Summary
                                ui.checkbox(
                                    &mut self.embed_3mf_filament_profile,
                                    RichText::new("3. Embed Tuned Filament Profile in .3MF")
                                        .strong(),
                                );
                                {
                                    let f = &self.active_3mf_report().filament_preset;
                                    ui.label(
                                        RichText::new(format!(
                                            "   {} • Nozzle {}/{}°C • Bed {}°C • Flow {:.3} • MVS {:.1} mm³/s • Aux {}%",
                                            f.brand_display,
                                            f.nozzle_temp_initial_c,
                                            f.nozzle_temp_c,
                                            f.bed_temp_c,
                                            f.flow_ratio,
                                            f.max_volumetric_speed_mm3s,
                                            f.p1s_aux_fan_percent
                                        ))
                                        .size(11.5)
                                        .color(Color32::from_gray(195)),
                                    );
                                }

                                ui.add_space(8.0);

                                // 4. Build Plate Selection written into .3MF
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("4. Target Plate:").strong());
                                    let mut plate_changed = false;
                                    egui::ComboBox::from_id_salt("3mf_plate_pick")
                                        .selected_text(self.request.build_plate.label())
                                        .width(right_w - 135.0)
                                        .show_ui(ui, |ui| {
                                            for pl in BuildPlate::ALL {
                                                if ui
                                                    .selectable_value(
                                                        &mut self.request.build_plate,
                                                        pl,
                                                        pl.label(),
                                                    )
                                                    .changed()
                                                {
                                                    plate_changed = true;
                                                }
                                            }
                                        });
                                    if plate_changed {
                                        self.recompute_all();
                                    }
                                });

                                ui.add_space(10.0);
                                if ui
                                    .add_sized(
                                        [ui.available_width(), 36.0],
                                        egui::Button::new(
                                            RichText::new(
                                                "Save Optimized .3MF (Includes Print & Filament Profiles)",
                                            )
                                            .strong()
                                            .color(Color32::WHITE),
                                        )
                                        .fill(BAMBU_GREEN),
                                    )
                                    .clicked()
                                {
                                    let _ = self.save_optimized_3mf_interactive();
                                }

                                ui.add_space(6.0);
                                ui.columns(2, |cols| {
                                    if cols[0]
                                        .add_sized(
                                            [cols[0].available_width(), 28.0],
                                            egui::Button::new("Open .3MF in Bambu Studio"),
                                        )
                                        .clicked()
                                    {
                                        self.quick_save_and_open_in(SlicerTarget::BambuStudio);
                                    }
                                    if cols[1]
                                        .add_sized(
                                            [cols[1].available_width(), 28.0],
                                            egui::Button::new("Open .3MF in OrcaSlicer"),
                                        )
                                        .clicked()
                                    {
                                        self.quick_save_and_open_in(SlicerTarget::OrcaSlicer);
                                    }
                                });
                            });

                        ui.add_space(10.0);

                        // Standalone Preset Quick-Export Card right below .3MF Modifiers
                        egui::Frame::NONE
                            .fill(CARD_BG)
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(12.0)
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("Standalone Profile Export (Also Included in .3MF)")
                                        .strong()
                                        .color(AMBER_ACCENT),
                                );
                                ui.label(
                                    RichText::new(
                                        "Export the Filament Profile or Print Settings independently as standalone Bambu / Orca .json files:",
                                    )
                                    .size(11.5)
                                    .color(Color32::from_gray(175)),
                                );
                                ui.add_space(6.0);
                                ui.columns(2, |cols| {
                                    if cols[0]
                                        .add_sized(
                                            [cols[0].available_width(), 28.0],
                                            egui::Button::new("Save Filament Profile (.json)..."),
                                        )
                                        .clicked()
                                    {
                                        self.save_standalone_filament_interactive();
                                    }
                                    if cols[1]
                                        .add_sized(
                                            [cols[1].available_width(), 28.0],
                                            egui::Button::new("Save Print Settings (.json)..."),
                                        )
                                        .clicked()
                                    {
                                        self.save_standalone_process_interactive();
                                    }
                                });
                            });

                        // Important Hardware / Safety Alerts for this specific model
                        if let Some(ref rep) = self.model_report {
                            ui.add_space(10.0);
                            egui::Frame::NONE
                                .fill(CARD_BG)
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(10.0)
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("Model & Hardware Pre-Flight Checks")
                                            .strong()
                                            .color(Color32::WHITE),
                                    );
                                    for item in &rep.checklist {
                                        let col = match item.severity {
                                            AlertSeverity::CriticalInterlock => OVERHANG_RED,
                                            AlertSeverity::Warning => AMBER_ACCENT,
                                            AlertSeverity::Info => BAMBU_GREEN,
                                        };
                                        ui.add_space(4.0);
                                        ui.label(
                                            RichText::new(format!("• {}", item.title))
                                                .strong()
                                                .size(12.0)
                                                .color(col),
                                        );
                                        ui.label(
                                            RichText::new(&item.detail)
                                                .size(11.5)
                                                .color(Color32::from_gray(180)),
                                        );
                                    }
                                });
                        }
                    });
            });
        });
    }

    // =========================================================================
    // WORKSPACE 2: TUNING & STANDALONE PROFILES (Model-Independent!)
    // =========================================================================
    fn draw_tuning_and_profiles_workspace(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("tuning_scroll")
            .show(ui, |ui| {
                // Top Hardware & Brand Selector Card
                let mut req_changed = false;
                egui::Frame::NONE
                    .fill(CARD_BG)
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new("FILAMENT & P1S HARDWARE TUNING ENGINE")
                                    .size(15.0)
                                    .strong()
                                    .color(BAMBU_GREEN),
                            );
                            ui.separator();
                            if self.project.is_some() {
                                ui.checkbox(
                                    &mut self.couple_tuning_with_loaded_model,
                                    "Couple with Loaded Model Geometry Rules",
                                );
                            } else {
                                ui.label(
                                    RichText::new("Standalone Mode (No 3D Model Required)")
                                        .size(12.0)
                                        .color(AMBER_ACCENT),
                                );
                            }

                            if self.user_tuning.has_any()
                                && ui.button("Reset Manual Tweaks to Auto-Calibrated").clicked()
                            {
                                self.user_tuning = UserTuningOverrides::default();
                                req_changed = true;
                            }
                        });

                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Brand & Spool:");
                            let brand_label = self.request.brand_spec.display_name();
                            egui::ComboBox::from_id_salt("tune_brand_combo")
                                .selected_text(&brand_label)
                                .width(245.0)
                                .show_ui(ui, |ui| {
                                    for b in &self.brand_catalog {
                                        let lbl = if b.calibration_data_points > 0 {
                                            format!(
                                                "{} [{} cal pts]",
                                                b.display_name(),
                                                b.calibration_data_points
                                            )
                                        } else {
                                            b.display_name()
                                        };
                                        if ui
                                            .selectable_label(
                                                self.request.brand_spec.id == b.id,
                                                lbl,
                                            )
                                            .clicked()
                                        {
                                            self.request.brand_spec = b.clone();
                                            self.user_tuning = UserTuningOverrides::default();
                                            req_changed = true;
                                        }
                                    }
                                });

                            ui.label("Nozzle:");
                            egui::ComboBox::from_id_salt("tune_nozzle_combo")
                                .selected_text(self.request.nozzle.label())
                                .width(215.0)
                                .show_ui(ui, |ui| {
                                    for n in P1sNozzle::ALL {
                                        if ui
                                            .selectable_value(
                                                &mut self.request.nozzle,
                                                n,
                                                n.label(),
                                            )
                                            .changed()
                                        {
                                            req_changed = true;
                                        }
                                    }
                                });

                            ui.label("Intent:");
                            egui::ComboBox::from_id_salt("tune_intent_combo")
                                .selected_text(self.request.intent.label())
                                .width(175.0)
                                .show_ui(ui, |ui| {
                                    for it in PrintIntent::ALL {
                                        if ui
                                            .selectable_value(
                                                &mut self.request.intent,
                                                it,
                                                it.label(),
                                            )
                                            .changed()
                                        {
                                            req_changed = true;
                                        }
                                    }
                                });
                        });

                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Build Plate:");
                            egui::ComboBox::from_id_salt("tune_plate_combo")
                                .selected_text(self.request.build_plate.label())
                                .width(210.0)
                                .show_ui(ui, |ui| {
                                    for p in BuildPlate::ALL {
                                        if ui
                                            .selectable_value(
                                                &mut self.request.build_plate,
                                                p,
                                                p.label(),
                                            )
                                            .changed()
                                        {
                                            req_changed = true;
                                        }
                                    }
                                });

                            ui.label("Spool Route:");
                            egui::ComboBox::from_id_salt("tune_route_combo")
                                .selected_text(self.request.feed_route.label())
                                .width(235.0)
                                .show_ui(ui, |ui| {
                                    for r in FeedRoute::ALL {
                                        if ui
                                            .selectable_value(
                                                &mut self.request.feed_route,
                                                r,
                                                r.label(),
                                            )
                                            .changed()
                                        {
                                            req_changed = true;
                                        }
                                    }
                                });

                            ui.label("Layer Height:");
                            let lh_lbl = match self.request.layer_height_override_mm {
                                None => "Auto (By Nozzle & Intent)".to_string(),
                                Some(v) => format!("{:.2} mm", v),
                            };
                            egui::ComboBox::from_id_salt("tune_lh_combo")
                                .selected_text(lh_lbl)
                                .width(175.0)
                                .show_ui(ui, |ui| {
                                    if ui
                                        .selectable_value(
                                            &mut self.request.layer_height_override_mm,
                                            None,
                                            "Auto (By Nozzle & Intent)",
                                        )
                                        .changed()
                                    {
                                        req_changed = true;
                                    }
                                    for lh in [0.08, 0.12, 0.16, 0.20, 0.24, 0.28, 0.32, 0.40] {
                                        if ui
                                            .selectable_value(
                                                &mut self.request.layer_height_override_mm,
                                                Some(lh),
                                                format!("{:.2} mm", lh),
                                            )
                                            .changed()
                                        {
                                            req_changed = true;
                                        }
                                    }
                                });
                        });

                        ui.add_space(4.0);
                        ui.collapsing(
                            "Paste Store Listing / Spool Sticker or Create Custom Brand Spec",
                            |ui| {
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.listing_paste_text)
                                            .hint_text(
                                                "Paste Amazon/spool text e.g. 'Hatchbox PETG 220-245C Bed 70-80C 1.27'...",
                                            )
                                            .desired_width(520.0),
                                    );
                                    if ui.button("Auto-Parse Text").clicked()
                                        && !self.listing_paste_text.trim().is_empty()
                                    {
                                        self.request.brand_spec =
                                            parse_brand_spec_from_listing_text(&self.listing_paste_text);
                                        self.user_tuning = UserTuningOverrides::default();
                                        req_changed = true;
                                    }
                                });

                                let spec = &mut self.request.brand_spec;
                                ui.horizontal_wrapped(|ui| {
                                    ui.label("Brand:");
                                    req_changed |= ui
                                        .add(egui::TextEdit::singleline(&mut spec.brand).desired_width(110.0))
                                        .changed();
                                    ui.label("Line:");
                                    req_changed |= ui
                                        .add(egui::TextEdit::singleline(&mut spec.line).desired_width(120.0))
                                        .changed();
                                    egui::ComboBox::from_id_salt("spec_mat_c")
                                        .selected_text(spec.material.label())
                                        .show_ui(ui, |ui| {
                                            for m in FilamentType::ALL {
                                                req_changed |= ui
                                                    .selectable_value(&mut spec.material, m, m.label())
                                                    .changed();
                                            }
                                        });
                                    egui::ComboBox::from_id_salt("spec_grd_c")
                                        .selected_text(spec.speed_grade.label())
                                        .show_ui(ui, |ui| {
                                            for g in SpeedGrade::ALL {
                                                req_changed |= ui
                                                    .selectable_value(&mut spec.speed_grade, g, g.label())
                                                    .changed();
                                            }
                                        });
                                    ui.label("Rated °C:");
                                    req_changed |= ui
                                        .add(
                                            egui::DragValue::new(&mut spec.datasheet_nozzle_temp_c[0])
                                                .range(170..=310),
                                        )
                                        .changed();
                                    ui.label("–");
                                    req_changed |= ui
                                        .add(
                                            egui::DragValue::new(&mut spec.datasheet_nozzle_temp_c[1])
                                                .range(180..=320),
                                        )
                                        .changed();
                                    if ui.button("Save Custom Brand to Destination").clicked() {
                                        spec.id = format!(
                                            "{}-{}",
                                            spec.brand.to_ascii_lowercase().replace(' ', "-"),
                                            spec.line.to_ascii_lowercase().replace(' ', "-")
                                        );
                                        if let Ok(p) = save_custom_brand_spec_in(
                                            spec,
                                            Some(&self.workspace.destination_dir),
                                        ) {
                                            self.brand_catalog = load_full_brand_catalog_in(Some(
                                                &self.workspace.destination_dir,
                                            ));
                                            self.status_banner = Some((
                                                true,
                                                format!("Saved custom brand spec -> {}", p.display()),
                                            ));
                                        }
                                    }
                                });
                            },
                        );
                    });

                if req_changed {
                    self.recompute_all();
                }

                ui.add_space(10.0);

                // Side-by-Side Front-Facing Cards:
                // Left: Filament Profile (Interactive Tuning + Standalone Export)
                // Right: Print Settings / Process Profile (Interactive Tuning + Standalone Export)
                let snap = self.active_tuning_report().clone();
                let dest = self.workspace.destination_dir.clone();
                let mut tune_changed = false;

                ui.columns(2, |cols| {
                    // LEFT CARD: FILAMENT PROFILE
                    egui::Frame::NONE
                        .fill(CARD_BG)
                        .stroke(Stroke::new(1.0_f32, Color32::from_gray(55)))
                        .corner_radius(CornerRadius::same(9))
                        .inner_margin(12.0)
                        .show(&mut cols[0], |ui| {
                            ui.label(
                                RichText::new("FILAMENT PROFILE (Standalone + Included in .3MF)")
                                    .size(14.5)
                                    .strong()
                                    .color(BAMBU_GREEN),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "{}  •  Inherits '{}'",
                                    snap.filament_preset.preset_name, snap.filament_preset.inherits
                                ))
                                .size(11.5)
                                .color(Color32::from_gray(170)),
                            );
                            ui.separator();

                            let mut noz_l1 = snap.filament_preset.nozzle_temp_initial_c;
                            let mut noz_run = snap.filament_preset.nozzle_temp_c;
                            ui.horizontal(|ui| {
                                ui.label("Nozzle Temp (L1 / Run °C):");
                                if ui
                                    .add(egui::DragValue::new(&mut noz_l1).range(175..=315).suffix("°C"))
                                    .changed()
                                {
                                    self.user_tuning.nozzle_temp_initial_c = Some(noz_l1);
                                    tune_changed = true;
                                }
                                if ui
                                    .add(egui::DragValue::new(&mut noz_run).range(175..=315).suffix("°C"))
                                    .changed()
                                {
                                    self.user_tuning.nozzle_temp_c = Some(noz_run);
                                    tune_changed = true;
                                }
                            });

                            let mut bed_l1 = snap.filament_preset.bed_temp_initial_c;
                            let mut bed_run = snap.filament_preset.bed_temp_c;
                            ui.horizontal(|ui| {
                                ui.label("Bed Temp (L1 / Run °C):    ");
                                if ui
                                    .add(egui::DragValue::new(&mut bed_l1).range(25..=120).suffix("°C"))
                                    .changed()
                                {
                                    self.user_tuning.bed_temp_initial_c = Some(bed_l1);
                                    tune_changed = true;
                                }
                                if ui
                                    .add(egui::DragValue::new(&mut bed_run).range(25..=120).suffix("°C"))
                                    .changed()
                                {
                                    self.user_tuning.bed_temp_c = Some(bed_run);
                                    tune_changed = true;
                                }
                            });

                            let mut flow = snap.filament_preset.flow_ratio;
                            let mut pa = snap.filament_preset.pressure_advance;
                            let mut mvs = snap.filament_preset.max_volumetric_speed_mm3s;
                            ui.horizontal(|ui| {
                                ui.label("Flow Ratio:");
                                if ui
                                    .add(egui::DragValue::new(&mut flow).speed(0.002).range(0.88..=1.08))
                                    .changed()
                                {
                                    self.user_tuning.flow_ratio = Some(flow);
                                    tune_changed = true;
                                }
                                ui.label("PA (K):");
                                if ui
                                    .add(egui::DragValue::new(&mut pa).speed(0.001).range(0.0..=0.15))
                                    .changed()
                                {
                                    self.user_tuning.pressure_advance = Some(pa);
                                    tune_changed = true;
                                }
                                ui.label("Max Vol. Speed:");
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut mvs)
                                            .speed(0.2)
                                            .range(1.0..=35.0)
                                            .suffix(" mm³/s"),
                                    )
                                    .changed()
                                {
                                    self.user_tuning.max_volumetric_speed_mm3s = Some(mvs);
                                    tune_changed = true;
                                }
                            });

                            let mut fmin = snap.filament_preset.fan_min_percent;
                            let mut fmax = snap.filament_preset.fan_max_percent;
                            let mut foh = snap.filament_preset.overhang_fan_percent;
                            let mut faux = snap.filament_preset.p1s_aux_fan_percent;
                            ui.horizontal(|ui| {
                                ui.label("Fan Min/Max %:");
                                if ui
                                    .add(egui::DragValue::new(&mut fmin).range(0..=100).suffix("%"))
                                    .changed()
                                {
                                    self.user_tuning.fan_min_percent = Some(fmin);
                                    tune_changed = true;
                                }
                                if ui
                                    .add(egui::DragValue::new(&mut fmax).range(0..=100).suffix("%"))
                                    .changed()
                                {
                                    self.user_tuning.fan_max_percent = Some(fmax);
                                    tune_changed = true;
                                }
                                ui.label("Overhang:");
                                if ui
                                    .add(egui::DragValue::new(&mut foh).range(0..=100).suffix("%"))
                                    .changed()
                                {
                                    self.user_tuning.overhang_fan_percent = Some(foh);
                                    tune_changed = true;
                                }
                                ui.label("P1S Aux:");
                                if ui
                                    .add(egui::DragValue::new(&mut faux).range(0..=100).suffix("%"))
                                    .changed()
                                {
                                    self.user_tuning.p1s_aux_fan_percent = Some(faux);
                                    tune_changed = true;
                                }
                            });

                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!(
                                    "Creality Dryer: {}-{}°C for {:.0}-{:.0}h (Target <= {}% RH)  •  {}",
                                    snap.request.brand_spec.drying_temp_c[0],
                                    snap.request.brand_spec.drying_temp_c[1],
                                    snap.request.brand_spec.drying_hours[0],
                                    snap.request.brand_spec.drying_hours[1],
                                    snap.dryer_plan.target_rh_percent,
                                    snap.filament_preset.enclosure_venting_advice
                                ))
                                .size(11.5)
                                .color(AMBER_ACCENT),
                            );

                            ui.add_space(10.0);
                            ui.separator();
                            ui.label(RichText::new("Standalone Filament Profile Export:").strong());
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Save Filament Profile As (.json)...")
                                                .strong()
                                                .color(Color32::WHITE),
                                        )
                                        .fill(BAMBU_GREEN),
                                    )
                                    .clicked()
                                {
                                    self.save_standalone_filament_interactive();
                                }
                                if ui.button("Export to Bambu Folder").clicked() {
                                    match export_filament_preset_to_destination(
                                        &snap,
                                        SlicerTarget::BambuStudio,
                                        Some(&dest),
                                    ) {
                                        Ok(p) => {
                                            self.status_banner = Some((
                                                true,
                                                format!("Exported Bambu Filament Profile -> {}", p.display()),
                                            ));
                                        }
                                        Err(e) => {
                                            self.status_banner =
                                                Some((false, format!("Export failed: {}", e)));
                                        }
                                    }
                                }
                                if ui.button("Export to Orca Folder").clicked() {
                                    match export_filament_preset_to_destination(
                                        &snap,
                                        SlicerTarget::OrcaSlicer,
                                        Some(&dest),
                                    ) {
                                        Ok(p) => {
                                            self.status_banner = Some((
                                                true,
                                                format!("Exported Orca Filament Profile -> {}", p.display()),
                                            ));
                                        }
                                        Err(e) => {
                                            self.status_banner =
                                                Some((false, format!("Export failed: {}", e)));
                                        }
                                    }
                                }
                            });
                        });

                    // RIGHT CARD: PRINT SETTINGS (PROCESS PROFILE)
                    egui::Frame::NONE
                        .fill(CARD_BG)
                        .stroke(Stroke::new(1.0_f32, Color32::from_gray(55)))
                        .corner_radius(CornerRadius::same(9))
                        .inner_margin(12.0)
                        .show(&mut cols[1], |ui| {
                            ui.label(
                                RichText::new("PRINT SETTINGS / PROCESS (Standalone + Included in .3MF)")
                                    .size(14.5)
                                    .strong()
                                    .color(BAMBU_GREEN),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "{}  •  Inherits '{}'",
                                    snap.process.preset_name, snap.process.inherits
                                ))
                                .size(11.5)
                                .color(Color32::from_gray(170)),
                            );
                            ui.separator();

                            let mut walls = snap.process.wall_loops;
                            let mut top_sh = snap.process.top_shell_layers;
                            let mut btm_sh = snap.process.bottom_shell_layers;
                            ui.horizontal(|ui| {
                                ui.label("Walls:");
                                if ui.add(egui::DragValue::new(&mut walls).range(1..=10)).changed() {
                                    self.user_tuning.wall_loops = Some(walls);
                                    tune_changed = true;
                                }
                                ui.label("Top Shells:");
                                if ui.add(egui::DragValue::new(&mut top_sh).range(2..=12)).changed() {
                                    self.user_tuning.top_shell_layers = Some(top_sh);
                                    tune_changed = true;
                                }
                                ui.label("Btm Shells:");
                                if ui.add(egui::DragValue::new(&mut btm_sh).range(2..=12)).changed() {
                                    self.user_tuning.bottom_shell_layers = Some(btm_sh);
                                    tune_changed = true;
                                }
                                ui.label("Top Pattern:");
                                let mut tpat = snap.process.top_surface_pattern.clone();
                                egui::ComboBox::from_id_salt("tune_top_pat")
                                    .selected_text(&tpat)
                                    .width(105.0)
                                    .show_ui(ui, |ui| {
                                        for pat in ["monotonic", "concentric", "monotonicline"] {
                                            if ui.selectable_value(&mut tpat, pat.to_string(), pat).changed() {
                                                self.user_tuning.top_surface_pattern = Some(tpat.clone());
                                                tune_changed = true;
                                            }
                                        }
                                    });
                            });

                            let mut inf_pct = snap.process.sparse_infill_density_percent;
                            let mut inf_pat = snap.process.sparse_infill_pattern.clone();
                            let mut brim = snap.process.brim_type.clone();
                            ui.horizontal(|ui| {
                                ui.label("Sparse Infill:");
                                if ui
                                    .add(egui::DragValue::new(&mut inf_pct).range(0..=100).suffix("%"))
                                    .changed()
                                {
                                    self.user_tuning.sparse_infill_density_percent = Some(inf_pct);
                                    tune_changed = true;
                                }
                                egui::ComboBox::from_id_salt("tune_inf_pat")
                                    .selected_text(&inf_pat)
                                    .width(105.0)
                                    .show_ui(ui, |ui| {
                                        for pat in ["gyroid", "grid", "rectilinear", "cubic", "lightning"] {
                                            if ui
                                                .selectable_value(&mut inf_pat, pat.to_string(), pat)
                                                .changed()
                                            {
                                                self.user_tuning.sparse_infill_pattern =
                                                    Some(inf_pat.clone());
                                                tune_changed = true;
                                            }
                                        }
                                    });
                                ui.label("Model Brim:");
                                egui::ComboBox::from_id_salt("tune_brim")
                                    .selected_text(&brim)
                                    .width(95.0)
                                    .show_ui(ui, |ui| {
                                        for b in ["no_brim", "outer_only", "ear", "auto"] {
                                            if ui.selectable_value(&mut brim, b.to_string(), b).changed() {
                                                self.user_tuning.brim_type = Some(brim.clone());
                                                tune_changed = true;
                                            }
                                        }
                                    });
                            });

                            let mut s_out = snap.process.outer_wall_speed_mms;
                            let mut s_in = snap.process.inner_wall_speed_mms;
                            let mut s_top = snap.process.top_surface_speed_mms;
                            let mut s_brg = snap.process.bridge_speed_mms;
                            ui.horizontal(|ui| {
                                ui.label("Speeds (Out/In/Top/Bridge):");
                                if ui.add(egui::DragValue::new(&mut s_out).range(15..=350)).changed() {
                                    self.user_tuning.outer_wall_speed_mms = Some(s_out);
                                    tune_changed = true;
                                }
                                if ui.add(egui::DragValue::new(&mut s_in).range(20..=400)).changed() {
                                    self.user_tuning.inner_wall_speed_mms = Some(s_in);
                                    tune_changed = true;
                                }
                                if ui.add(egui::DragValue::new(&mut s_top).range(20..=250)).changed() {
                                    self.user_tuning.top_surface_speed_mms = Some(s_top);
                                    tune_changed = true;
                                }
                                if ui.add(egui::DragValue::new(&mut s_brg).range(10..=120)).changed() {
                                    self.user_tuning.bridge_speed_mms = Some(s_brg);
                                    tune_changed = true;
                                }
                            });

                            let mut sup_on = snap.process.enable_support;
                            let mut sup_style = snap.process.support_style.clone();
                            let mut sup_z = snap.process.support_top_z_distance_mm;
                            ui.horizontal(|ui| {
                                if ui.checkbox(&mut sup_on, "Supports").changed() {
                                    self.user_tuning.enable_support = Some(sup_on);
                                    tune_changed = true;
                                }
                                ui.label("Style:");
                                egui::ComboBox::from_id_salt("tune_sup_style")
                                    .selected_text(&sup_style)
                                    .width(105.0)
                                    .show_ui(ui, |ui| {
                                        for st in ["tree_slim", "tree_organic", "tree_hybrid", "default"] {
                                            if ui
                                                .selectable_value(&mut sup_style, st.to_string(), st)
                                                .changed()
                                            {
                                                self.user_tuning.support_style = Some(sup_style.clone());
                                                tune_changed = true;
                                            }
                                        }
                                    });
                                ui.label("Top Z Gap:");
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut sup_z)
                                            .speed(0.01)
                                            .range(0.0..=0.45)
                                            .suffix(" mm"),
                                    )
                                    .changed()
                                {
                                    self.user_tuning.support_top_z_distance_mm = Some(sup_z);
                                    tune_changed = true;
                                }
                            });

                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!(
                                    "Snap-Off Interface: {}x {} @ {:.2}mm spacing, XY clearance {:.2}mm, Thick Bridges {}",
                                    snap.process.support_interface_top_layers,
                                    snap.process.support_interface_pattern,
                                    snap.process.support_interface_spacing_mm,
                                    snap.process.support_object_xy_distance_mm,
                                    if snap.process.thick_bridges { "ON" } else { "OFF" }
                                ))
                                .size(11.5)
                                .color(Color32::from_gray(185)),
                            );

                            ui.add_space(10.0);
                            ui.separator();
                            ui.label(RichText::new("Standalone Print Settings Export:").strong());
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Save Print Settings As (.json)...")
                                                .strong()
                                                .color(Color32::WHITE),
                                        )
                                        .fill(BAMBU_GREEN),
                                    )
                                    .clicked()
                                {
                                    self.save_standalone_process_interactive();
                                }
                                if ui.button("Export to Bambu Folder").clicked() {
                                    match export_process_preset_to_destination(
                                        &snap,
                                        SlicerTarget::BambuStudio,
                                        Some(&dest),
                                    ) {
                                        Ok(p) => {
                                            self.status_banner = Some((
                                                true,
                                                format!("Exported Bambu Print Settings -> {}", p.display()),
                                            ));
                                        }
                                        Err(e) => {
                                            self.status_banner =
                                                Some((false, format!("Export failed: {}", e)));
                                        }
                                    }
                                }
                                if ui.button("Export to Orca Folder").clicked() {
                                    match export_process_preset_to_destination(
                                        &snap,
                                        SlicerTarget::OrcaSlicer,
                                        Some(&dest),
                                    ) {
                                        Ok(p) => {
                                            self.status_banner = Some((
                                                true,
                                                format!("Exported Orca Print Settings -> {}", p.display()),
                                            ));
                                        }
                                        Err(e) => {
                                            self.status_banner =
                                                Some((false, format!("Export failed: {}", e)));
                                        }
                                    }
                                }
                            });
                        });
                });

                if tune_changed {
                    self.recompute_all();
                }

                ui.add_space(10.0);

                // Combined Export + Engineering Rationales Card
                egui::Frame::NONE
                    .fill(CARD_BG)
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new("Batch Export Both Profiles (Filament + Print Settings):")
                                    .strong()
                                    .color(Color32::WHITE),
                            );
                            if ui.button("Export Both to Bambu Studio Destination").clicked() {
                                match export_presets_to_slicer(
                                    &snap,
                                    SlicerTarget::BambuStudio,
                                    Some(&dest),
                                ) {
                                    Ok(res) => {
                                        self.status_banner = Some((
                                            true,
                                            format!(
                                                "Exported Bambu Filament + Print Settings -> {:?}",
                                                res.process_json_paths
                                            ),
                                        ));
                                    }
                                    Err(e) => {
                                        self.status_banner =
                                            Some((false, format!("Export failed: {}", e)));
                                    }
                                }
                            }
                            if ui.button("Export Both to OrcaSlicer Destination").clicked() {
                                match export_presets_to_slicer(
                                    &snap,
                                    SlicerTarget::OrcaSlicer,
                                    Some(&dest),
                                ) {
                                    Ok(res) => {
                                        self.status_banner = Some((
                                            true,
                                            format!(
                                                "Exported OrcaSlicer Filament + Print Settings -> {:?}",
                                                res.process_json_paths
                                            ),
                                        ));
                                    }
                                    Err(e) => {
                                        self.status_banner =
                                            Some((false, format!("Export failed: {}", e)));
                                    }
                                }
                            }
                        });

                        if let Some(ref ams_if) = snap.process.ams_dissimilar_interface {
                            ui.add_space(6.0);
                            egui::Frame::NONE
                                .fill(BAMBU_GREEN_DARK)
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(8.0)
                                .show(ui, |ui| {
                                    ui.label(RichText::new(&ams_if.summary).size(12.0).color(Color32::WHITE));
                                });
                        }

                        ui.add_space(8.0);
                        ui.collapsing("Why These Settings Were Synthesized (Engineering Rationales)", |ui| {
                            for r in &snap.rationales {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(format!("[{}] {} = {}:", r.category, r.setting, r.value))
                                            .strong()
                                            .size(12.0)
                                            .color(Color32::from_gray(225)),
                                    );
                                    ui.label(
                                        RichText::new(&r.why)
                                            .size(12.0)
                                            .color(Color32::from_gray(175)),
                                    );
                                });
                            }
                        });
                    });
            });
    }

    // =========================================================================
    // WORKSPACE 3: CALIBRATION SUITE (Dedicated Separate Top-Level Tab!)
    // =========================================================================
    fn draw_calibration_suite_workspace(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("calibration_scroll")
            .show(ui, |ui| {
                // Header selector for target brand & nozzle being calibrated
                let mut changed = false;
                egui::Frame::NONE
                    .fill(CARD_BG)
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new("DEDICATED P1S CALIBRATION SUITE")
                                    .size(15.0)
                                    .strong()
                                    .color(BAMBU_GREEN),
                            );
                            ui.separator();
                            ui.label("Calibrating Spool:");
                            let b_lbl = self.request.brand_spec.display_name();
                            egui::ComboBox::from_id_salt("cal_brand_pick")
                                .selected_text(&b_lbl)
                                .width(240.0)
                                .show_ui(ui, |ui| {
                                    for b in &self.brand_catalog {
                                        if ui
                                            .selectable_label(
                                                self.request.brand_spec.id == b.id,
                                                b.display_name(),
                                            )
                                            .clicked()
                                        {
                                            self.request.brand_spec = b.clone();
                                            changed = true;
                                        }
                                    }
                                });
                            ui.label("Nozzle:");
                            egui::ComboBox::from_id_salt("cal_nozzle_pick")
                                .selected_text(self.request.nozzle.label())
                                .width(210.0)
                                .show_ui(ui, |ui| {
                                    for n in P1sNozzle::ALL {
                                        if ui
                                            .selectable_value(
                                                &mut self.request.nozzle,
                                                n,
                                                n.label(),
                                            )
                                            .changed()
                                        {
                                            changed = true;
                                        }
                                    }
                                });
                            ui.label(
                                RichText::new(format!(
                                    "Recorded Data Points: {}",
                                    self.request.brand_spec.calibration_data_points
                                ))
                                .strong()
                                .color(AMBER_ACCENT),
                            );
                        });
                    });

                if changed {
                    self.recompute_all();
                }

                ui.add_space(10.0);

                ui.columns(2, |cols| {
                    // LEFT COLUMN: High-Yield .3MF Coupon Generator & Non-Confounding Sequence
                    egui::Frame::NONE
                        .fill(CARD_BG)
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(12.0)
                        .show(&mut cols[0], |ui| {
                            ui.label(
                                RichText::new("Step 1 — Generate High-Yield Calibration .3MF")
                                    .strong()
                                    .size(14.5)
                                    .color(BAMBU_GREEN),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "Generates minimal-filament .3MF plates (with embedded {} Print & Filament Profiles) without replacing your loaded model in Tab 1:",
                                    self.request.brand_spec.display_name()
                                ))
                                .size(12.0)
                                .color(Color32::from_gray(175)),
                            );
                            ui.add_space(6.0);

                            egui::ComboBox::from_id_salt("coupon_kind_combo")
                                .selected_text(self.selected_coupon_kind.label())
                                .width((ui.available_width() - 12.0).max(240.0))
                                .show_ui(ui, |ui| {
                                    for k in CalibrationCouponKind::ALL {
                                        ui.selectable_value(
                                            &mut self.selected_coupon_kind,
                                            k,
                                            k.label(),
                                        );
                                    }
                                });

                            ui.add_space(8.0);
                            if ui
                                .add_sized(
                                    [ui.available_width(), 32.0],
                                    egui::Button::new(
                                        RichText::new(
                                            "Generate Calibration .3MF (Includes Embedded Profiles)",
                                        )
                                        .strong()
                                        .color(Color32::WHITE),
                                    )
                                    .fill(BAMBU_GREEN),
                                )
                                .clicked()
                            {
                                match generate_calibration_coupon_3mf(
                                    self.selected_coupon_kind,
                                    &self.request,
                                    Some(&self.workspace.destination_dir),
                                ) {
                                    Ok(gen_info) => {
                                        self.status_banner = Some((
                                            true,
                                            format!(
                                                "Generated {} (~{:.1}g, ~{:.0} min) -> {}",
                                                gen_info.kind.label(),
                                                gen_info.estimated_grams,
                                                gen_info.estimated_minutes,
                                                gen_info.output_3mf_path.display()
                                            ),
                                        ));
                                        self.last_generated_coupon = Some(gen_info);
                                    }
                                    Err(e) => {
                                        self.status_banner = Some((
                                            false,
                                            format!("Coupon generation failed: {}", e),
                                        ));
                                    }
                                }
                            }

                            if let Some(ref gen_c) = self.last_generated_coupon.clone() {
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    if ui.button("Open Coupon in Bambu Studio").clicked() {
                                        let _ = launch_in_slicer(
                                            SlicerTarget::BambuStudio,
                                            &gen_c.output_3mf_path,
                                        );
                                    }
                                    if ui.button("Open Coupon in OrcaSlicer").clicked() {
                                        let _ = launch_in_slicer(
                                            SlicerTarget::OrcaSlicer,
                                            &gen_c.output_3mf_path,
                                        );
                                    }
                                });
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(format!(
                                        "Saved: {} (~{:.1} g, ~{:.0} min)",
                                        gen_c.output_3mf_path.display(),
                                        gen_c.estimated_grams,
                                        gen_c.estimated_minutes
                                    ))
                                    .strong()
                                    .size(12.0),
                                );
                                for tip in &gen_c.inspection_guide {
                                    ui.label(
                                        RichText::new(format!("  • {}", tip))
                                            .size(11.5)
                                            .color(Color32::from_gray(190)),
                                    );
                                }
                            }

                            ui.add_space(10.0);
                            ui.separator();
                            ui.label(
                                RichText::new("5-Step Non-Confounding Brand Dial-In Order")
                                    .strong()
                                    .color(AMBER_ACCENT),
                            );
                            for step in
                                recommended_brand_calibration_sequence(&self.request.brand_spec)
                            {
                                ui.label(
                                    RichText::new(format!("• {}", step))
                                        .size(11.5)
                                        .color(Color32::from_gray(185)),
                                );
                            }
                        });

                    // RIGHT COLUMN: Record Real-World Data Point & Closed-Loop Updater
                    egui::Frame::NONE
                        .fill(CARD_BG)
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(12.0)
                        .show(&mut cols[1], |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "Step 2 — Record Empirical Test Data ('{}')",
                                    self.request.brand_spec.display_name()
                                ))
                                .strong()
                                .size(14.5)
                                .color(AMBER_ACCENT),
                            );
                            ui.label(
                                RichText::new(
                                    "Feed physical observations back into the engine to permanently refine Flow, PA, Nozzle Temp, Min Fan, MVS, and Support Z-Gap:",
                                )
                                .size(12.0)
                                .color(Color32::from_gray(175)),
                            );
                            ui.add_space(6.0);

                            let combo_w = (ui.available_width() - 20.0).max(240.0);
                            ui.label("1. Top-Surface Line Fusion & Wide-Center Flatness:");
                            egui::ComboBox::from_id_salt("obs_top_combo")
                                .selected_text(self.cal_obs.top_surface.label())
                                .width(combo_w)
                                .show_ui(ui, |ui| {
                                    for o in TopSurfaceObservation::ALL {
                                        ui.selectable_value(&mut self.cal_obs.top_surface, o, o.label());
                                    }
                                });

                            ui.add_space(4.0);
                            ui.label("2. 90° Corner Sharpness & Turnarounds (Pressure Advance):");
                            egui::ComboBox::from_id_salt("obs_pa_combo")
                                .selected_text(self.cal_obs.corner_pa.label())
                                .width(combo_w)
                                .show_ui(ui, |ui| {
                                    for o in CornerPaObservation::ALL {
                                        ui.selectable_value(&mut self.cal_obs.corner_pa, o, o.label());
                                    }
                                });

                            ui.add_space(4.0);
                            ui.label("3. Clean-Snap Support Deck Release & Underside Lines:");
                            egui::ComboBox::from_id_salt("obs_sup_combo")
                                .selected_text(self.cal_obs.support_snap.label())
                                .width(combo_w)
                                .show_ui(ui, |ui| {
                                    for o in SupportSnapObservation::ALL {
                                        ui.selectable_value(&mut self.cal_obs.support_snap, o, o.label());
                                    }
                                });

                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.label("Measured MVS (mm³/s):");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.cal_mvs_input)
                                        .desired_width(55.0),
                                );
                                ui.label("OR Matte Speed (mm/s):");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.cal_matte_speed_input)
                                        .desired_width(55.0),
                                );
                            });
                            ui.horizontal_wrapped(|ui| {
                                ui.label("20mm Caliper X:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.cal_20x_input)
                                        .desired_width(55.0),
                                );
                                ui.label("Y:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.cal_20y_input)
                                        .desired_width(55.0),
                                );
                                ui.checkbox(
                                    &mut self.cal_obs.stringing_or_blobs_after_drying,
                                    "Stringing/blobs despite dried spool",
                                );
                            });

                            ui.add_space(8.0);
                            if ui
                                .add_sized(
                                    [ui.available_width(), 32.0],
                                    egui::Button::new(
                                        RichText::new("Record Data Point & Update Brand Parameters")
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(BAMBU_GREEN),
                                )
                                .clicked()
                            {
                                self.cal_obs.nozzle_diameter_mm = self.request.nozzle.diameter_mm();
                                self.cal_obs.layer_height_mm =
                                    self.active_tuning_report().process.layer_height_mm;
                                self.cal_obs.measured_max_volumetric_mm3s =
                                    self.cal_mvs_input.trim().parse::<f32>().ok();
                                self.cal_obs.measured_matte_onset_speed_mms =
                                    self.cal_matte_speed_input.trim().parse::<f32>().ok();
                                self.cal_obs.measured_20mm_x =
                                    self.cal_20x_input.trim().parse::<f32>().ok();
                                self.cal_obs.measured_20mm_y =
                                    self.cal_20y_input.trim().parse::<f32>().ok();

                                match record_and_apply_calibration_point(
                                    &self.request.brand_spec,
                                    &self.cal_obs,
                                    Some(&self.workspace.destination_dir),
                                ) {
                                    Ok(res) => {
                                        self.request.brand_spec = res.updated_brand;
                                        self.brand_catalog = load_full_brand_catalog_in(Some(
                                            &self.workspace.destination_dir,
                                        ));
                                        self.last_cal_adjustments = res.adjustments;
                                        self.recompute_all();
                                        self.status_banner = Some((
                                            true,
                                            format!(
                                                "Updated '{}' (Sample #{}) -> {}",
                                                self.request.brand_spec.display_name(),
                                                self.request.brand_spec.calibration_data_points,
                                                res.saved_log_path.display()
                                            ),
                                        ));
                                    }
                                    Err(e) => {
                                        self.status_banner = Some((
                                            false,
                                            format!("Failed saving calibration data: {}", e),
                                        ));
                                    }
                                }
                            }

                            if !self.last_cal_adjustments.is_empty() {
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new("Applied Closed-Loop Parameter Updates:")
                                        .strong()
                                        .color(BAMBU_GREEN),
                                );
                                for adj in &self.last_cal_adjustments {
                                    ui.label(format!("  • {}", adj));
                                }
                            }
                        });
                });
            });
    }

    // =========================================================================
    // WORKSPACE 4: CAMERA & DIAGNOSTICS (Still Camera, Defects & Slicer Plugin)
    // =========================================================================
    fn draw_camera_and_diagnostics_workspace(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut self.diag_subtab,
                DiagnosticsSubTab::CameraCheck,
                "Occasional P1S Camera Still Check",
            );
            ui.selectable_value(
                &mut self.diag_subtab,
                DiagnosticsSubTab::DefectTroubleshooter,
                "Interactive Defect Troubleshooter",
            );
            ui.selectable_value(
                &mut self.diag_subtab,
                DiagnosticsSubTab::HardwareAndSlicerPlugin,
                "Hardware Protocol, G-Code Guard & Orca Plugin",
            );
        });
        ui.separator();

        egui::ScrollArea::vertical()
            .id_salt("diag_scroll")
            .show(ui, |ui| match self.diag_subtab {
                DiagnosticsSubTab::CameraCheck => self.draw_camera_subtab(ui),
                DiagnosticsSubTab::DefectTroubleshooter => self.draw_troubleshooter_subtab(ui),
                DiagnosticsSubTab::HardwareAndSlicerPlugin => self.draw_hardware_plugin_subtab(ui),
            });
    }

    fn draw_camera_subtab(&mut self, ui: &mut egui::Ui) {
        egui::Frame::NONE
            .fill(CARD_BG)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Occasional Still-Only P1S Chamber Camera Structure Evaluator")
                        .strong()
                        .size(14.5)
                        .color(BAMBU_GREEN),
                );
                ui.label(
                    RichText::new(
                        "Connects to P1S LAN port 6000 TLS for ~100 ms, grabs ONE JPEG still, evaluates critical structures in a 57 KB luma buffer, and closes the socket immediately (zero continuous video).",
                    )
                    .size(12.0)
                    .color(Color32::from_gray(175)),
                );
                ui.add_space(8.0);

                ui.horizontal_wrapped(|ui| {
                    ui.label("P1S LAN IP:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.workspace.p1s_lan_ip)
                            .hint_text("192.168.1.120")
                            .desired_width(130.0),
                    );
                    ui.label("LAN Access Code (8 chars):");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.workspace.p1s_access_code)
                            .password(true)
                            .desired_width(95.0),
                    );
                    ui.label("Print Progress %:");
                    ui.add(egui::DragValue::new(&mut self.camera_progress_pct).range(1..=100));
                });

                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Capture 1 P1S Still Now")
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(BAMBU_GREEN),
                        )
                        .clicked()
                    {
                        self.trigger_single_p1s_camera_still();
                    }

                    if ui
                        .button("Evaluate Saved Still Photo (.JPG / .PNG)...")
                        .clicked()
                        && let Some(img_path) = rfd::FileDialog::new()
                            .add_filter(
                                "Still Images (.jpg, .jpeg, .png)",
                                &["jpg", "jpeg", "png"],
                            )
                            .pick_file()
                    {
                        let analysis = self
                            .model_report
                            .as_ref()
                            .map(|r| &r.best_orientation.analysis);
                        match evaluate_still_image_file(
                            &img_path,
                            analysis,
                            &self.request.brand_spec,
                            Some(self.camera_progress_pct),
                        ) {
                            Ok(eval) => {
                                self.status_banner = Some((
                                    true,
                                    format!("Evaluated still photo {}", img_path.display()),
                                ));
                                self.last_camera_eval = Some(eval);
                            }
                            Err(e) => {
                                self.status_banner = Some((
                                    false,
                                    format!("Still photo evaluation failed: {}", e),
                                ));
                            }
                        }
                    }

                    ui.checkbox(
                        &mut self.save_camera_stills,
                        "Save still .jpg in Destination Folder",
                    );
                });

                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .checkbox(
                            &mut self.occasional_timer_enabled,
                            "Enable Occasional Milestone Still Timer (0% CPU sleep — every",
                        )
                        .changed()
                    {
                        self.next_occasional_still_at = None;
                    }
                    ui.add(
                        egui::DragValue::new(&mut self.workspace.occasional_still_interval_minutes)
                            .range(5..=60),
                    );
                    ui.label("minutes)");
                });
            });

        if let Some(ref eval) = self.last_camera_eval.clone() {
            ui.add_space(10.0);
            egui::Frame::NONE
                .fill(CARD_BG)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(12.0)
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(format!(
                            "Structure Evaluation Results — {} ({}×{}, Mean Brightness {:.0}/255)",
                            eval.source_description,
                            eval.frame_dimensions[0],
                            eval.frame_dimensions[1],
                            eval.mean_luma
                        ))
                        .strong()
                        .color(BAMBU_GREEN),
                    );
                    ui.separator();

                    for s in &eval.inspected_structures {
                        let col = if s.healthy { BAMBU_GREEN } else { OVERHANG_RED };
                        ui.label(
                            RichText::new(format!(
                                "[{}] {:.0}/100 — {}",
                                if s.healthy { "HEALTHY" } else { "DEFECT WATCH" },
                                s.health_score,
                                s.label
                            ))
                            .strong()
                            .color(col),
                        );
                        ui.label(
                            RichText::new(format!("    {}", s.metric_detail))
                                .size(12.0)
                                .color(Color32::from_gray(180)),
                        );
                    }

                    ui.add_space(6.0);
                    ui.label(RichText::new("Profile Suggestions:").strong());
                    for sug in &eval.suggestions {
                        ui.label(format!("  • {}", sug));
                    }

                    if let Some(sym) = eval.suggested_remediation {
                        ui.add_space(6.0);
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(format!(
                                        "Apply '{}' Fix to Active Tuning",
                                        sym.title()
                                    ))
                                    .strong()
                                    .color(Color32::WHITE),
                                )
                                .fill(OVERHANG_RED),
                            )
                            .clicked()
                        {
                            self.apply_symptom_to_user_tuning(sym);
                        }
                    }
                });
        }
    }

    fn apply_symptom_to_user_tuning(&mut self, sym: DefectSymptom) {
        let mut base = self.active_tuning_report().clone();
        apply_defect_remediation(&mut base, sym);
        self.user_tuning.nozzle_temp_initial_c = Some(base.filament_preset.nozzle_temp_initial_c);
        self.user_tuning.nozzle_temp_c = Some(base.filament_preset.nozzle_temp_c);
        self.user_tuning.bed_temp_initial_c = Some(base.filament_preset.bed_temp_initial_c);
        self.user_tuning.flow_ratio = Some(base.filament_preset.flow_ratio);
        self.user_tuning.fan_min_percent = Some(base.filament_preset.fan_min_percent);
        self.user_tuning.overhang_fan_percent = Some(base.filament_preset.overhang_fan_percent);
        self.user_tuning.p1s_aux_fan_percent = Some(base.filament_preset.p1s_aux_fan_percent);
        self.user_tuning.top_shell_layers = Some(base.process.top_shell_layers);
        self.user_tuning.sparse_infill_density_percent =
            Some(base.process.sparse_infill_density_percent);
        self.user_tuning.sparse_infill_pattern = Some(base.process.sparse_infill_pattern);
        self.user_tuning.top_surface_pattern = Some(base.process.top_surface_pattern);
        self.user_tuning.top_surface_speed_mms = Some(base.process.top_surface_speed_mms);
        self.user_tuning.bridge_speed_mms = Some(base.process.bridge_speed_mms);
        self.user_tuning.support_top_z_distance_mm = Some(base.process.support_top_z_distance_mm);
        self.recompute_all();
        self.status_banner = Some((
            true,
            format!(
                "Applied '{}' remediation into active Tuning & .3MF profiles!",
                sym.title()
            ),
        ));
    }

    fn draw_troubleshooter_subtab(&mut self, ui: &mut egui::Ui) {
        let brand = self.request.brand_spec.clone();
        let mut clicked: Option<DefectSymptom> = None;

        for sym in DefectSymptom::ALL {
            let diag = diagnose_defect(sym, &brand);
            egui::Frame::NONE
                .fill(CARD_BG)
                .corner_radius(CornerRadius::same(7))
                .inner_margin(10.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&diag.title).strong().color(AMBER_ACCENT));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Apply Fix to Active Tuning").clicked() {
                                clicked = Some(sym);
                            }
                        });
                    });
                    ui.label(
                        RichText::new(format!("Root Cause: {}", diag.root_cause))
                            .size(12.0)
                            .color(Color32::from_gray(190)),
                    );
                    for fix in &diag.step_by_step_fixes {
                        ui.label(format!("  • {}", fix));
                    }
                    ui.label(
                        RichText::new(format!("Fast Verification: {}", diag.verification_test))
                            .size(11.5)
                            .color(BAMBU_GREEN),
                    );
                });
            ui.add_space(6.0);
        }

        if let Some(sym) = clicked {
            self.apply_symptom_to_user_tuning(sym);
        }
    }

    fn draw_hardware_plugin_subtab(&mut self, ui: &mut egui::Ui) {
        let dest = self.workspace.destination_dir.clone();
        let bambu = discover_slicer_in(SlicerTarget::BambuStudio, Some(&dest));
        let orca = discover_slicer_in(SlicerTarget::OrcaSlicer, Some(&dest));
        let rep = self.active_tuning_report().clone();

        egui::Frame::NONE
            .fill(CARD_BG)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.label(
                    RichText::new("P1S + AMS + Creality Dryer Protocol")
                        .strong()
                        .color(AMBER_ACCENT),
                );
                for note in &rep.dryer_plan.instructions {
                    ui.label(format!("• {}", note));
                }
            });

        ui.add_space(10.0);

        egui::Frame::NONE
            .fill(CARD_BG)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Destination Folder, Native OrcaSlicer Plugin & G-Code Guard")
                        .strong()
                        .color(BAMBU_GREEN),
                );
                ui.label(format!("Active Destination Root:   {}", dest.display()));
                ui.label(format!("Bambu Presets Subfolder:   {}", bambu.data_dir.display()));
                ui.label(format!("OrcaSlicer Presets Folder: {}", orca.data_dir.display()));
                ui.add_space(6.0);

                ui.horizontal_wrapped(|ui| {
                    if ui.button("Export Native OrcaSlicer Plugin to Destination").clicked() {
                        match install_orca_plugin_to(None, Some(&dest)) {
                            Ok(p) => {
                                self.status_banner = Some((
                                    true,
                                    format!("Exported native OrcaSlicer plugin -> {}", p.display()),
                                ));
                            }
                            Err(e) => {
                                self.status_banner =
                                    Some((false, format!("Plugin export failed: {}", e)));
                            }
                        }
                    }
                    if ui.button("Export OrcaSlicer Plugin to Custom Folder...").clicked()
                        && let Some(picked) = rfd::FileDialog::new().pick_folder()
                    {
                        match install_orca_plugin_to(Some(&picked), Some(&dest)) {
                            Ok(p) => {
                                self.status_banner = Some((
                                    true,
                                    format!("Exported native OrcaSlicer plugin -> {}", p.display()),
                                ));
                            }
                            Err(e) => {
                                self.status_banner =
                                    Some((false, format!("Plugin export failed: {}", e)));
                            }
                        }
                    }
                });

                ui.add_space(8.0);
                let exe_str = std::env::current_exe()
                    .map(|p| format!("\"{}\" post-process", p.display()))
                    .unwrap_or_else(|_| "\"printing-assistant.exe\" post-process".into());
                ui.label("Bambu Studio & OrcaSlicer Post-Processing Script Hook:");
                ui.horizontal(|ui| {
                    ui.code(&exe_str);
                    if ui.button("Copy Hook").clicked() {
                        ui.ctx().copy_text(exe_str);
                        self.status_banner = Some((
                            true,
                            "Copied G-code Post-Processing Hook to clipboard.".into(),
                        ));
                    }
                });
            });
    }
}

fn metric_tile(ui: &mut egui::Ui, label: &str, value: &str, val_color: Color32) {
    egui::Frame::NONE
        .fill(Color32::from_rgb(24, 27, 34))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(7.0)
        .show(ui, |ui| {
            ui.label(RichText::new(label).size(11.0).color(Color32::from_gray(165)));
            ui.label(RichText::new(value).size(13.0).strong().color(val_color));
        });
}

fn configure_dark_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = PANEL_BG;
    visuals.panel_fill = Color32::from_rgb(26, 29, 35);
    visuals.selection.bg_fill = Color32::from_rgb(0, 130, 52);
    ctx.set_visuals(visuals);
}

/// Hardware-mesh (`egui::Mesh`) Bambu Lab P1S 256×256 build plate renderer.
/// Uses raw GPU indexed triangles (`EguiMesh`) instead of `Shape::convex_polygon`, completely eliminating
/// 2D path miter-feathering starburst spikes on curved fillets, thin walls, and multi-part `.3mf` plates.
#[allow(clippy::too_many_arguments)]
fn draw_3d_p1s_preview(
    painter: egui::Painter,
    rect: Rect,
    project: &LoadedProject,
    active_rotation: Option<Mat3>,
    yaw: f32,
    pitch: f32,
    zoom: f32,
    pan: Vec2,
    highlight_overhangs: bool,
) {
    painter.rect_filled(rect, CornerRadius::same(6), Color32::from_rgb(17, 19, 23));

    // Build plate-relative world vertices (`[-128..128, -128..128, 0..256]`) accurately for both:
    // - Multi-part `.3mf` plates (preserving plate arrangement or rotating each part in place on Z=0)
    // - Single-part models
    let mut world_tris: Vec<([Vec3; 3], Vec3)> = Vec::new();
    let mut max_z = 20.0_f32;

    if project.parts.len() > 1 {
        // Compute combined plate center in case imported coordinates are not centered around (128, 128)
        let full_bb = project.mesh.aabb();
        let looks_like_p1s_plate_coords = full_bb.min.x >= -15.0
            && full_bb.max.x <= P1S_BED_X + 15.0
            && full_bb.min.y >= -15.0
            && full_bb.max.y <= P1S_BED_Y + 15.0;
        let plate_origin_x = if looks_like_p1s_plate_coords {
            P1S_BED_X * 0.5
        } else {
            full_bb.center().x
        };
        let plate_origin_y = if looks_like_p1s_plate_coords {
            P1S_BED_Y * 0.5
        } else {
            full_bb.center().y
        };
        let global_z_shift = if active_rotation.is_none() {
            -full_bb.min.z
        } else {
            0.0
        };

        let total_tris: usize = project.parts.iter().map(|p| p.mesh.triangles.len()).sum();
        let stride = (total_tris / 18_000).max(1);

        for part in &project.parts {
            let p_bb = part.mesh.aabb();
            let pc = p_bb.center();
            let rot = active_rotation.unwrap_or(Mat3::IDENTITY);

            // If rotating a multi-part plate, rotate each part around its own XY center and drop onto Z=0
            let mut r_min_x = f32::INFINITY;
            let mut r_max_x = f32::NEG_INFINITY;
            let mut r_min_y = f32::INFINITY;
            let mut r_max_y = f32::NEG_INFINITY;
            let mut r_min_z = f32::INFINITY;

            let rotated: Vec<Vec3> = part
                .mesh
                .vertices
                .iter()
                .map(|&v| {
                    let p = rot.transform(Vec3::from_array(v));
                    r_min_x = r_min_x.min(p.x);
                    r_max_x = r_max_x.max(p.x);
                    r_min_y = r_min_y.min(p.y);
                    r_max_y = r_max_y.max(p.y);
                    r_min_z = r_min_z.min(p.z);
                    p
                })
                .collect();

            if rotated.is_empty() || !r_min_z.is_finite() {
                continue;
            }

            let shift = if active_rotation.is_some() {
                Vec3::new(
                    (pc.x - plate_origin_x) - 0.5 * (r_min_x + r_max_x),
                    (pc.y - plate_origin_y) - 0.5 * (r_min_y + r_max_y),
                    -r_min_z,
                )
            } else {
                Vec3::new(-plate_origin_x, -plate_origin_y, global_z_shift)
            };

            for tri in part.mesh.triangles.iter().step_by(stride) {
                let Some(&rv0) = rotated.get(tri[0] as usize) else {
                    continue;
                };
                let Some(&rv1) = rotated.get(tri[1] as usize) else {
                    continue;
                };
                let Some(&rv2) = rotated.get(tri[2] as usize) else {
                    continue;
                };
                let v0 = rv0.add(shift);
                let v1 = rv1.add(shift);
                let v2 = rv2.add(shift);
                let cross = v1.sub(v0).cross(v2.sub(v0));
                let len = cross.length();
                if len < 1e-7 || !len.is_finite() {
                    continue;
                }
                max_z = max_z.max(v0.z).max(v1.z).max(v2.z);
                world_tris.push(([v0, v1, v2], cross.scale(1.0 / len)));
            }
        }
    } else {
        let mesh = &project.mesh;
        let rot = active_rotation.unwrap_or(Mat3::IDENTITY);
        let mut min_v = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
        let mut max_v = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        let rotated: Vec<Vec3> = mesh
            .vertices
            .iter()
            .map(|&v| {
                let p = rot.transform(Vec3::from_array(v));
                min_v.x = min_v.x.min(p.x);
                min_v.y = min_v.y.min(p.y);
                min_v.z = min_v.z.min(p.z);
                max_v.x = max_v.x.max(p.x);
                max_v.y = max_v.y.max(p.y);
                max_v.z = max_v.z.max(p.z);
                p
            })
            .collect();

        if !rotated.is_empty() && min_v.z.is_finite() {
            let shift = Vec3::new(
                -0.5 * (min_v.x + max_v.x),
                -0.5 * (min_v.y + max_v.y),
                -min_v.z,
            );
            max_z = (max_v.z - min_v.z).max(15.0);
            let stride = (mesh.triangles.len() / 18_000).max(1);
            for tri in mesh.triangles.iter().step_by(stride) {
                let Some(&rv0) = rotated.get(tri[0] as usize) else {
                    continue;
                };
                let Some(&rv1) = rotated.get(tri[1] as usize) else {
                    continue;
                };
                let Some(&rv2) = rotated.get(tri[2] as usize) else {
                    continue;
                };
                let v0 = rv0.add(shift);
                let v1 = rv1.add(shift);
                let v2 = rv2.add(shift);
                let cross = v1.sub(v0).cross(v2.sub(v0));
                let len = cross.length();
                if len < 1e-7 || !len.is_finite() {
                    continue;
                }
                world_tris.push(([v0, v1, v2], cross.scale(1.0 / len)));
            }
        }
    }

    // Orthonormal right-handed Bambu Studio camera basis:
    // +X = Right, +Y = Rear of P1S chamber, +Z = Up off build plate!
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let right_axis = Vec3::new(cy, sy, 0.0);
    let up_axis = Vec3::new(-sy * sp, cy * sp, cp);
    // Forward ray from camera into scene (larger `depth` = farther from viewer -> drawn FIRST)
    let forward_axis = Vec3::new(-sy * cp, cy * cp, -sp);

    let focus = Vec3::new(0.0, 0.0, (max_z * 0.25).min(45.0));
    let base_scale = (rect.height().min(rect.width() * 0.86) / 295.0) * zoom;
    let screen_center = rect.center() + Vec2::new(0.0, rect.height() * 0.06) + pan;
    let cam_dist = 780.0_f32;

    let project_pt = |p: Vec3| -> (Pos2, f32) {
        let rel = p.sub(focus);
        let depth = rel.dot(forward_axis);
        let persp = (cam_dist / (cam_dist + depth).max(120.0)).clamp(0.45, 2.2);
        let sx = rel.dot(right_axis) * base_scale * persp;
        let sy_scr = rel.dot(up_axis) * base_scale * persp;
        (
            Pos2::new(screen_center.x + sx, screen_center.y - sy_scr),
            depth,
        )
    };

    // 1. Render Filled Bambu Textured PEI Build Plate Surface (using raw GPU EguiMesh — zero feather spikes)
    let hx = P1S_BED_X * 0.5;
    let hy = P1S_BED_Y * 0.5;
    let plate_corners = [
        project_pt(Vec3::new(-hx, -hy, 0.0)).0,
        project_pt(Vec3::new(hx, -hy, 0.0)).0,
        project_pt(Vec3::new(hx, hy, 0.0)).0,
        project_pt(Vec3::new(-hx, hy, 0.0)).0,
    ];
    let plate_fill = Color32::from_rgb(56, 60, 66);
    let mut plate_mesh = EguiMesh::default();
    for &pt in &plate_corners {
        plate_mesh.vertices.push(EguiVertex {
            pos: pt,
            uv: WHITE_UV,
            color: plate_fill,
        });
    }
    plate_mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);

    // Front-left 18x28 mm AMS Filament Cutter Exclusion Zone quad on the plate
    let cut_corners = [
        project_pt(Vec3::new(-hx, -hy, 0.05)).0,
        project_pt(Vec3::new(-hx + P1S_CUTTER_EXCLUSION_X, -hy, 0.05)).0,
        project_pt(Vec3::new(
            -hx + P1S_CUTTER_EXCLUSION_X,
            -hy + P1S_CUTTER_EXCLUSION_Y,
            0.05,
        ))
        .0,
        project_pt(Vec3::new(-hx, -hy + P1S_CUTTER_EXCLUSION_Y, 0.05)).0,
    ];
    let cut_fill = Color32::from_rgba_unmultiplied(210, 68, 60, 85);
    let base_idx = plate_mesh.vertices.len() as u32;
    for &pt in &cut_corners {
        plate_mesh.vertices.push(EguiVertex {
            pos: pt,
            uv: WHITE_UV,
            color: cut_fill,
        });
    }
    plate_mesh.indices.extend_from_slice(&[
        base_idx,
        base_idx + 1,
        base_idx + 2,
        base_idx,
        base_idx + 2,
        base_idx + 3,
    ]);
    painter.add(egui::Shape::mesh(plate_mesh));

    // 2. Crisp 16 mm & 32 mm Bambu PEI Grid Lines + Front Grab Tab Indicator
    let minor_stroke = Stroke::new(0.7_f32, Color32::from_rgb(72, 76, 84));
    let major_stroke = Stroke::new(1.1_f32, Color32::from_rgb(96, 101, 110));
    let mut step_i = -128_i32;
    while step_i <= 128 {
        let s = step_i as f32;
        let stroke = if step_i % 32 == 0 {
            major_stroke
        } else {
            minor_stroke
        };
        let (a, _) = project_pt(Vec3::new(s, -hy, 0.02));
        let (b, _) = project_pt(Vec3::new(s, hy, 0.02));
        painter.line_segment([a, b], stroke);
        let (c, _) = project_pt(Vec3::new(-hx, s, 0.02));
        let (d, _) = project_pt(Vec3::new(hx, s, 0.02));
        painter.line_segment([c, d], stroke);
        step_i += 16;
    }

    for k in 0..4 {
        painter.line_segment(
            [plate_corners[k], plate_corners[(k + 1) % 4]],
            Stroke::new(1.8_f32, BAMBU_GREEN),
        );
    }
    let front_mid = project_pt(Vec3::new(0.0, -hy - 7.0, 0.0)).0;
    painter.text(
        front_mid,
        egui::Align2::CENTER_CENTER,
        "FRONT DOOR",
        FontId::proportional(10.0),
        Color32::from_gray(145),
    );

    // 3. Hardware-Indexed 3D Model Triangle Mesh (Studio Two-Light Pearl Shading, Zero Miter Artifacts)
    let key_light = Vec3::new(-0.42, -0.58, 0.70).normalized();
    let fill_light = Vec3::new(0.60, 0.35, 0.45).normalized();
    let view_to_cam = forward_axis.scale(-1.0);
    let sin_45 = 0.7071_f32;

    struct ProjectedTri {
        pts: [Pos2; 3],
        depth: f32,
        color: Color32,
    }
    let mut sorted_tris: Vec<ProjectedTri> = Vec::with_capacity(world_tris.len());

    for (verts, n) in &world_tris {
        let (p0, d0) = project_pt(verts[0]);
        let (p1, d1) = project_pt(verts[1]);
        let (p2, d2) = project_pt(verts[2]);

        if !p0.x.is_finite()
            || !p0.y.is_finite()
            || !p1.x.is_finite()
            || !p1.y.is_finite()
            || !p2.x.is_finite()
            || !p2.y.is_finite()
        {
            continue;
        }

        // Signed 2D screen area: skip sub-pixel degenerate edge-on slivers
        let cross_2d = (p1.x - p0.x) * (p2.y - p0.y) - (p1.y - p0.y) * (p2.x - p0.x);
        if cross_2d.abs() < 0.015 {
            continue;
        }

        // Studio CAD lighting (crisp facet contrast matching Bambu Studio Prepare view)
        let facing_n = if n.dot(view_to_cam) < 0.0 {
            n.scale(-1.0)
        } else {
            *n
        };
        let kd_key = facing_n.dot(key_light).max(0.0);
        let kd_fill = facing_n.dot(fill_light).max(0.0);
        let kd_head = facing_n.dot(view_to_cam).max(0.0);
        let intensity = (0.26 + 0.50 * kd_key + 0.16 * kd_fill + 0.14 * kd_head).clamp(0.22, 1.0);

        let avg_z = (verts[0].z + verts[1].z + verts[2].z) / 3.0;
        let is_overhang = highlight_overhangs && avg_z > 0.25 && n.z < -sin_45;

        let color = if is_overhang {
            Color32::from_rgb(
                (238.0 * intensity) as u8,
                (76.0 * intensity) as u8,
                (68.0 * intensity) as u8,
            )
        } else {
            // Crisp pearl-silver CAD shading (like Bambu Studio's white/silver prepare model)
            let lum = (52.0 + 196.0 * intensity).clamp(45.0, 246.0) as u8;
            Color32::from_rgb(lum.saturating_sub(3), lum, lum.saturating_add(4))
        };

        sorted_tris.push(ProjectedTri {
            pts: [p0, p1, p2],
            depth: (d0 + d1 + d2) / 3.0,
            color,
        });
    }

    // Painter's back-to-front sort (largest depth = farthest from camera drawn first)
    sorted_tris.sort_by(|a, b| {
        b.depth
            .partial_cmp(&a.depth)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    // Batch into GPU EguiMesh chunks (zero path-extrusion feathering = zero starburst artifacts!)
    const MAX_VERTS_PER_BATCH: usize = 45_000;
    let mut gpu_mesh = EguiMesh::default();

    for tri in sorted_tris {
        if gpu_mesh.vertices.len() + 3 > MAX_VERTS_PER_BATCH {
            painter.add(egui::Shape::mesh(std::mem::take(&mut gpu_mesh)));
        }
        let base = gpu_mesh.vertices.len() as u32;
        gpu_mesh.vertices.push(EguiVertex {
            pos: tri.pts[0],
            uv: WHITE_UV,
            color: tri.color,
        });
        gpu_mesh.vertices.push(EguiVertex {
            pos: tri.pts[1],
            uv: WHITE_UV,
            color: tri.color,
        });
        gpu_mesh.vertices.push(EguiVertex {
            pos: tri.pts[2],
            uv: WHITE_UV,
            color: tri.color,
        });
        gpu_mesh.indices.extend_from_slice(&[base, base + 1, base + 2]);
    }

    if !gpu_mesh.indices.is_empty() {
        painter.add(egui::Shape::mesh(gpu_mesh));
    }
}

fn build_demo_cantilever_bracket() -> TriangleMesh {
    let make_box = |min: [f32; 3], max: [f32; 3]| -> TriangleMesh {
        let [x0, y0, z0] = min;
        let [x1, y1, z1] = max;
        TriangleMesh {
            name: "part".into(),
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
        }
    };
    let parts = [
        make_box([-18.0, -4.0, 0.0], [18.0, 4.0, 55.0]),
        make_box([-18.0, -4.0, 47.0], [18.0, 46.0, 55.0]),
        make_box([-3.0, 4.0, 25.0], [3.0, 24.0, 47.0]),
    ];
    TriangleMesh::merge_many("Demo_P1S_Mounting_Bracket", &parts)
}

pub fn launch_gui(initial_file: Option<PathBuf>) -> anyhow::Result<()> {
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("P1S Printing Assistant — Brand-Adaptive Bambu Studio & OrcaSlicer Companion")
            .with_inner_size([1260.0, 840.0])
            .with_min_inner_size([960.0, 640.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };

    eframe::run_native(
        "P1S Printing Assistant",
        native_options,
        Box::new(move |cc| Ok(Box::new(PrintingAssistantApp::new(cc, initial_file)))),
    )
    .map_err(|e| anyhow::anyhow!("GUI error: {}", e))
}

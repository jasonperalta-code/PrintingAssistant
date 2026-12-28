use crate::cli::install_orca_plugin_to;
use eframe::egui::{
    self, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2,
};
use pa_core::{
    AlertSeverity, BuildPlate, CalibrationCouponKind, CameraStructureEvaluation,
    CornerPaObservation, DefectSymptom, EmpiricalTestObservation, FeedRoute, FilamentBrandSpec,
    FilamentType, GeneratedCalibrationCoupon, LoadedProject, Mat3, OptimizationReport,
    OptimizationRequest, P1S_BED_X, P1S_BED_Y, P1S_CUTTER_EXCLUSION_X, P1S_CUTTER_EXCLUSION_Y,
    P1sNozzle, PrintIntent, ProjectFormat, SlicerTarget, SpeedGrade, SupportSnapObservation,
    TopSurfaceObservation, TriangleMesh, Vec3, WorkspaceSettings, apply_defect_remediation,
    capture_and_evaluate_p1s_still, diagnose_defect, discover_slicer_in, evaluate_still_image_file,
    export_presets_to_slicer, generate_calibration_coupon_3mf, launch_in_slicer,
    load_full_brand_catalog_in, load_project, parse_brand_spec_from_listing_text,
    record_and_apply_calibration_point, recommended_brand_calibration_sequence,
    run_full_optimization, save_custom_brand_spec_in, write_optimized_3mf,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const BAMBU_GREEN: Color32 = Color32::from_rgb(0, 174, 66);
const PANEL_BG: Color32 = Color32::from_rgb(24, 26, 31);
const CARD_BG: Color32 = Color32::from_rgb(33, 36, 44);
const OVERHANG_RED: Color32 = Color32::from_rgb(235, 78, 68);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Orientation,
    Settings,
    HardwareChecklist,
    CalibrationSuite,
    CameraCheck,
    Troubleshooter,
    SlicerSync,
}

pub struct PrintingAssistantApp {
    workspace: WorkspaceSettings,
    brand_catalog: Vec<FilamentBrandSpec>,
    listing_paste_text: String,
    source_path: Option<PathBuf>,
    project: Option<LoadedProject>,
    request: OptimizationRequest,
    report: Option<OptimizationReport>,
    selected_candidate_idx: usize,
    show_imported_comparison: bool,
    active_tab: ActiveTab,
    // High-Yield Calibration Suite state
    selected_coupon_kind: CalibrationCouponKind,
    last_generated_coupon: Option<GeneratedCalibrationCoupon>,
    cal_obs: EmpiricalTestObservation,
    cal_mvs_input: String,
    cal_matte_speed_input: String,
    cal_20x_input: String,
    cal_20y_input: String,
    last_cal_adjustments: Vec<String>,
    // Occasional Still-Only Camera Check state (no continuous video!)
    camera_progress_pct: u8,
    save_camera_stills: bool,
    occasional_timer_enabled: bool,
    next_occasional_still_at: Option<Instant>,
    last_camera_eval: Option<CameraStructureEvaluation>,
    // 3D viewport camera orbit state
    cam_yaw: f32,
    cam_pitch: f32,
    cam_zoom: f32,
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

        let mut app = Self {
            workspace,
            brand_catalog,
            listing_paste_text: String::new(),
            source_path: None,
            project: None,
            request,
            report: None,
            selected_candidate_idx: 0,
            show_imported_comparison: false,
            active_tab: ActiveTab::Orientation,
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
            cam_yaw: 0.65,
            cam_pitch: 0.48,
            cam_zoom: 1.0,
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
            self.status_banner = Some((false, format!("Could not create folder {}: {}", folder.display(), e)));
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
            self.recompute();
        }
        self.status_banner = Some((
            true,
            format!(
                "Destination folder set to: {} (All presets, brands, calibration logs & stills save here — never AppData).",
                folder.display()
            ),
        ));
    }

    fn load_file(&mut self, path: &Path) {
        match load_project(path) {
            Ok(proj) => {
                let name = proj.name.clone();
                let tris = proj.mesh.triangles.len();
                self.source_path = Some(path.to_path_buf());
                self.project = Some(proj);
                self.recompute();
                self.status_banner = Some((
                    true,
                    format!(
                        "Loaded '{}' ({} triangles) — optimized for {} on Bambu Lab P1S.",
                        name,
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
        self.source_path = None;
        self.project = Some(LoadedProject {
            source_format: ProjectFormat::Stl,
            name: mesh.name.clone(),
            mesh,
            embedded_project_settings: None,
        });
        self.recompute();
        self.status_banner = Some((
            true,
            format!(
                "Loaded built-in Demo Overhanging L-Bracket tuned for {}.",
                self.request.brand_spec.display_name()
            ),
        ));
    }

    fn recompute(&mut self) {
        if let Some(ref proj) = self.project {
            let rep = run_full_optimization(&proj.mesh, &self.request);
            self.selected_candidate_idx = 0;
            self.show_imported_comparison = false;
            self.report = Some(rep);
        }
    }

    fn active_rotation(&self) -> Mat3 {
        let Some(ref rep) = self.report else {
            return Mat3::IDENTITY;
        };
        if self.show_imported_comparison {
            return Mat3::IDENTITY;
        }
        rep.top_orientations
            .get(self.selected_candidate_idx)
            .map(|c| c.rotation)
            .unwrap_or(rep.best_orientation.rotation)
    }

    fn save_optimized_3mf_interactive(&mut self) -> Option<PathBuf> {
        let (Some(proj), Some(rep)) = (&self.project, &self.report) else {
            return None;
        };
        let _ = std::fs::create_dir_all(&self.workspace.destination_dir);
        let default_name = format!("{}_P1S_optimized.3mf", proj.name);
        let target = rfd::FileDialog::new()
            .set_directory(&self.workspace.destination_dir)
            .set_file_name(&default_name)
            .add_filter("3MF Slicer Project", &["3mf"])
            .save_file()?;
        let rot = rep
            .top_orientations
            .get(self.selected_candidate_idx)
            .map(|c| c.rotation)
            .unwrap_or(rep.best_orientation.rotation);
        let overrides = rep.to_slicer_project_overrides();
        match write_optimized_3mf(
            &target,
            self.source_path.as_deref(),
            &proj.mesh,
            rot,
            &overrides,
        ) {
            Ok(()) => {
                self.status_banner = Some((
                    true,
                    format!("Saved optimized Bambu/Orca .3MF -> {}", target.display()),
                ));
                Some(target)
            }
            Err(e) => {
                self.status_banner = Some((false, format!("Failed saving .3MF: {}", e)));
                None
            }
        }
    }

    fn quick_save_and_open_in(&mut self, target: SlicerTarget) {
        let (Some(proj), Some(rep)) = (&self.project, &self.report) else {
            return;
        };
        let _ = std::fs::create_dir_all(&self.workspace.destination_dir);
        let out_path = self
            .workspace
            .destination_dir
            .join(format!("{}_P1S_optimized.3mf", proj.name));
        let rot = rep
            .top_orientations
            .get(self.selected_candidate_idx)
            .map(|c| c.rotation)
            .unwrap_or(rep.best_orientation.rotation);
        let overrides = rep.to_slicer_project_overrides();
        if let Err(e) = write_optimized_3mf(
            &out_path,
            self.source_path.as_deref(),
            &proj.mesh,
            rot,
            &overrides,
        ) {
            self.status_banner = Some((false, format!("Could not write .3MF: {}", e)));
            return;
        }
        match launch_in_slicer(target, &out_path) {
            Ok(exe) => {
                self.status_banner = Some((
                    true,
                    format!(
                        "Opened {} in {} ({})",
                        out_path.display(),
                        target.label(),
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
                        target.label(),
                        e
                    ),
                ));
            }
        }
    }

    fn trigger_single_p1s_camera_still(&mut self) {
        let _ = self.workspace.save();
        let analysis = self
            .report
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
                        "Captured 1 occasional P1S chamber still ({}×{}) and closed socket immediately (0 MB stream overhead).",
                        eval.frame_dimensions[0], eval.frame_dimensions[1]
                    ),
                ));
                self.last_camera_eval = Some(eval);
            }
            Err(e) => {
                self.status_banner = Some((false, format!("P1S single-still capture failed: {}", e)));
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

        // Occasional Milestone Still Timer (strictly occasional stills >= 5 min apart; 0% CPU sleep between stills!)
        if self.occasional_timer_enabled {
            let interval = Duration::from_secs((self.workspace.occasional_still_interval_minutes.max(5) as u64) * 60);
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

        // Top Header Bar with User-Specified Destination Folder Picker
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
                    ui.label(
                        RichText::new(format!(
                            "Destination Folder: {}",
                            self.workspace.destination_dir.display()
                        ))
                        .size(12.0)
                        .color(Color32::from_gray(185)),
                    );
                    if ui.button("Choose Folder...").clicked()
                        && let Some(picked) = rfd::FileDialog::new()
                            .set_directory(&self.workspace.destination_dir)
                            .pick_folder()
                    {
                        self.set_destination_folder(picked);
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Open .3MF / .STL").strong().color(Color32::WHITE),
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
                    });
                });

                if let Some((ok, ref msg)) = self.status_banner {
                    ui.add_space(4.0);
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
                            ui.label(RichText::new(msg).size(12.5).color(Color32::WHITE));
                        });
                }
            });

        // Left Hardware & Brand Specification Sidebar
        egui::SidePanel::left("hardware_sidebar")
            .resizable(true)
            .default_width(305.0)
            .frame(egui::Frame::NONE.fill(PANEL_BG).inner_margin(12.0))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.label(
                        RichText::new("FILAMENT BRAND & SPOOL SPEC")
                            .strong()
                            .color(BAMBU_GREEN),
                    );
                    ui.add_space(4.0);

                    let mut changed = false;

                    ui.label("Brand & Product Line:");
                    let current_brand_label = self.request.brand_spec.display_name();
                    egui::ComboBox::from_id_salt("brand_catalog_combo")
                        .selected_text(&current_brand_label)
                        .width(275.0)
                        .show_ui(ui, |ui| {
                            for b in &self.brand_catalog {
                                let is_sel = self.request.brand_spec.id == b.id;
                                let label = if b.calibration_data_points > 0 {
                                    format!("{} [{} cal pts]", b.display_name(), b.calibration_data_points)
                                } else {
                                    b.display_name()
                                };
                                if ui.selectable_label(is_sel, label).clicked() {
                                    self.request.brand_spec = b.clone();
                                    changed = true;
                                }
                            }
                        });

                    ui.collapsing("Customize / Paste Brand Spool Specs", |ui| {
                        ui.label(
                            RichText::new("Paste store title or spool sticker (e.g. 'Creality Ender PETG 210-250C 1.23'):")
                                .size(11.5)
                                .color(Color32::from_gray(170)),
                        );
                        ui.text_edit_multiline(&mut self.listing_paste_text);
                        if ui.button("Auto-Parse Spool Text").clicked()
                            && !self.listing_paste_text.trim().is_empty()
                        {
                            self.request.brand_spec =
                                parse_brand_spec_from_listing_text(&self.listing_paste_text);
                            changed = true;
                            self.status_banner = Some((
                                true,
                                format!(
                                    "Parsed brand specification -> {} ({}-{}°C, {:.2} g/cm³, MVS {:.1} mm³/s)",
                                    self.request.brand_spec.display_name(),
                                    self.request.brand_spec.datasheet_nozzle_temp_c[0],
                                    self.request.brand_spec.datasheet_nozzle_temp_c[1],
                                    self.request.brand_spec.density_g_cm3,
                                    self.request.brand_spec.max_volumetric_speed_04mm
                                ),
                            ));
                        }
                        ui.separator();

                        let spec = &mut self.request.brand_spec;
                        ui.horizontal(|ui| {
                            ui.label("Brand:");
                            if ui.text_edit_singleline(&mut spec.brand).changed() {
                                changed = true;
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("Line:  ");
                            if ui.text_edit_singleline(&mut spec.line).changed() {
                                changed = true;
                            }
                        });
                        egui::ComboBox::from_id_salt("custom_mat_combo")
                            .selected_text(spec.material.label())
                            .width(240.0)
                            .show_ui(ui, |ui| {
                                for m in FilamentType::ALL {
                                    if ui.selectable_value(&mut spec.material, m, m.label()).changed() {
                                        changed = true;
                                    }
                                }
                            });
                        egui::ComboBox::from_id_salt("custom_grade_combo")
                            .selected_text(spec.speed_grade.label())
                            .width(240.0)
                            .show_ui(ui, |ui| {
                                for g in SpeedGrade::ALL {
                                    if ui
                                        .selectable_value(&mut spec.speed_grade, g, g.label())
                                        .changed()
                                    {
                                        changed = true;
                                    }
                                }
                            });

                        ui.horizontal(|ui| {
                            ui.label("Nozzle °C:");
                            changed |= ui
                                .add(egui::DragValue::new(&mut spec.datasheet_nozzle_temp_c[0]).range(170..=310))
                                .changed();
                            ui.label("–");
                            changed |= ui
                                .add(egui::DragValue::new(&mut spec.datasheet_nozzle_temp_c[1]).range(180..=320))
                                .changed();
                        });
                        ui.horizontal(|ui| {
                            ui.label("Bed °C:    ");
                            changed |= ui
                                .add(egui::DragValue::new(&mut spec.datasheet_bed_temp_c[0]).range(25..=115))
                                .changed();
                            ui.label("–");
                            changed |= ui
                                .add(egui::DragValue::new(&mut spec.datasheet_bed_temp_c[1]).range(30..=120))
                                .changed();
                        });
                        ui.horizontal(|ui| {
                            ui.label("Density:");
                            changed |= ui
                                .add(
                                    egui::DragValue::new(&mut spec.density_g_cm3)
                                        .speed(0.01)
                                        .range(0.95..=1.60),
                                )
                                .changed();
                            ui.label("Flow:");
                            changed |= ui
                                .add(
                                    egui::DragValue::new(&mut spec.baseline_flow_ratio)
                                        .speed(0.005)
                                        .range(0.88..=1.08),
                                )
                                .changed();
                        });
                        ui.horizontal(|ui| {
                            ui.label("0.4mm MVS (mm³/s):");
                            changed |= ui
                                .add(
                                    egui::DragValue::new(&mut spec.max_volumetric_speed_04mm)
                                        .speed(0.2)
                                        .range(1.2..=32.0),
                                )
                                .changed();
                        });

                        if ui.button("Save Brand to Destination Folder").clicked() {
                            spec.id = format!(
                                "{}-{}",
                                spec.brand.to_ascii_lowercase().replace(' ', "-"),
                                spec.line.to_ascii_lowercase().replace(' ', "-")
                            );
                            match save_custom_brand_spec_in(spec, Some(&self.workspace.destination_dir)) {
                                Ok(p) => {
                                    self.brand_catalog =
                                        load_full_brand_catalog_in(Some(&self.workspace.destination_dir));
                                    self.status_banner = Some((
                                        true,
                                        format!("Saved brand spec to {}", p.display()),
                                    ));
                                }
                                Err(e) => {
                                    self.status_banner =
                                        Some((false, format!("Failed saving brand spec: {}", e)));
                                }
                            }
                        }
                    });

                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("BAMBU LAB P1S HARDWARE")
                            .strong()
                            .color(BAMBU_GREEN),
                    );

                    ui.label("Installed P1S Nozzle:");
                    egui::ComboBox::from_id_salt("nozzle_combo")
                        .selected_text(self.request.nozzle.label())
                        .width(275.0)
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

                    ui.add_space(6.0);
                    ui.label("Build Plate Surface:");
                    egui::ComboBox::from_id_salt("plate_combo")
                        .selected_text(self.request.build_plate.label())
                        .width(275.0)
                        .show_ui(ui, |ui| {
                            for p in BuildPlate::ALL {
                                if ui
                                    .selectable_value(&mut self.request.build_plate, p, p.label())
                                    .changed()
                                {
                                    changed = true;
                                }
                            }
                        });

                    ui.add_space(6.0);
                    ui.label("AMS & Creality Dryer Routing:");
                    egui::ComboBox::from_id_salt("route_combo")
                        .selected_text(self.request.feed_route.label())
                        .width(275.0)
                        .show_ui(ui, |ui| {
                            for r in FeedRoute::ALL {
                                if ui
                                    .selectable_value(&mut self.request.feed_route, r, r.label())
                                    .changed()
                                {
                                    changed = true;
                                }
                            }
                        });

                    ui.add_space(6.0);
                    ui.label("Optimization Goal / Print Intent:");
                    egui::ComboBox::from_id_salt("intent_combo")
                        .selected_text(self.request.intent.label())
                        .width(275.0)
                        .show_ui(ui, |ui| {
                            for it in PrintIntent::ALL {
                                if ui
                                    .selectable_value(&mut self.request.intent, it, it.label())
                                    .changed()
                                {
                                    changed = true;
                                }
                            }
                        });

                    ui.add_space(6.0);
                    ui.label("Layer Height:");
                    let lh_label = match self.request.layer_height_override_mm {
                        None => "Auto (Calibrated by Nozzle & Intent)".to_string(),
                        Some(v) => format!("Locked {:.2} mm", v),
                    };
                    egui::ComboBox::from_id_salt("lh_override_combo")
                        .selected_text(lh_label)
                        .width(275.0)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_value(
                                    &mut self.request.layer_height_override_mm,
                                    None,
                                    "Auto (Calibrated by Nozzle & Intent)",
                                )
                                .changed()
                            {
                                changed = true;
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
                                    changed = true;
                                }
                            }
                        });

                    if changed {
                        self.recompute();
                    }

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(6.0);

                    if let Some(ref rep) = self.report {
                        egui::Frame::NONE
                            .fill(CARD_BG)
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(10.0)
                            .show(ui, |ui| {
                                ui.label(RichText::new(&rep.model_name).strong().size(14.0));
                                let a = &rep.best_orientation.analysis;
                                ui.label(format!(
                                    "{:.1} × {:.1} × {:.1} mm ({:.1} cm³)",
                                    a.bbox_size_mm[0],
                                    a.bbox_size_mm[1],
                                    a.bbox_size_mm[2],
                                    a.volume_mm3 / 1000.0
                                ));
                                ui.label(
                                    RichText::new(format!(
                                        "Score: {:.1}/100  |  ~{:.0} min  |  ~{:.1} g",
                                        rep.best_orientation.total_score,
                                        rep.estimated_print_time_minutes,
                                        rep.estimated_filament_grams
                                    ))
                                    .color(BAMBU_GREEN)
                                    .strong(),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "Nozzle {}°C | Bed {}°C | MVS {:.1} mm³/s",
                                        rep.filament_preset.nozzle_temp_c,
                                        rep.filament_preset.bed_temp_c,
                                        rep.filament_preset.max_volumetric_speed_mm3s
                                    ))
                                    .size(12.0),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "Empirical Data Points: {}",
                                        rep.request.brand_spec.calibration_data_points
                                    ))
                                    .size(12.0)
                                    .color(Color32::from_rgb(255, 196, 87)),
                                );
                            });

                        ui.add_space(8.0);
                        if ui
                            .add_sized(
                                [275.0, 32.0],
                                egui::Button::new(
                                    RichText::new("Save Optimized .3MF")
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(BAMBU_GREEN),
                            )
                            .clicked()
                        {
                            let _ = self.save_optimized_3mf_interactive();
                        }
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if ui.button("Open in Bambu").clicked() {
                                self.quick_save_and_open_in(SlicerTarget::BambuStudio);
                            }
                            if ui.button("Open in Orca").clicked() {
                                self.quick_save_and_open_in(SlicerTarget::OrcaSlicer);
                            }
                        });
                    }
                });
            });

        // Central Panel: 3D P1S Build Plate Viewport (when model loaded) + 7 Tabs
        egui::CentralPanel::default().show(ctx, |ui| {
            if self.project.is_some() && self.report.is_some() {
                let viewport_height = (ui.available_height() * 0.38).clamp(185.0, 310.0);
                egui::Frame::NONE
                    .fill(Color32::from_rgb(18, 20, 24))
                    .corner_radius(CornerRadius::same(8))
                    .stroke(Stroke::new(1.0_f32, Color32::from_gray(48)))
                    .show(ui, |ui| {
                        let (rect, response) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), viewport_height),
                            Sense::click_and_drag(),
                        );
                        if response.dragged() {
                            let d = response.drag_delta();
                            self.cam_yaw += d.x * 0.012;
                            self.cam_pitch = (self.cam_pitch + d.y * 0.010).clamp(-0.2, 1.45);
                        }
                        if response.hovered() {
                            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                            if scroll.abs() > 0.1 {
                                self.cam_zoom =
                                    (self.cam_zoom * (1.0 + scroll * 0.0015)).clamp(0.4, 3.5);
                            }
                        }

                        if let Some(ref proj) = self.project {
                            let rot = self.active_rotation();
                            draw_3d_p1s_preview(
                                ui.painter_at(rect),
                                rect,
                                &proj.mesh,
                                rot,
                                self.cam_yaw,
                                self.cam_pitch,
                                self.cam_zoom,
                            );
                        }

                        let overlay_rect = Rect::from_min_size(
                            rect.min + Vec2::new(10.0, 8.0),
                            Vec2::new(rect.width() - 20.0, 28.0),
                        );
                        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(overlay_rect), |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("P1S 256×256 Build Plate (Drag to Orbit • Red = >45° Overhang)")
                                        .size(12.0)
                                        .color(Color32::from_gray(190)),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.checkbox(
                                            &mut self.show_imported_comparison,
                                            "Compare Imported (0°)",
                                        );
                                    },
                                );
                            });
                        });
                    });
                ui.add_space(6.0);
            }

            // Always render Tab Bar (so Calibration Suite & Camera Still Check work even before loading an external STL!)
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(
                    &mut self.active_tab,
                    ActiveTab::Orientation,
                    "1. Orientation & Angle",
                );
                ui.selectable_value(
                    &mut self.active_tab,
                    ActiveTab::Settings,
                    "2. Brand & Print Settings",
                );
                ui.selectable_value(
                    &mut self.active_tab,
                    ActiveTab::HardwareChecklist,
                    "3. P1S + AMS + Dryer",
                );
                ui.selectable_value(
                    &mut self.active_tab,
                    ActiveTab::CalibrationSuite,
                    "4. High-Yield Calibration Suite",
                );
                ui.selectable_value(
                    &mut self.active_tab,
                    ActiveTab::CameraCheck,
                    "5. Occasional Camera Check",
                );
                ui.selectable_value(
                    &mut self.active_tab,
                    ActiveTab::Troubleshooter,
                    "6. Defect Troubleshooter",
                );
                ui.selectable_value(
                    &mut self.active_tab,
                    ActiveTab::SlicerSync,
                    "7. Destination & Slicer Sync",
                );
            });
            ui.separator();

            egui::ScrollArea::vertical().show(ui, |ui| match self.active_tab {
                ActiveTab::Orientation => {
                    if self.report.is_none() {
                        draw_empty_welcome(ui);
                    } else {
                        self.draw_orientation_tab(ui);
                    }
                }
                ActiveTab::Settings => {
                    if self.report.is_none() {
                        draw_empty_welcome(ui);
                    } else {
                        self.draw_settings_tab(ui);
                    }
                }
                ActiveTab::HardwareChecklist => {
                    if self.report.is_none() {
                        draw_empty_welcome(ui);
                    } else {
                        self.draw_hardware_tab(ui);
                    }
                }
                ActiveTab::CalibrationSuite => self.draw_calibration_suite_tab(ui),
                ActiveTab::CameraCheck => self.draw_camera_check_tab(ui),
                ActiveTab::Troubleshooter => self.draw_troubleshooter_tab(ui),
                ActiveTab::SlicerSync => self.draw_sync_tab(ui),
            });
        });
    }
}

impl PrintingAssistantApp {
    fn draw_orientation_tab(&mut self, ui: &mut egui::Ui) {
        let Some(ref rep) = self.report else { return };
        ui.label(
            RichText::new(format!(
                "Winner: {}  (Overhang change: {:+.1}%)",
                rep.best_orientation.label, rep.overhang_reduction_percent
            ))
            .strong()
            .size(14.5)
            .color(BAMBU_GREEN),
        );
        ui.label(
            RichText::new("Click any candidate below to preview its rotation & printing angle on the P1S build plate:")
                .size(12.0)
                .color(Color32::from_gray(170)),
        );
        ui.add_space(6.0);

        egui::Grid::new("orient_candidates_grid")
            .striped(true)
            .min_col_width(55.0)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.strong("Select");
                ui.strong("Candidate / Printing Angle");
                ui.strong("Score");
                ui.strong("Euler (Rx, Ry, Rz)");
                ui.strong(">45° Overhang");
                ui.strong("PEI Base");
                ui.strong("Z Height");
                ui.end_row();

                for (idx, cand) in rep.top_orientations.iter().enumerate() {
                    let is_sel = !self.show_imported_comparison && self.selected_candidate_idx == idx;
                    if ui
                        .selectable_label(is_sel, if idx == 0 { "★ Best" } else { "Preview" })
                        .clicked()
                    {
                        self.selected_candidate_idx = idx;
                        self.show_imported_comparison = false;
                    }
                    ui.label(&cand.label);
                    ui.label(
                        RichText::new(format!("{:.1}", cand.total_score))
                            .strong()
                            .color(if idx == 0 { BAMBU_GREEN } else { Color32::WHITE }),
                    );
                    ui.label(format!(
                        "{:.0}°, {:.0}°, {:.0}°",
                        cand.euler_deg[0], cand.euler_deg[1], cand.euler_deg[2]
                    ));
                    ui.label(format!("{:.0} mm²", cand.analysis.overhang_area_45_mm2));
                    ui.label(format!("{:.0} mm²", cand.analysis.bed_contact_area_mm2));
                    ui.label(format!("{:.1} mm", cand.analysis.bbox_size_mm[2]));
                    ui.end_row();
                }
            });
    }

    fn draw_settings_tab(&self, ui: &mut egui::Ui) {
        let Some(ref rep) = self.report else { return };
        let p = &rep.process;
        let f = &rep.filament_preset;

        ui.columns(2, |cols| {
            egui::Frame::NONE
                .fill(CARD_BG)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(10.0)
                .show(&mut cols[0], |ui| {
                    ui.label(
                        RichText::new("Process & Clean-Snap Support Settings")
                            .strong()
                            .color(BAMBU_GREEN),
                    );
                    ui.label(
                        RichText::new(format!("{} (inherits '{}')", p.preset_name, p.inherits))
                            .size(11.5)
                            .color(Color32::from_gray(170)),
                    );
                    ui.separator();
                    kv_row(
                        ui,
                        "Layer / L1 Height",
                        &format!(
                            "{:.2} mm / {:.2} mm (L1 width {:.2} mm)",
                            p.layer_height_mm, p.initial_layer_height_mm, p.initial_layer_line_width_mm
                        ),
                    );
                    kv_row(
                        ui,
                        "Line Widths (Out/In/Top)",
                        &format!(
                            "{:.2} / {:.2} / {:.2} mm ({})",
                            p.outer_wall_line_width_mm,
                            p.inner_wall_line_width_mm,
                            p.top_surface_line_width_mm,
                            p.wall_generator
                        ),
                    );
                    kv_row(
                        ui,
                        "Walls & Shells",
                        &format!(
                            "{} walls / {} top / {} btm ({})",
                            p.wall_loops, p.top_shell_layers, p.bottom_shell_layers, p.top_surface_pattern
                        ),
                    );
                    kv_row(
                        ui,
                        "Sparse Infill",
                        &format!("{}% {}", p.sparse_infill_density_percent, p.sparse_infill_pattern),
                    );
                    kv_row(
                        ui,
                        "Speeds (L1/Out/In/Top)",
                        &format!(
                            "{} / {} / {} / {} mm/s",
                            p.initial_layer_speed_mms,
                            p.outer_wall_speed_mms,
                            p.inner_wall_speed_mms,
                            p.top_surface_speed_mms
                        ),
                    );
                    kv_row(
                        ui,
                        "Solid & Bridge Speed",
                        &format!(
                            "Solid {} | Bridge {} | Int.Bridge {} mm/s",
                            p.internal_solid_infill_speed_mms,
                            p.bridge_speed_mms,
                            p.internal_bridge_speed_mms
                        ),
                    );
                    kv_row(
                        ui,
                        "Bridges & Overhangs",
                        &format!(
                            "Thick={} | Flow {:.2} | OH {:?} mm/s",
                            if p.thick_bridges { "ON" } else { "OFF" },
                            p.bridge_flow,
                            p.overhang_speeds_mms
                        ),
                    );
                    kv_row(
                        ui,
                        "Support & Style",
                        &format!(
                            "{} ({} / {})",
                            if p.enable_support { "ON" } else { "OFF" },
                            p.support_type,
                            p.support_style
                        ),
                    );
                    kv_row(
                        ui,
                        "Interface Pad (Snap-Off)",
                        &format!(
                            "Top Z {:.2} | Btm Z {:.2} | {}x {} @ {:.2}mm | XY {:.2}mm",
                            p.support_top_z_distance_mm,
                            p.support_bottom_z_distance_mm,
                            p.support_interface_top_layers,
                            p.support_interface_pattern,
                            p.support_interface_spacing_mm,
                            p.support_object_xy_distance_mm
                        ),
                    );
                    kv_row(
                        ui,
                        "Model vs Support Brim",
                        &format!(
                            "Model: {} ({:.1}mm) | Tree Exp: {:.1}mm (Gap {:.2}mm)",
                            p.brim_type,
                            p.brim_width_mm,
                            p.support_expansion_mm,
                            p.support_object_first_layer_gap_mm
                        ),
                    );
                });

            egui::Frame::NONE
                .fill(CARD_BG)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(10.0)
                .show(&mut cols[1], |ui| {
                    ui.label(
                        RichText::new("Brand-Adapted Filament & P1S Cooling Preset")
                            .strong()
                            .color(BAMBU_GREEN),
                    );
                    ui.label(
                        RichText::new(format!("{} (clones '{}')", f.preset_name, f.inherits))
                            .size(11.5)
                            .color(Color32::from_gray(170)),
                    );
                    ui.separator();
                    kv_row(
                        ui,
                        "Brand & Density",
                        &format!("{} ({:.2} g/cm³)", f.brand_display, f.density_g_cm3),
                    );
                    kv_row(
                        ui,
                        "Nozzle Temp (L1 / Run)",
                        &format!("{}°C / {}°C", f.nozzle_temp_initial_c, f.nozzle_temp_c),
                    );
                    kv_row(
                        ui,
                        "Bed Temp (L1 / Run)",
                        &format!("{}°C / {}°C", f.bed_temp_initial_c, f.bed_temp_c),
                    );
                    kv_row(
                        ui,
                        "Max Volumetric Speed",
                        &format!("{:.1} mm³/s", f.max_volumetric_speed_mm3s),
                    );
                    kv_row(
                        ui,
                        "Flow Ratio & PA",
                        &format!(
                            "{:.3} (window {:.2}–{:.2}) | K = {:.3}",
                            f.flow_ratio,
                            f.tuned_flow_range[0],
                            f.tuned_flow_range[1],
                            f.pressure_advance
                        ),
                    );
                    kv_row(
                        ui,
                        "Fan Curve (Min / Max)",
                        &format!(
                            "{}% @ {}s  ->  {}% @ {}s (No fan L1-{})",
                            f.fan_min_percent,
                            f.fan_min_layer_time_s,
                            f.fan_max_percent,
                            f.fan_max_layer_time_s,
                            f.close_fan_first_layers
                        ),
                    );
                    kv_row(
                        ui,
                        "Overhang & P1S Aux Fan",
                        &format!(
                            "Overhang/Bridge {}%  |  P1S Aux {}%",
                            f.overhang_fan_percent, f.p1s_aux_fan_percent
                        ),
                    );
                    kv_row(
                        ui,
                        "Retraction Strategy",
                        &if f.inherit_p1s_default_retraction {
                            "Inherit P1S Default (0.8mm @ 30mm/s, 0.4mm Auto Z)".to_string()
                        } else {
                            format!(
                                "Override {:.2}mm @ {}mm/s, Z-hop {:.2}mm",
                                f.retraction_length_mm, f.retraction_speed_mms, f.z_hop_mm
                            )
                        },
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!("Enclosure: {}", f.enclosure_venting_advice))
                            .size(12.0)
                            .color(Color32::from_rgb(255, 196, 87)),
                    );
                });
        });

        if let Some(ref ams_if) = p.ams_dissimilar_interface {
            ui.add_space(8.0);
            egui::Frame::NONE
                .fill(Color32::from_rgb(24, 48, 36))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(9.0)
                .show(ui, |ui| {
                    ui.label(RichText::new(&ams_if.summary).color(Color32::WHITE));
                });
        }

        ui.add_space(10.0);
        ui.label(RichText::new("Coupled Brand & Geometry Engineering Rationales").strong());
        for r in &rep.rationales {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("[{}] {} = {}:", r.category, r.setting, r.value))
                        .strong()
                        .color(Color32::from_gray(225)),
                );
                ui.label(RichText::new(&r.why).color(Color32::from_gray(175)));
            });
        }
    }

    fn draw_hardware_tab(&self, ui: &mut egui::Ui) {
        let Some(ref rep) = self.report else { return };
        let b = &rep.request.brand_spec;

        egui::Frame::NONE
            .fill(CARD_BG)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!(
                        "Creality Filament Dryer & AMS Protocol — {} ({}-{}°C for {:.0}-{:.0}h, Target <= {}% RH)",
                        b.display_name(),
                        b.drying_temp_c[0],
                        b.drying_temp_c[1],
                        b.drying_hours[0],
                        b.drying_hours[1],
                        rep.dryer_plan.target_rh_percent
                    ))
                    .strong()
                    .color(Color32::from_rgb(255, 196, 87)),
                );
                ui.label(format!(
                    "Effective Spool Feed Path: {}  |  AMS Safe: {}",
                    rep.dryer_plan.effective_route.label(),
                    if rep.dryer_plan.ams_compatible {
                        "YES"
                    } else {
                        "NO (Bypass AMS Required)"
                    }
                ));
                for note in &rep.dryer_plan.instructions {
                    ui.label(format!("• {}", note));
                }
            });

        ui.add_space(10.0);
        for item in &rep.checklist {
            let (border, badge) = match item.severity {
                AlertSeverity::CriticalInterlock => (OVERHANG_RED, "CRITICAL INTERLOCK"),
                AlertSeverity::Warning => (Color32::from_rgb(245, 175, 56), "P1S WARNING"),
                AlertSeverity::Info => (BAMBU_GREEN, "RECOMMENDATION"),
            };
            egui::Frame::NONE
                .fill(CARD_BG)
                .stroke(Stroke::new(1.5_f32, border))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(10.0)
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(format!("[{}] {}", badge, item.title))
                            .strong()
                            .color(border),
                    );
                    ui.label(&item.detail);
                });
            ui.add_space(6.0);
        }
    }

    fn draw_calibration_suite_tab(&mut self, ui: &mut egui::Ui) {
        // Step A: Generate High-Yield Minimal-Filament 3MF Test Coupons
        egui::Frame::NONE
            .fill(CARD_BG)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Part 1 — High-Yield P1S Calibration Coupon Generator (.3MF)")
                        .strong()
                        .size(14.5)
                        .color(BAMBU_GREEN),
                );
                ui.label(
                    RichText::new(format!(
                        "Generates compact multi-metric .3MF test plates for {} into {}/calibration_suite/:",
                        self.request.brand_spec.display_name(),
                        self.workspace.destination_dir.display()
                    ))
                    .size(12.0)
                    .color(Color32::from_gray(175)),
                );
                ui.add_space(6.0);

                egui::ComboBox::from_id_salt("coupon_kind_combo")
                    .selected_text(self.selected_coupon_kind.label())
                    .width(520.0)
                    .show_ui(ui, |ui| {
                        for k in CalibrationCouponKind::ALL {
                            ui.selectable_value(&mut self.selected_coupon_kind, k, k.label());
                        }
                    });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Generate Calibration .3MF").strong().color(Color32::WHITE),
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
                                // Also load into the 3D viewport so the user can orbit & inspect the coupon right away!
                                let _ = self.load_file(&gen_info.output_3mf_path.clone());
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
                                self.status_banner =
                                    Some((false, format!("Coupon generation failed: {}", e)));
                            }
                        }
                    }

                    if let Some(ref gen_c) = self.last_generated_coupon.clone() {
                        if ui.button("Open Coupon in Bambu Studio").clicked() {
                            let _ = launch_in_slicer(SlicerTarget::BambuStudio, &gen_c.output_3mf_path);
                        }
                        if ui.button("Open Coupon in OrcaSlicer").clicked() {
                            let _ = launch_in_slicer(SlicerTarget::OrcaSlicer, &gen_c.output_3mf_path);
                        }
                    }
                });

                if let Some(ref gen_c) = self.last_generated_coupon {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!(
                            "Saved: {} (~{:.1} g, ~{:.0} min) — What to inspect after printing:",
                            gen_c.output_3mf_path.display(),
                            gen_c.estimated_grams,
                            gen_c.estimated_minutes
                        ))
                        .strong(),
                    );
                    for tip in &gen_c.inspection_guide {
                        ui.label(format!("  • {}", tip));
                    }
                }
            });

        ui.add_space(10.0);

        // Step B: Closed-Loop Real-World Data Point Ingestion
        egui::Frame::NONE
            .fill(CARD_BG)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!(
                        "Part 2 — Record Real-World Empirical Data Point (Updates '{}' Parameters)",
                        self.request.brand_spec.display_name()
                    ))
                    .strong()
                    .size(14.5)
                    .color(Color32::from_rgb(255, 196, 87)),
                );
                ui.label(
                    RichText::new("Enter your physical observations & optional caliper/speed readings to permanently refine this brand's Flow, PA, Nozzle Temp, Cooling, MVS, and Support Z-Gap:")
                        .size(12.0)
                        .color(Color32::from_gray(175)),
                );
                ui.add_space(6.0);

                ui.label("1. Top-Surface Line Fusion & Wide-Center Flatness:");
                egui::ComboBox::from_id_salt("obs_top_combo")
                    .selected_text(self.cal_obs.top_surface.label())
                    .width(540.0)
                    .show_ui(ui, |ui| {
                        for o in TopSurfaceObservation::ALL {
                            ui.selectable_value(&mut self.cal_obs.top_surface, o, o.label());
                        }
                    });

                ui.add_space(4.0);
                ui.label("2. 90° Corner Sharpness & Perimeter Turnarounds (Flow Dynamics / PA):");
                egui::ComboBox::from_id_salt("obs_pa_combo")
                    .selected_text(self.cal_obs.corner_pa.label())
                    .width(540.0)
                    .show_ui(ui, |ui| {
                        for o in CornerPaObservation::ALL {
                            ui.selectable_value(&mut self.cal_obs.corner_pa, o, o.label());
                        }
                    });

                ui.add_space(4.0);
                ui.label("3. Clean-Snap Support Deck Release & Underside Lines:");
                egui::ComboBox::from_id_salt("obs_sup_combo")
                    .selected_text(self.cal_obs.support_snap.label())
                    .width(540.0)
                    .show_ui(ui, |ui| {
                        for o in SupportSnapObservation::ALL {
                            ui.selectable_value(&mut self.cal_obs.support_snap, o, o.label());
                        }
                    });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Measured MVS (mm³/s):");
                    ui.add(egui::TextEdit::singleline(&mut self.cal_mvs_input).desired_width(60.0));
                    ui.label("OR Matte-Onset Wall Speed (mm/s):");
                    ui.add(egui::TextEdit::singleline(&mut self.cal_matte_speed_input).desired_width(60.0));
                });
                ui.horizontal(|ui| {
                    ui.label("20.00mm Caliper X (mm):");
                    ui.add(egui::TextEdit::singleline(&mut self.cal_20x_input).desired_width(60.0));
                    ui.label("20.00mm Caliper Y (mm):");
                    ui.add(egui::TextEdit::singleline(&mut self.cal_20y_input).desired_width(60.0));
                    ui.checkbox(
                        &mut self.cal_obs.stringing_or_blobs_after_drying,
                        "Stringing / blobs despite dried spool",
                    );
                });

                ui.add_space(8.0);
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Record Data Point & Update Tool Parameters")
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(BAMBU_GREEN),
                    )
                    .clicked()
                {
                    self.cal_obs.nozzle_diameter_mm = self.request.nozzle.diameter_mm();
                    self.cal_obs.layer_height_mm = self
                        .report
                        .as_ref()
                        .map(|r| r.process.layer_height_mm)
                        .unwrap_or(0.20);
                    self.cal_obs.measured_max_volumetric_mm3s =
                        self.cal_mvs_input.trim().parse::<f32>().ok();
                    self.cal_obs.measured_matte_onset_speed_mms =
                        self.cal_matte_speed_input.trim().parse::<f32>().ok();
                    self.cal_obs.measured_20mm_x = self.cal_20x_input.trim().parse::<f32>().ok();
                    self.cal_obs.measured_20mm_y = self.cal_20y_input.trim().parse::<f32>().ok();

                    match record_and_apply_calibration_point(
                        &self.request.brand_spec,
                        &self.cal_obs,
                        Some(&self.workspace.destination_dir),
                    ) {
                        Ok(res) => {
                            self.request.brand_spec = res.updated_brand;
                            self.brand_catalog =
                                load_full_brand_catalog_in(Some(&self.workspace.destination_dir));
                            self.last_cal_adjustments = res.adjustments;
                            self.recompute();
                            self.status_banner = Some((
                                true,
                                format!(
                                    "Updated '{}' (Sample #{}) and saved empirical log -> {}",
                                    self.request.brand_spec.display_name(),
                                    self.request.brand_spec.calibration_data_points,
                                    res.saved_log_path.display()
                                ),
                            ));
                        }
                        Err(e) => {
                            self.status_banner =
                                Some((false, format!("Failed saving calibration data: {}", e)));
                        }
                    }
                }

                if !self.last_cal_adjustments.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new("Applied Closed-Loop Parameter Updates:").strong().color(BAMBU_GREEN));
                    for adj in &self.last_cal_adjustments {
                        ui.label(format!("  • {}", adj));
                    }
                }
            });
    }

    fn draw_camera_check_tab(&mut self, ui: &mut egui::Ui) {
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
                        "Memory-Saver Design: Connects to P1S LAN port 6000 TLS only for ~100 ms, reads ONE JPEG still, downscales to a 57 KB luma grid to inspect your model's critical structures, and immediately closes the socket (NEVER streams continuous video).",
                    )
                    .size(12.0)
                    .color(Color32::from_gray(175)),
                );
                ui.add_space(8.0);

                ui.horizontal(|ui| {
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
                ui.horizontal(|ui| {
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

                    if ui.button("Evaluate Saved Still Photo (.JPG / .PNG)...").clicked()
                        && let Some(img_path) = rfd::FileDialog::new()
                            .add_filter("Still Images (.jpg, .jpeg, .png)", &["jpg", "jpeg", "png"])
                            .pick_file()
                    {
                        let analysis = self.report.as_ref().map(|r| &r.best_orientation.analysis);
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
                                self.status_banner =
                                    Some((false, format!("Still photo evaluation failed: {}", e)));
                            }
                        }
                    }

                    ui.checkbox(&mut self.save_camera_stills, "Save still .jpg in Destination Folder");
                });

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui
                        .checkbox(
                            &mut self.occasional_timer_enabled,
                            "Enable Occasional Milestone Still Timer (0% CPU sleep between snapshots — every",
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
                    if let Some(ref saved) = eval.saved_still_path {
                        ui.label(
                            RichText::new(format!("Saved Still: {}", saved.display()))
                                .size(11.5)
                                .color(Color32::from_gray(165)),
                        );
                    }
                    ui.separator();

                    for s in &eval.inspected_structures {
                        let col = if s.healthy { BAMBU_GREEN } else { OVERHANG_RED };
                        ui.horizontal(|ui| {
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
                        });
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
                                        "Apply '{}' Fix to Active Preset",
                                        sym.title()
                                    ))
                                    .strong()
                                    .color(Color32::WHITE),
                                )
                                .fill(OVERHANG_RED),
                            )
                            .clicked()
                            && let Some(ref mut rep) = self.report
                        {
                            apply_defect_remediation(rep, sym);
                            self.status_banner = Some((
                                true,
                                format!(
                                    "Applied camera-recommended '{}' remediation to active preset!",
                                    sym.title()
                                ),
                            ));
                        }
                    }
                });
        }
    }

    fn draw_troubleshooter_tab(&mut self, ui: &mut egui::Ui) {
        let brand = self.request.brand_spec.clone();

        egui::Frame::NONE
            .fill(CARD_BG)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!(
                        "Non-Confounding Calibration Order for {}",
                        brand.display_name()
                    ))
                    .strong()
                    .color(BAMBU_GREEN),
                );
                for step in recommended_brand_calibration_sequence(&brand) {
                    ui.label(format!("• {}", step));
                }
            });

        ui.add_space(10.0);
        ui.label(
            RichText::new("Interactive Print Defect Troubleshooter (One-Click Preset Remediation)")
                .strong()
                .size(14.5),
        );
        ui.add_space(6.0);

        let mut clicked_remediation: Option<DefectSymptom> = None;
        for sym in DefectSymptom::ALL {
            let diag = diagnose_defect(sym, &brand);
            egui::Frame::NONE
                .fill(CARD_BG)
                .corner_radius(CornerRadius::same(7))
                .inner_margin(10.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&diag.title)
                                .strong()
                                .color(Color32::from_rgb(255, 196, 87)),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Apply Fix to Current Preset").clicked() {
                                clicked_remediation = Some(sym);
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

        if let Some(sym) = clicked_remediation
            && let Some(ref mut rep) = self.report
        {
            apply_defect_remediation(rep, sym);
            self.status_banner = Some((
                true,
                format!(
                    "Applied '{}' remediation into active preset!",
                    sym.title()
                ),
            ));
        }
    }

    fn draw_sync_tab(&mut self, ui: &mut egui::Ui) {
        let dest = self.workspace.destination_dir.clone();
        let bambu = discover_slicer_in(SlicerTarget::BambuStudio, Some(&dest));
        let orca = discover_slicer_in(SlicerTarget::OrcaSlicer, Some(&dest));

        egui::Frame::NONE
            .fill(CARD_BG)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.label(
                    RichText::new("User-Specified Destination Folder (Zero AppData Writes)")
                        .strong()
                        .color(BAMBU_GREEN),
                );
                ui.label(format!("Active Destination Root:   {}", dest.display()));
                ui.label(format!("Bambu Presets Subfolder:   {}", bambu.data_dir.display()));
                ui.label(format!("OrcaSlicer Presets Folder: {}", orca.data_dir.display()));
                ui.label(format!(
                    "Brand Library & Cal Logs:  {}",
                    self.workspace.brands_file().display()
                ));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Change Destination Folder...").clicked()
                        && let Some(picked) = rfd::FileDialog::new().set_directory(&dest).pick_folder()
                    {
                        self.set_destination_folder(picked);
                    }
                    if let Some(ref rep) = self.report.clone() {
                        if ui.button("Export Bambu Presets to Destination").clicked() {
                            match export_presets_to_slicer(rep, SlicerTarget::BambuStudio, Some(&dest)) {
                                Ok(res) => {
                                    self.status_banner = Some((
                                        true,
                                        format!("Exported Bambu presets -> {:?}", res.process_json_paths),
                                    ));
                                }
                                Err(e) => {
                                    self.status_banner =
                                        Some((false, format!("Bambu preset export failed: {}", e)));
                                }
                            }
                        }
                        if ui.button("Export Orca Presets to Destination").clicked() {
                            match export_presets_to_slicer(rep, SlicerTarget::OrcaSlicer, Some(&dest)) {
                                Ok(res) => {
                                    self.status_banner = Some((
                                        true,
                                        format!("Exported Orca presets -> {:?}", res.process_json_paths),
                                    ));
                                }
                                Err(e) => {
                                    self.status_banner =
                                        Some((false, format!("Orca preset export failed: {}", e)));
                                }
                            }
                        }
                    }
                });
            });

        ui.add_space(10.0);

        egui::Frame::NONE
            .fill(CARD_BG)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Native OrcaSlicer Extension & Post-Processing Hook")
                        .strong()
                        .color(BAMBU_GREEN),
                );
                ui.label("1. Export Native OrcaSlicer Tab & Docked Sidebar Plugin into Destination Folder (or pick custom folder):");
                ui.horizontal(|ui| {
                    if ui.button("Export Plugin to Destination Folder").clicked() {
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
                    if ui.button("Export Plugin to Custom Folder...").clicked()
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
                ui.add_space(6.0);
                let exe_str = std::env::current_exe()
                    .map(|p| format!("\"{}\" post-process", p.display()))
                    .unwrap_or_else(|_| "\"printing-assistant.exe\" post-process".into());
                ui.label("2. Bambu Studio & OrcaSlicer G-Code Post-Processing Hook:");
                ui.horizontal(|ui| {
                    ui.code(&exe_str);
                    if ui.button("Copy Hook").clicked() {
                        ui.ctx().copy_text(exe_str);
                        self.status_banner = Some((
                            true,
                            "Copied Post-Processing Script command to clipboard.".into(),
                        ));
                    }
                });
            });
    }
}

fn kv_row(ui: &mut egui::Ui, key: &str, val: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{:<24}", key)).color(Color32::from_gray(165)));
        ui.label(RichText::new(val).strong());
    });
}

fn draw_empty_welcome(ui: &mut egui::Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(55.0);
        ui.label(
            RichText::new("Drop a .3MF or .STL Model Here (or open Tab 4 Calibration Suite / Tab 5 Camera Check)")
                .size(20.0)
                .strong()
                .color(Color32::WHITE),
        );
        ui.add_space(8.0);
        ui.label(
            RichText::new(
                "All outputs save strictly to your chosen Destination Folder (never AppData).\nIncludes High-Yield P1S Calibration Coupons, closed-loop empirical parameter learning, and occasional-still chamber camera inspection.",
            )
            .size(13.5)
            .color(Color32::from_gray(165)),
        );
    });
}

fn configure_dark_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = PANEL_BG;
    visuals.panel_fill = Color32::from_rgb(28, 31, 37);
    visuals.selection.bg_fill = Color32::from_rgb(0, 130, 52);
    ctx.set_visuals(visuals);
}

fn draw_3d_p1s_preview(
    painter: egui::Painter,
    rect: Rect,
    mesh: &TriangleMesh,
    rot: Mat3,
    yaw: f32,
    pitch: f32,
    zoom: f32,
) {
    let mut min_v = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
    let mut max_v = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    let rotated_verts: Vec<Vec3> = mesh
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

    if rotated_verts.is_empty() {
        return;
    }

    let shift = Vec3::new(
        -0.5 * (min_v.x + max_v.x),
        -0.5 * (min_v.y + max_v.y),
        -min_v.z,
    );
    let z_focus = 0.35 * (max_v.z - min_v.z);

    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let scale = (rect.height().min(rect.width()) / 290.0) * zoom;
    let screen_center = rect.center() + Vec2::new(0.0, rect.height() * 0.14);

    let project = |p: Vec3| -> (Pos2, f32) {
        let pz = p.z - z_focus;
        let x1 = p.x * cy - p.y * sy;
        let y1 = p.x * sy + p.y * cy;
        let y2 = y1 * sp - pz * cp;
        let depth = y1 * cp + pz * sp;
        (
            Pos2::new(screen_center.x + x1 * scale, screen_center.y + y2 * scale),
            depth,
        )
    };

    let half_x = P1S_BED_X * 0.5;
    let half_y = P1S_BED_Y * 0.5;
    let grid_stroke = Stroke::new(1.0_f32, Color32::from_gray(46));
    let mut step = -128.0f32;
    while step <= 128.0 {
        let (a, _) = project(Vec3::new(step, -half_y, 0.0));
        let (b, _) = project(Vec3::new(step, half_y, 0.0));
        painter.line_segment([a, b], grid_stroke);
        let (c, _) = project(Vec3::new(-half_x, step, 0.0));
        let (d, _) = project(Vec3::new(half_x, step, 0.0));
        painter.line_segment([c, d], grid_stroke);
        step += 32.0;
    }
    let border_pts = [
        project(Vec3::new(-half_x, -half_y, 0.0)).0,
        project(Vec3::new(half_x, -half_y, 0.0)).0,
        project(Vec3::new(half_x, half_y, 0.0)).0,
        project(Vec3::new(-half_x, half_y, 0.0)).0,
    ];
    for k in 0..4 {
        painter.line_segment(
            [border_pts[k], border_pts[(k + 1) % 4]],
            Stroke::new(1.6_f32, BAMBU_GREEN),
        );
    }

    let cut_pts = vec![
        project(Vec3::new(-half_x, -half_y, 0.0)).0,
        project(Vec3::new(-half_x + P1S_CUTTER_EXCLUSION_X, -half_y, 0.0)).0,
        project(Vec3::new(
            -half_x + P1S_CUTTER_EXCLUSION_X,
            -half_y + P1S_CUTTER_EXCLUSION_Y,
            0.0,
        ))
        .0,
        project(Vec3::new(-half_x, -half_y + P1S_CUTTER_EXCLUSION_Y, 0.0)).0,
    ];
    painter.add(egui::Shape::convex_polygon(
        cut_pts,
        Color32::from_rgba_unmultiplied(235, 78, 68, 70),
        Stroke::new(1.0_f32, OVERHANG_RED),
    ));

    let stride = (mesh.triangles.len() / 8_000).max(1);
    let light_dir = Vec3::new(-0.45, -0.55, 0.70).normalized();
    let sin_45 = 0.7071f32;

    struct DrawTri {
        pts: [Pos2; 3],
        depth: f32,
        fill: Color32,
    }
    let mut draw_list: Vec<DrawTri> = Vec::with_capacity(mesh.triangles.len() / stride + 1);

    for tri in mesh.triangles.iter().step_by(stride) {
        let v0 = rotated_verts[tri[0] as usize].add(shift);
        let v1 = rotated_verts[tri[1] as usize].add(shift);
        let v2 = rotated_verts[tri[2] as usize].add(shift);

        let n = v1.sub(v0).cross(v2.sub(v0)).normalized();
        let (p0, d0) = project(v0);
        let (p1, d1) = project(v1);
        let (p2, d2) = project(v2);

        let avg_z = (v0.z + v1.z + v2.z) / 3.0;
        let is_overhang = avg_z > 0.25 && n.z < -sin_45;
        let shade = (0.35 + 0.65 * n.dot(light_dir).abs()).clamp(0.25, 1.0);

        let fill = if is_overhang {
            Color32::from_rgb(
                (235.0 * shade) as u8,
                (72.0 * shade) as u8,
                (64.0 * shade) as u8,
            )
        } else {
            Color32::from_rgb(
                (45.0 + 145.0 * shade) as u8,
                (65.0 + 160.0 * shade) as u8,
                (55.0 + 145.0 * shade) as u8,
            )
        };

        draw_list.push(DrawTri {
            pts: [p0, p1, p2],
            depth: (d0 + d1 + d2) / 3.0,
            fill,
        });
    }

    draw_list.sort_by(|a, b| b.depth.partial_cmp(&a.depth).unwrap_or(std::cmp::Ordering::Equal));
    let wire_stroke = if stride == 1 && draw_list.len() < 1500 {
        Stroke::new(0.4_f32, Color32::from_rgba_unmultiplied(15, 20, 25, 90))
    } else {
        Stroke::NONE
    };

    for dt in draw_list {
        painter.add(egui::Shape::convex_polygon(
            vec![dt.pts[0], dt.pts[1], dt.pts[2]],
            dt.fill,
            wire_stroke,
        ));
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
            .with_inner_size([1220.0, 820.0])
            .with_min_inner_size([920.0, 620.0])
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

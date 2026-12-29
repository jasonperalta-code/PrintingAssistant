use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use pa_core::{
    AlertSeverity, BuildPlate, CalibrationCouponKind, CornerPaObservation, DefectSymptom,
    EmpiricalTestObservation, FeedRoute, FilamentBrandSpec, FilamentType, OptimizationRequest,
    P1sNozzle, PrintIntent, SlicerTarget, SupportSnapObservation, ThreeMfExportOptions,
    TopSurfaceObservation, WorkspaceSettings, capture_and_evaluate_p1s_still,
    default_brand_for_material, diagnose_defect, evaluate_still_image_file,
    export_presets_to_slicer, export_standalone_filament_preset_file,
    export_standalone_process_preset_file, find_brand_by_id_or_query_in,
    generate_calibration_coupon_3mf, launch_in_slicer, load_full_brand_catalog_in, load_project,
    parse_brand_spec_from_listing_text, post_process_gcode, record_and_apply_calibration_point,
    recommended_brand_calibration_sequence, run_full_optimization, run_standalone_profile_tuning,
    save_custom_brand_spec_in, write_optimized_3mf_with_options,
};
use std::fs;
use std::path::{Path, PathBuf};

/// Bundled native OrcaSlicer plugin source (`orca_plugin/p1s_printing_assistant.py`).
pub const BUNDLED_ORCA_PLUGIN_PY: &str =
    include_str!("../../../orca_plugin/p1s_printing_assistant.py");

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliNozzle {
    #[value(name = "0.2", alias = "0.2s")]
    N02Stainless,
    #[value(name = "0.4s")]
    N04Stainless,
    #[value(name = "0.4", alias = "0.4h")]
    N04Hardened,
    #[value(name = "0.6", alias = "0.6h")]
    N06Hardened,
    #[value(name = "0.8", alias = "0.8h")]
    N08Hardened,
}

impl From<CliNozzle> for P1sNozzle {
    fn from(v: CliNozzle) -> Self {
        match v {
            CliNozzle::N02Stainless => Self::Nozzle02Stainless,
            CliNozzle::N04Stainless => Self::Nozzle04Stainless,
            CliNozzle::N04Hardened => Self::Nozzle04Hardened,
            CliNozzle::N06Hardened => Self::Nozzle06Hardened,
            CliNozzle::N08Hardened => Self::Nozzle08Hardened,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliFilament {
    Pla,
    #[value(name = "pla+", alias = "pla-tough")]
    PlaTough,
    #[value(name = "silk", alias = "pla-silk")]
    PlaSilk,
    Petg,
    Pctg,
    Abs,
    Asa,
    #[value(name = "tpu", alias = "tpu95a")]
    Tpu95A,
    #[value(name = "tpu-soft", alias = "tpu85a")]
    TpuSoft,
}

impl From<CliFilament> for FilamentType {
    fn from(v: CliFilament) -> Self {
        match v {
            CliFilament::Pla => Self::PlaBasic,
            CliFilament::PlaTough => Self::PlaTough,
            CliFilament::PlaSilk => Self::PlaSilk,
            CliFilament::Petg => Self::Petg,
            CliFilament::Pctg => Self::Pctg,
            CliFilament::Abs => Self::Abs,
            CliFilament::Asa => Self::Asa,
            CliFilament::Tpu95A => Self::Tpu95A,
            CliFilament::TpuSoft => Self::TpuSoft,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliPlate {
    TexturedPei,
    SmoothPei,
    Cool,
    Engineering,
}

impl From<CliPlate> for BuildPlate {
    fn from(v: CliPlate) -> Self {
        match v {
            CliPlate::TexturedPei => Self::TexturedPei,
            CliPlate::SmoothPei => Self::SmoothPeiHighTemp,
            CliPlate::Cool => Self::CoolPlateSuperTack,
            CliPlate::Engineering => Self::EngineeringPlate,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliFeed {
    Ams,
    DryerToAms,
    DryerDirect,
}

impl From<CliFeed> for FeedRoute {
    fn from(v: CliFeed) -> Self {
        match v {
            CliFeed::Ams => Self::AmsSlot,
            CliFeed::DryerToAms => Self::CrealityDryerToAms,
            CliFeed::DryerDirect => Self::CrealityDryerDirectBypass,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliIntent {
    Balanced,
    Strength,
    Detail,
    MinimalSupports,
    Draft,
}

impl From<CliIntent> for PrintIntent {
    fn from(v: CliIntent) -> Self {
        match v {
            CliIntent::Balanced => Self::Balanced,
            CliIntent::Strength => Self::StructuralStrength,
            CliIntent::Detail => Self::FineDetailSurface,
            CliIntent::MinimalSupports => Self::MinimalSupports,
            CliIntent::Draft => Self::FastDraft,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliSymptom {
    #[value(name = "undersides", alias = "overhangs")]
    Undersides,
    #[value(name = "tearing", alias = "rippling", alias = "pillowing")]
    Tearing,
    #[value(name = "pinholes", alias = "under-extrusion")]
    Pinholes,
    #[value(name = "pockets", alias = "spaghetti")]
    Pockets,
    #[value(name = "blob", alias = "booger")]
    Blob,
}

impl From<CliSymptom> for DefectSymptom {
    fn from(v: CliSymptom) -> Self {
        match v {
            CliSymptom::Undersides => Self::LooseSupportedUndersidesAndRoughOverhangs,
            CliSymptom::Tearing => Self::TopLayerTearingRipplingPillowing,
            CliSymptom::Pinholes => Self::TopSurfaceUnderExtrusionAndPerimeterPinholes,
            CliSymptom::Pockets => Self::LocalizedBedSidePocketSpaghetti,
            CliSymptom::Blob => Self::MidPrintNozzleBlobNearEdge,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliCoupon {
    Master,
    FlowMatrix,
    SupportRig,
    VolumetricGauge,
}

impl From<CliCoupon> for CalibrationCouponKind {
    fn from(v: CliCoupon) -> Self {
        match v {
            CliCoupon::Master => Self::MasterHighYieldPlate,
            CliCoupon::FlowMatrix => Self::FlowPaTopSurfaceMatrix,
            CliCoupon::SupportRig => Self::CleanSnapSupportAndOverhangRig,
            CliCoupon::VolumetricGauge => Self::VolumetricAndPocketGauge,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliTopObs {
    Smooth,
    Gaps,
    Torn,
    Ridges,
}

impl From<CliTopObs> for TopSurfaceObservation {
    fn from(v: CliTopObs) -> Self {
        match v {
            CliTopObs::Smooth => Self::SmoothFusedIdeal,
            CliTopObs::Gaps => Self::ParallelGapsUnderExtruded,
            CliTopObs::Torn => Self::CenterTornOrRippled,
            CliTopObs::Ridges => Self::OverExtrudedRidges,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliCornerObs {
    Sharp,
    Pinholes,
    Bulging,
}

impl From<CliCornerObs> for CornerPaObservation {
    fn from(v: CliCornerObs) -> Self {
        match v {
            CliCornerObs::Sharp => Self::SharpClean,
            CliCornerObs::Pinholes => Self::TurnaroundPinholes,
            CliCornerObs::Bulging => Self::BulgingCorners,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliSupportObs {
    Untested,
    CleanFlat,
    Welded,
    LooseNoodles,
}

impl From<CliSupportObs> for SupportSnapObservation {
    fn from(v: CliSupportObs) -> Self {
        match v {
            CliSupportObs::Untested => Self::NotTested,
            CliSupportObs::CleanFlat => Self::CleanSnapFlatUnderside,
            CliSupportObs::Welded => Self::WeldedHardToRemove,
            CliSupportObs::LooseNoodles => Self::CleanSnapLooseNoodles,
        }
    }
}

#[derive(Parser, Debug)]
#[command(
    name = "printing-assistant",
    version,
    about = "Brand-adaptable Rust companion for Bambu Studio & OrcaSlicer (Bambu Lab P1S + AMS + Creality Dryer)"
)]
pub struct Cli {
    /// User-specified destination folder for all presets, custom brands, calibration plates, plugins, and camera stills (never `%APPDATA%`)
    #[arg(long, global = true)]
    pub dest_dir: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Launch the lightweight native desktop GUI (default when double-clicked on Windows)
    Gui {
        /// Optional .3mf or .stl model file to open immediately
        input: Option<PathBuf>,
    },
    /// Persist a new user-specified destination folder (replaces AppData for all outputs)
    SetDestination {
        /// Target folder path for presets, brand profiles, calibration logs, and camera stills
        folder: PathBuf,
    },
    /// Analyze a .3mf or .stl model, adapt to brand filament specs, optimize orientation/angle & P1S settings
    Optimize {
        /// Input .3mf or .stl model path
        input: PathBuf,
        /// Write optimized .3mf with applied P1S bed rotation and embedded settings
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Installed Bambu Lab P1S nozzle
        #[arg(short, long, value_enum, default_value = "0.4")]
        nozzle: CliNozzle,
        /// Brand profile ID or name (e.g. `creality-ender-petg`, `bambu-petg-hf`, `esun-pla-plus`)
        #[arg(short, long)]
        brand: Option<String>,
        /// Paste raw Amazon/store listing title or spool sticker specs
        #[arg(long)]
        spec_text: Option<String>,
        /// Path to a custom brand specification JSON file
        #[arg(long)]
        brand_json: Option<PathBuf>,
        /// Save parsed `--spec-text` or `--brand-json` into your destination folder's brand catalog
        #[arg(long)]
        save_brand: bool,
        /// Generic filament family fallback (used when `--brand` / `--spec-text` is omitted)
        #[arg(short, long, value_enum)]
        filament: Option<CliFilament>,
        /// Optional explicit layer height override in mm (e.g. `0.24`, `0.20`, `0.16`)
        #[arg(long)]
        layer_height: Option<f32>,
        /// P1S Build Plate surface
        #[arg(short, long, value_enum, default_value = "textured-pei")]
        plate: CliPlate,
        /// Spool feeding path (AMS vs Creality Filament Dryer)
        #[arg(long, value_enum, default_value = "ams")]
        feed: CliFeed,
        /// Optimization goal
        #[arg(short, long, value_enum, default_value = "balanced")]
        intent: CliIntent,
        /// Preserve imported build-plate orientation/layout inside .3mf (only embed print & filament settings)
        #[arg(long)]
        keep_orientation: bool,
        /// Write standalone Filament Profile JSON to a specific file path
        #[arg(long)]
        filament_out: Option<PathBuf>,
        /// Write standalone Print Settings (Process) JSON to a specific file path
        #[arg(long)]
        process_out: Option<PathBuf>,
        /// Export optimized process & filament presets for Bambu Studio into your destination folder
        #[arg(long)]
        export_bambu: bool,
        /// Export optimized process & filament presets for OrcaSlicer into your destination folder
        #[arg(long)]
        export_orca: bool,
        /// Optional explicit preset export directory override
        #[arg(long)]
        preset_dir: Option<PathBuf>,
        /// Launch the optimized .3mf directly in Bambu Studio
        #[arg(long)]
        open_bambu: bool,
        /// Launch the optimized .3mf directly in OrcaSlicer
        #[arg(long)]
        open_orca: bool,
        /// Output machine-readable JSON report
        #[arg(long)]
        json: bool,
    },
    /// Tune and export standalone Filament Profiles & Print Settings without loading any 3D model
    ExportProfiles {
        /// Installed Bambu Lab P1S nozzle
        #[arg(short, long, value_enum, default_value = "0.4")]
        nozzle: CliNozzle,
        /// Brand profile ID or query (e.g. `creality-ender-petg`, `bambu-petg-hf`, `esun-pla-plus`)
        #[arg(short, long)]
        brand: Option<String>,
        /// Paste raw Amazon/store listing title or spool sticker specs
        #[arg(long)]
        spec_text: Option<String>,
        /// Path to a custom brand specification JSON file
        #[arg(long)]
        brand_json: Option<PathBuf>,
        /// Save parsed `--spec-text` or `--brand-json` into your destination folder's brand catalog
        #[arg(long)]
        save_brand: bool,
        /// Generic filament family fallback
        #[arg(short, long, value_enum)]
        filament: Option<CliFilament>,
        /// Optional explicit layer height override in mm (e.g. `0.24`, `0.20`, `0.16`)
        #[arg(long)]
        layer_height: Option<f32>,
        /// P1S Build Plate surface
        #[arg(short, long, value_enum, default_value = "textured-pei")]
        plate: CliPlate,
        /// Spool feeding path (AMS vs Creality Filament Dryer)
        #[arg(long, value_enum, default_value = "ams")]
        feed: CliFeed,
        /// Optimization goal
        #[arg(short, long, value_enum, default_value = "balanced")]
        intent: CliIntent,
        /// Write standalone Filament Profile JSON to a specific file path
        #[arg(long)]
        filament_out: Option<PathBuf>,
        /// Write standalone Print Settings (Process) JSON to a specific file path
        #[arg(long)]
        process_out: Option<PathBuf>,
        /// Export standalone presets into Bambu Studio folder inside your destination directory
        #[arg(long)]
        export_bambu: bool,
        /// Export standalone presets into OrcaSlicer folder inside your destination directory
        #[arg(long)]
        export_orca: bool,
    },
    /// Generate High-Yield, minimal-filament P1S Calibration Suite `.3mf` test coupons
    CalibrateGenerate {
        /// Which high-yield calibration coupon (or all-in-one master plate) to generate
        #[arg(short, long, value_enum, default_value = "master")]
        coupon: CliCoupon,
        /// Brand ID or query
        #[arg(short, long, default_value = "creality-ender-petg")]
        brand: String,
        /// Installed Bambu Lab P1S nozzle
        #[arg(short, long, value_enum, default_value = "0.4")]
        nozzle: CliNozzle,
        /// Optional explicit layer height override
        #[arg(long)]
        layer_height: Option<f32>,
        /// Open generated `.3mf` directly in Bambu Studio
        #[arg(long)]
        open_bambu: bool,
        /// Open generated `.3mf` directly in OrcaSlicer
        #[arg(long)]
        open_orca: bool,
    },
    /// Record real-world empirical test observations from a calibration coupon to update tool parameters
    CalibrateRecord {
        /// Brand ID or query to update
        #[arg(short, long, default_value = "creality-ender-petg")]
        brand: String,
        /// Nozzle diameter used during the test (`mm`)
        #[arg(long, default_value_t = 0.4)]
        nozzle_mm: f32,
        /// Layer height used during the test (`mm`)
        #[arg(long, default_value_t = 0.20)]
        layer_height: f32,
        /// Observed top-surface line fusion quality
        #[arg(long, value_enum, default_value = "smooth")]
        top_surface: CliTopObs,
        /// Observed corner sharpness / perimeter turnaround pinholes (Pressure Advance)
        #[arg(long, value_enum, default_value = "sharp")]
        corners: CliCornerObs,
        /// Observed support interface snap-off & underside quality
        #[arg(long, value_enum, default_value = "untested")]
        support_snap: CliSupportObs,
        /// Direct measured Max Volumetric Speed (`mm³/s`) before matte/under-extrusion onset
        #[arg(long)]
        mvs: Option<f32>,
        /// Linear speed (`mm/s`) where glossy walls began turning matte/rough
        #[arg(long)]
        matte_speed: Option<f32>,
        /// Caliper reading on the 20.00 mm X boss
        #[arg(long)]
        caliper_x: Option<f32>,
        /// Caliper reading on the 20.00 mm Y boss
        #[arg(long)]
        caliper_y: Option<f32>,
        /// Flag if stringing or nozzle blobs occurred despite a dried spool
        #[arg(long)]
        stringing: bool,
        /// Optional operator notes
        #[arg(long, default_value = "")]
        notes: String,
    },
    /// Grab ONE occasional P1S chamber camera still (never continuous video!) or inspect a saved snapshot against important model structures
    CameraCheck {
        /// Bambu Lab P1S LAN IP address (for live single-frame port 6000 snapshot)
        #[arg(long)]
        ip: Option<String>,
        /// 8-character P1S LAN Access Code (from P1S screen -> WLAN)
        #[arg(long)]
        access_code: Option<String>,
        /// Or evaluate an existing saved still image (`.jpg` / `.png`) instead of connecting over LAN
        #[arg(long)]
        image: Option<PathBuf>,
        /// Optional `.3mf` or `.stl` model being printed so structure ROIs match its geometry
        #[arg(short, long)]
        model: Option<PathBuf>,
        /// Filament brand ID being printed
        #[arg(short, long, default_value = "creality-ender-petg")]
        brand: String,
        /// Approximate print progress percentage (`0..100`)
        #[arg(long)]
        progress: Option<u8>,
        /// Output machine-readable JSON evaluation
        #[arg(long)]
        json: bool,
    },
    /// List all built-in and user-saved filament brand specifications
    ListBrands,
    /// Diagnose P1S print defects & view the non-confounding calibration order for a specific filament brand
    Diagnose {
        #[arg(short, long, default_value = "creality-ender-petg")]
        brand: String,
        #[arg(short, long, value_enum)]
        symptom: Option<CliSymptom>,
    },
    /// G-code post-processing hook for Bambu Studio & OrcaSlicer ("Process -> Others -> Post-processing scripts")
    PostProcess {
        gcode: PathBuf,
        #[arg(long, default_value_t = true)]
        enforce_p1s_safety: bool,
    },
    /// Export the native OrcaSlicer tab & dock-panel extension into your user-specified destination folder
    InstallOrcaPlugin {
        /// Optional explicit target `orca_plugins` directory override
        #[arg(long)]
        plugins_dir: Option<PathBuf>,
    },
}

pub fn install_orca_plugin_to(plugins_root: Option<&Path>, dest_dir: Option<&Path>) -> Result<PathBuf> {
    let root = match plugins_root {
        Some(p) => p.to_path_buf(),
        None => WorkspaceSettings::load()
            .with_override_dir(dest_dir)
            .orca_plugins_dir(),
    };
    let target_dir = root.join("p1s_printing_assistant");
    fs::create_dir_all(&target_dir)
        .with_context(|| format!("Failed creating plugin folder {}", target_dir.display()))?;
    let entry_file = target_dir.join("p1s_printing_assistant.py");
    fs::write(&entry_file, BUNDLED_ORCA_PLUGIN_PY)
        .with_context(|| format!("Failed writing {}", entry_file.display()))?;
    Ok(entry_file)
}

fn resolve_cli_brand_spec(
    brand: Option<&str>,
    spec_text: Option<&str>,
    brand_json: Option<&Path>,
    filament: Option<CliFilament>,
    save_brand: bool,
    dest_dir: Option<&Path>,
) -> Result<FilamentBrandSpec> {
    let resolved = if let Some(json_path) = brand_json {
        let raw = fs::read_to_string(json_path)
            .with_context(|| format!("Failed reading brand spec JSON {}", json_path.display()))?;
        serde_json::from_str::<FilamentBrandSpec>(&raw)
            .context("Invalid FilamentBrandSpec JSON schema")?
    } else if let Some(text) = spec_text {
        parse_brand_spec_from_listing_text(text)
    } else if let Some(q) = brand {
        match find_brand_by_id_or_query_in(q, dest_dir) {
            Some(found) => found,
            None => parse_brand_spec_from_listing_text(q),
        }
    } else if let Some(mat) = filament {
        default_brand_for_material(mat.into())
    } else {
        find_brand_by_id_or_query_in("creality-ender-petg", dest_dir)
            .unwrap_or_else(|| default_brand_for_material(FilamentType::Petg))
    };

    if save_brand {
        let saved_to = save_custom_brand_spec_in(&resolved, dest_dir)?;
        eprintln!(
            "Saved brand profile '{}' ({}) to {}",
            resolved.display_name(),
            resolved.id,
            saved_to.display()
        );
    }
    Ok(resolved)
}

pub fn run_cli_command(cmd: Commands, global_dest_dir: Option<&Path>) -> Result<Option<Option<PathBuf>>> {
    if let Some(d) = global_dest_dir {
        let mut ws = WorkspaceSettings::load();
        ws.destination_dir = d.to_path_buf();
        let _ = ws.save();
    }

    match cmd {
        Commands::Gui { input } => Ok(Some(input)),
        Commands::SetDestination { folder } => {
            fs::create_dir_all(&folder)
                .with_context(|| format!("Failed creating destination folder {}", folder.display()))?;
            let mut ws = WorkspaceSettings::load();
            ws.destination_dir = folder.clone();
            let cfg_file = ws.save()?;
            println!(
                "Updated destination folder to:\n  {}\n(Saved portable workspace config at {})",
                folder.display(),
                cfg_file.display()
            );
            Ok(None)
        }
        Commands::Optimize {
            input,
            output,
            nozzle,
            brand,
            spec_text,
            brand_json,
            save_brand,
            filament,
            layer_height,
            plate,
            feed,
            intent,
            keep_orientation,
            filament_out,
            process_out,
            export_bambu,
            export_orca,
            preset_dir,
            open_bambu,
            open_orca,
            json,
        } => {
            let project = load_project(&input)?;
            let brand_spec = resolve_cli_brand_spec(
                brand.as_deref(),
                spec_text.as_deref(),
                brand_json.as_deref(),
                filament,
                save_brand,
                global_dest_dir,
            )?;
            let req = OptimizationRequest {
                nozzle: nozzle.into(),
                build_plate: plate.into(),
                brand_spec,
                feed_route: feed.into(),
                intent: intent.into(),
                layer_height_override_mm: layer_height,
            };
            let report = run_full_optimization(&project.mesh, &req);

            let effective_preset_root = preset_dir.as_deref().or(global_dest_dir);

            let out_3mf = if output.is_some() || open_bambu || open_orca {
                let target_path = output.unwrap_or_else(|| {
                    let ws = WorkspaceSettings::load().with_override_dir(global_dest_dir);
                    let _ = fs::create_dir_all(&ws.destination_dir);
                    let stem = input
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("model");
                    ws.destination_dir
                        .join(format!("{}_P1S_optimized.3mf", stem))
                });
                if let Some(parent) = target_path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let export_opts = ThreeMfExportOptions {
                    source_path: Some(&input),
                    modify_orientation: !keep_orientation,
                    rotation: report.best_orientation.rotation,
                    parts: Some(&project.parts),
                    include_process_settings: true,
                    include_filament_profile: true,
                    report: Some(&report),
                };
                write_optimized_3mf_with_options(&target_path, &project.mesh, &export_opts)?;
                Some(target_path)
            } else {
                None
            };

            if let Some(ref f_out) = filament_out {
                let saved = export_standalone_filament_preset_file(&report, f_out)?;
                if !json {
                    println!("Exported standalone Filament Profile -> {}", saved.display());
                }
            }
            if let Some(ref p_out) = process_out {
                let saved = export_standalone_process_preset_file(&report, p_out)?;
                if !json {
                    println!("Exported standalone Print Settings -> {}", saved.display());
                }
            }
            if export_bambu {
                let exported = export_presets_to_slicer(
                    &report,
                    SlicerTarget::BambuStudio,
                    effective_preset_root,
                )?;
                if !json {
                    println!(
                        "Exported Bambu Studio presets -> {:?}",
                        exported.process_json_paths
                    );
                }
            }
            if export_orca {
                let exported = export_presets_to_slicer(
                    &report,
                    SlicerTarget::OrcaSlicer,
                    effective_preset_root,
                )?;
                if !json {
                    println!(
                        "Exported OrcaSlicer presets -> {:?}",
                        exported.process_json_paths
                    );
                }
            }

            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                print_human_report(&report, out_3mf.as_deref());
            }

            if let Some(ref path) = out_3mf {
                if open_bambu {
                    let exe = launch_in_slicer(SlicerTarget::BambuStudio, path)?;
                    if !json {
                        println!(
                            "Launched Bambu Studio ({}) with {}",
                            exe.display(),
                            path.display()
                        );
                    }
                }
                if open_orca {
                    let exe = launch_in_slicer(SlicerTarget::OrcaSlicer, path)?;
                    if !json {
                        println!(
                            "Launched OrcaSlicer ({}) with {}",
                            exe.display(),
                            path.display()
                        );
                    }
                }
            }

            Ok(None)
        }
        Commands::ExportProfiles {
            nozzle,
            brand,
            spec_text,
            brand_json,
            save_brand,
            filament,
            layer_height,
            plate,
            feed,
            intent,
            filament_out,
            process_out,
            export_bambu,
            export_orca,
        } => {
            let brand_spec = resolve_cli_brand_spec(
                brand.as_deref(),
                spec_text.as_deref(),
                brand_json.as_deref(),
                filament,
                save_brand,
                global_dest_dir,
            )?;
            let req = OptimizationRequest {
                nozzle: nozzle.into(),
                build_plate: plate.into(),
                brand_spec,
                feed_route: feed.into(),
                intent: intent.into(),
                layer_height_override_mm: layer_height,
            };
            let report = run_standalone_profile_tuning(&req);

            let mut any_written = false;
            if let Some(ref f_out) = filament_out {
                let saved = export_standalone_filament_preset_file(&report, f_out)?;
                println!("Exported standalone Filament Profile -> {}", saved.display());
                any_written = true;
            }
            if let Some(ref p_out) = process_out {
                let saved = export_standalone_process_preset_file(&report, p_out)?;
                println!("Exported standalone Print Settings -> {}", saved.display());
                any_written = true;
            }
            if export_bambu || (!any_written && !export_orca) {
                let exported =
                    export_presets_to_slicer(&report, SlicerTarget::BambuStudio, global_dest_dir)?;
                println!(
                    "Exported Bambu Studio Filament & Print Settings -> {:?} + {:?}",
                    exported.filament_json_paths, exported.process_json_paths
                );
            }
            if export_orca {
                let exported =
                    export_presets_to_slicer(&report, SlicerTarget::OrcaSlicer, global_dest_dir)?;
                println!(
                    "Exported OrcaSlicer Filament & Print Settings -> {:?} + {:?}",
                    exported.filament_json_paths, exported.process_json_paths
                );
            }
            Ok(None)
        }
        Commands::CalibrateGenerate {
            coupon,
            brand,
            nozzle,
            layer_height,
            open_bambu,
            open_orca,
        } => {
            let brand_spec = find_brand_by_id_or_query_in(&brand, global_dest_dir)
                .unwrap_or_else(|| parse_brand_spec_from_listing_text(&brand));
            let req = OptimizationRequest {
                nozzle: nozzle.into(),
                build_plate: BuildPlate::TexturedPei,
                brand_spec,
                feed_route: FeedRoute::CrealityDryerToAms,
                intent: PrintIntent::Balanced,
                layer_height_override_mm: layer_height,
            };
            let generated =
                generate_calibration_coupon_3mf(coupon.into(), &req, global_dest_dir)?;
            println!("======================================================================");
            println!("  Generated High-Yield P1S Calibration 3MF: {}", generated.kind.label());
            println!("======================================================================");
            println!("Output File:      {}", generated.output_3mf_path.display());
            println!(
                "Material & Time:  ~{:.1} g filament | ~{:.0} minutes on Bambu Lab P1S",
                generated.estimated_grams, generated.estimated_minutes
            );
            println!("What to Measure After Printing:");
            for step in &generated.inspection_guide {
                println!("  • {}", step);
            }
            println!("Then run `printing-assistant calibrate-record --brand {} ...` to feed results back into the optimizer!", req.brand_spec.id);
            if open_bambu {
                let _ = launch_in_slicer(SlicerTarget::BambuStudio, &generated.output_3mf_path)?;
            }
            if open_orca {
                let _ = launch_in_slicer(SlicerTarget::OrcaSlicer, &generated.output_3mf_path)?;
            }
            Ok(None)
        }
        Commands::CalibrateRecord {
            brand,
            nozzle_mm,
            layer_height,
            top_surface,
            corners,
            support_snap,
            mvs,
            matte_speed,
            caliper_x,
            caliper_y,
            stringing,
            notes,
        } => {
            let brand_spec = find_brand_by_id_or_query_in(&brand, global_dest_dir)
                .unwrap_or_else(|| parse_brand_spec_from_listing_text(&brand));
            let obs = EmpiricalTestObservation {
                nozzle_diameter_mm: nozzle_mm,
                layer_height_mm: layer_height,
                top_surface: top_surface.into(),
                corner_pa: corners.into(),
                support_snap: support_snap.into(),
                measured_max_volumetric_mm3s: mvs,
                measured_matte_onset_speed_mms: matte_speed,
                measured_20mm_x: caliper_x,
                measured_20mm_y: caliper_y,
                stringing_or_blobs_after_drying: stringing,
                notes,
            };
            let res = record_and_apply_calibration_point(&brand_spec, &obs, global_dest_dir)?;
            println!(
                "Updated Brand Parameters for '{}' (Sample #{}):",
                res.updated_brand.display_name(),
                res.updated_brand.calibration_data_points
            );
            for adj in &res.adjustments {
                println!("  • {}", adj);
            }
            println!("Saved Brand Catalog: {}", res.saved_brand_path.display());
            println!("Saved Empirical Log: {}", res.saved_log_path.display());
            Ok(None)
        }
        Commands::CameraCheck {
            ip,
            access_code,
            image,
            model,
            brand,
            progress,
            json,
        } => {
            let brand_spec = find_brand_by_id_or_query_in(&brand, global_dest_dir)
                .unwrap_or_else(|| parse_brand_spec_from_listing_text(&brand));
            let model_analysis = if let Some(ref m_path) = model {
                let proj = load_project(m_path)?;
                let rep = run_full_optimization(
                    &proj.mesh,
                    &OptimizationRequest {
                        brand_spec: brand_spec.clone(),
                        ..OptimizationRequest::default()
                    },
                );
                Some(rep.best_orientation.analysis)
            } else {
                None
            };

            let eval = if let Some(ref img_path) = image {
                evaluate_still_image_file(
                    img_path,
                    model_analysis.as_ref(),
                    &brand_spec,
                    progress,
                )?
            } else {
                let ws = WorkspaceSettings::load().with_override_dir(global_dest_dir);
                let eff_ip = ip.unwrap_or(ws.p1s_lan_ip);
                let eff_code = access_code.unwrap_or(ws.p1s_access_code);
                capture_and_evaluate_p1s_still(
                    &eff_ip,
                    &eff_code,
                    model_analysis.as_ref(),
                    &brand_spec,
                    progress,
                    true,
                    global_dest_dir,
                )?
            };

            if json {
                println!("{}", serde_json::to_string_pretty(&eval)?);
            } else {
                println!("======================================================================");
                println!("  Occasional Camera Still Structure Evaluation — {}", eval.source_description);
                println!("======================================================================");
                println!(
                    "Still Resolution: {}×{} | Brightness: {:.1}/255 ({})",
                    eval.frame_dimensions[0],
                    eval.frame_dimensions[1],
                    eval.mean_luma,
                    if eval.chamber_lighting_ok { "Lighting OK" } else { "TOO DARK - Enable Chamber LED" }
                );
                if let Some(ref saved) = eval.saved_still_path {
                    println!("Saved Still:      {}", saved.display());
                }
                println!("----------------------------------------------------------------------");
                for s in &eval.inspected_structures {
                    println!(
                        "[{}] {:<54} Score: {:.0}/100 ({})",
                        if s.healthy { "OK  " } else { "WARN" },
                        s.label,
                        s.health_score,
                        s.metric_detail
                    );
                }
                println!("----------------------------------------------------------------------");
                println!("Profile Performance Suggestions:");
                for sug in &eval.suggestions {
                    println!("  • {}", sug);
                }
            }
            Ok(None)
        }
        Commands::ListBrands => {
            let catalog = load_full_brand_catalog_in(global_dest_dir);
            println!(
                "{:<26} | {:<28} | {:<10} | {:<9} | {:<8} | {:<6} | Base Slicer Preset",
                "Brand ID", "Brand & Line", "Nozzle °C", "MVS 0.4mm", "Density", "CalPts"
            );
            println!("{}", "-".repeat(120));
            for b in catalog {
                println!(
                    "{:<26} | {:<28} | {:>3}-{:<3}°C  | {:>5.1} mm³ | {:.2} g/cc | {:>6} | {}",
                    b.id,
                    b.display_name(),
                    b.datasheet_nozzle_temp_c[0],
                    b.datasheet_nozzle_temp_c[1],
                    b.max_volumetric_speed_04mm,
                    b.density_g_cm3,
                    b.calibration_data_points,
                    b.base_slicer_preset
                );
            }
            Ok(None)
        }
        Commands::Diagnose { brand, symptom } => {
            let Some(spec) = find_brand_by_id_or_query_in(&brand, global_dest_dir)
                .or_else(|| Some(parse_brand_spec_from_listing_text(&brand)))
            else {
                bail!("Could not resolve brand '{}'", brand);
            };
            println!("======================================================================");
            println!(
                "  P1S Brand Calibration & Defect Troubleshooter — {}",
                spec.display_name()
            );
            println!("======================================================================");
            println!("Recommended Dial-In Order (Prevents Confounding Variables):");
            for step in recommended_brand_calibration_sequence(&spec) {
                println!("  • {}", step);
            }
            println!("----------------------------------------------------------------------");
            let symptoms: Vec<DefectSymptom> = match symptom {
                Some(s) => vec![s.into()],
                None => DefectSymptom::ALL.to_vec(),
            };
            for sym in symptoms {
                let diag = diagnose_defect(sym, &spec);
                println!("DEFECT: {}", diag.title);
                println!("  Root Cause: {}", diag.root_cause);
                for (i, fix) in diag.step_by_step_fixes.iter().enumerate() {
                    println!("  {}. {}", i + 1, fix);
                }
                println!("  Fast Test:  {}", diag.verification_test);
                println!("----------------------------------------------------------------------");
            }
            Ok(None)
        }
        Commands::PostProcess {
            gcode,
            enforce_p1s_safety,
        } => {
            let res = post_process_gcode(&gcode, enforce_p1s_safety)?;
            eprintln!(
                "[PrintingAssistant] Audited G-code {} (material: {:?}, clamped Aux fan cmds: {})",
                res.gcode_path.display(),
                res.detected_filament,
                res.aux_fan_commands_clamped
            );
            for w in &res.warnings {
                eprintln!("[PrintingAssistant WARNING] {}", w);
            }
            Ok(None)
        }
        Commands::InstallOrcaPlugin { plugins_dir } => {
            let installed = install_orca_plugin_to(plugins_dir.as_deref(), global_dest_dir)?;
            println!(
                "Exported native OrcaSlicer plugin to:\n  {}\n(Import or point OrcaSlicer Plugins to this user-specified folder!)",
                installed.display()
            );
            Ok(None)
        }
    }
}

fn print_human_report(report: &pa_core::OptimizationReport, written_3mf: Option<&Path>) {
    let b = &report.request.brand_spec;
    println!("======================================================================");
    println!("  PrintingAssistant — Bambu Lab P1S Brand-Adaptive Slicer Optimizer");
    println!("======================================================================");
    println!(
        "Model:             {} ({} tris, {:.1} cm³)",
        report.model_name,
        report.best_orientation.analysis.triangle_count,
        report.best_orientation.analysis.volume_mm3 / 1000.0
    );
    println!(
        "Filament Brand:    {} [{}] (Density {:.2} g/cm³, Base: '{}', CalPts: {})",
        b.display_name(),
        b.speed_grade.label(),
        b.density_g_cm3,
        b.base_slicer_preset,
        b.calibration_data_points
    );
    println!(
        "P1S Hardware:      {} | {} | {}",
        report.request.nozzle.label(),
        report.request.build_plate.label(),
        report.dryer_plan.effective_route.label()
    );
    println!(
        "Ideal Nozzle:      {} — {}",
        report.recommended_nozzle.label(),
        report.nozzle_recommendation_reason
    );
    println!("----------------------------------------------------------------------");
    println!(
        "Best Orientation:  {} (Score: {:.1}/100)",
        report.best_orientation.label, report.best_orientation.total_score
    );
    println!(
        "Euler Rotation:    Rx {:.1}°, Ry {:.1}°, Rz {:.1}° (Printing Tilt: {:.1}°)",
        report.best_orientation.euler_deg[0],
        report.best_orientation.euler_deg[1],
        report.best_orientation.euler_deg[2],
        report.best_orientation.printing_angle_deg
    );
    println!(
        "Overhangs (>45°):  {:.0} mm² -> {:.0} mm² ({:+.1}% reduction)",
        report.imported_orientation.analysis.overhang_area_45_mm2,
        report.best_orientation.analysis.overhang_area_45_mm2,
        report.overhang_reduction_percent
    );
    println!(
        "PEI Bed Contact:   {:.0} mm² | Flat Roof: {:.0} mm² | Bounding Box: {:.1} x {:.1} x {:.1} mm",
        report.best_orientation.analysis.bed_contact_area_mm2,
        report.best_orientation.analysis.flat_top_surface_area_mm2,
        report.best_orientation.analysis.bbox_size_mm[0],
        report.best_orientation.analysis.bbox_size_mm[1],
        report.best_orientation.analysis.bbox_size_mm[2]
    );
    println!(
        "P1S Estimate:      ~{:.0} min | ~{:.1} g filament",
        report.estimated_print_time_minutes, report.estimated_filament_grams
    );
    println!("----------------------------------------------------------------------");
    let p = &report.process;
    let f = &report.filament_preset;
    println!(
        "Process Foundation: Layer {:.2} mm (L1 {:.2} mm @ {:.2} mm width) | {} walls | {} top shells ({})",
        p.layer_height_mm,
        p.initial_layer_height_mm,
        p.initial_layer_line_width_mm,
        p.wall_loops,
        p.top_shell_layers,
        p.top_surface_pattern
    );
    println!(
        "Infill & Speeds:   {}% {} | L1 {} mm/s | Outer {} | Inner {} | Solid {} | Top {} | Bridge {} mm/s (flow {:.2})",
        p.sparse_infill_density_percent,
        p.sparse_infill_pattern,
        p.initial_layer_speed_mms,
        p.outer_wall_speed_mms,
        p.inner_wall_speed_mms,
        p.internal_solid_infill_speed_mms,
        p.top_surface_speed_mms,
        p.bridge_speed_mms,
        p.bridge_flow
    );
    println!(
        "Supports & Brim:   {} ({} / {}) | Top Z {:.2} mm, Btm Z {:.2} mm, {}x {} @ {:.2} mm spacing, XY {:.2} mm | Model Brim: {}",
        if p.enable_support { "ON" } else { "OFF" },
        p.support_type,
        p.support_style,
        p.support_top_z_distance_mm,
        p.support_bottom_z_distance_mm,
        p.support_interface_top_layers,
        p.support_interface_pattern,
        p.support_interface_spacing_mm,
        p.support_object_xy_distance_mm,
        p.brim_type
    );
    if let Some(ref ams_if) = p.ams_dissimilar_interface {
        println!("AMS Zero-Scar Tip: {}", ams_if.summary);
    }
    println!(
        "Brand Thermal/Fan: Nozzle {}°C (L1 {}°C) | Bed {}°C (L1 {}°C) | Flow {:.3} | MVS {:.1} mm³/s | Fan {}%({}s)-{}%({}s), OH {}%, Aux {}%",
        f.nozzle_temp_c,
        f.nozzle_temp_initial_c,
        f.bed_temp_c,
        f.bed_temp_initial_c,
        f.flow_ratio,
        f.max_volumetric_speed_mm3s,
        f.fan_min_percent,
        f.fan_min_layer_time_s,
        f.fan_max_percent,
        f.fan_max_layer_time_s,
        f.overhang_fan_percent,
        f.p1s_aux_fan_percent
    );
    println!(
        "Creality Dryer:    {}-{}°C for {:.0}-{:.0}h (Target <= {}% RH) | Enclosure: {}",
        b.drying_temp_c[0],
        b.drying_temp_c[1],
        b.drying_hours[0],
        b.drying_hours[1],
        report.dryer_plan.target_rh_percent,
        f.enclosure_venting_advice
    );
    println!("----------------------------------------------------------------------");
    for item in &report.checklist {
        let tag = match item.severity {
            AlertSeverity::CriticalInterlock => "[CRITICAL]",
            AlertSeverity::Warning => "[WARNING] ",
            AlertSeverity::Info => "[INFO]    ",
        };
        println!("{} {}: {}", tag, item.title, item.detail);
    }
    if let Some(p) = written_3mf {
        println!("----------------------------------------------------------------------");
        println!("Saved Optimized 3MF: {}", p.display());
    }
    println!("======================================================================");
}

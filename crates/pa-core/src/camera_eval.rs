use crate::brand_specs::FilamentBrandSpec;
use crate::diagnostics::DefectSymptom;
use crate::mesh::MeshAnalysis;
use crate::workspace::WorkspaceSettings;
use anyhow::{Context, Result, bail};
use image::imageops::FilterType;
use native_tls::{Protocol, TlsConnector};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Maximum JPEG frame size accepted from P1S port 6000 (`4 MiB` hard cap protects memory).
const MAX_STILL_JPEG_BYTES: usize = 4 * 1024 * 1024;
/// Compact working luminance resolution (`320 × 180` = 57.6 KB RAM!) for ultra-fast structure evaluation.
const EVAL_W: u32 = 320;
const EVAL_H: u32 = 180;

/// Important structural zones of the 3D model evaluated in occasional chamber camera stills.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CriticalModelStructure {
    FirstLayerBaseAndPockets,
    WideFlatTopSurfaceCenterVsBorder,
    PlateEdgeBlobAndCornerLift,
    OverhangHooksAndSupportInterfaces,
}

impl CriticalModelStructure {
    pub fn label(self) -> &'static str {
        match self {
            Self::FirstLayerBaseAndPockets => "Layer-1 Bed Base, Corners & Recessed Pockets",
            Self::WideFlatTopSurfaceCenterVsBorder => {
                "Wide Flat Roof (Center Runway vs Smooth Perimeter Border)"
            }
            Self::PlateEdgeBlobAndCornerLift => "Outer Plate Edge Nozzle-Blob ('Booger') & Corner Lift Zone",
            Self::OverhangHooksAndSupportInterfaces => {
                "Steep Overhang Hooks, Bridges & Support Interface Zone"
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StructureInspectionScore {
    pub structure: CriticalModelStructure,
    pub label: String,
    /// Normalized `[x0, y0, x1, y1]` ROI (`0.0..1.0`) inspected on the still frame.
    pub roi_norm: [f32; 4],
    /// `0..100` health score (`>= 75` healthy, `50..74` watch, `< 50` defect warning).
    pub health_score: f32,
    pub metric_detail: String,
    pub healthy: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CameraStructureEvaluation {
    pub source_description: String,
    pub saved_still_path: Option<PathBuf>,
    pub frame_dimensions: [u32; 2],
    pub print_progress_pct: Option<u8>,
    pub mean_luma: f32,
    pub chamber_lighting_ok: bool,
    pub center_to_border_roughness_ratio: f32,
    pub max_isolated_clump_sigma: f32,
    pub chaotic_strand_score: f32,
    pub inspected_structures: Vec<StructureInspectionScore>,
    pub suggestions: Vec<String>,
    /// Optional best-matching `DefectSymptom` for 1-click closed-loop profile remediation!
    pub suggested_remediation: Option<DefectSymptom>,
}

/// Connects briefly to a Bambu Lab P1S over LAN (`<ip>:6000` TLS), grabs **ONE single JPEG still**,
/// and immediately disconnects so zero continuous video stream, background threads, or RAM buffers remain open!
pub fn capture_p1s_single_chamber_still(
    printer_ip: &str,
    access_code: &str,
    timeout: Duration,
) -> Result<Vec<u8>> {
    let ip = printer_ip.trim();
    let code = access_code.trim();
    if ip.is_empty() || code.is_empty() {
        bail!("Both P1S LAN IP address and 8-character LAN Access Code are required.");
    }

    let addr_str = if ip.contains(':') {
        ip.to_string()
    } else {
        format!("{}:6000", ip)
    };
    let sock_addr = addr_str
        .to_socket_addrs()
        .with_context(|| format!("Invalid P1S address '{}'", addr_str))?
        .next()
        .with_context(|| format!("Could not resolve P1S address '{}'", addr_str))?;

    let tcp = TcpStream::connect_timeout(&sock_addr, timeout)
        .with_context(|| format!("Timed out connecting to Bambu P1S camera at {}", sock_addr))?;
    tcp.set_read_timeout(Some(timeout))?;
    tcp.set_write_timeout(Some(timeout))?;

    // Bambu P1S chamber camera uses a self-signed certificate and prefers TLS 1.2
    let connector = TlsConnector::builder()
        .danger_accept_invalid_certs(true)
        .danger_accept_invalid_hostnames(true)
        .max_protocol_version(Some(Protocol::Tlsv12))
        .build()
        .context("Failed initializing TLS 1.2 connector for P1S camera")?;

    let host_only = ip.split(':').next().unwrap_or(ip);
    let mut tls = connector
        .connect(host_only, tcp)
        .context("TLS handshake with Bambu P1S port 6000 failed (verify LAN Access Code & P1S WLAN settings)")?;

    // Build exact 80-byte Bambu P1S port 6000 authentication packet:
    // [0..4]   0x40 (u32 LE payload length = 64)
    // [4..8]   0x3000 (u32 LE auth message type)
    // [8..16]  0
    // [16..48] "bblp" zero-padded to 32 bytes
    // [48..80] LAN access code zero-padded to 32 bytes
    let mut auth_pkt = [0u8; 80];
    auth_pkt[0..4].copy_from_slice(&0x40u32.to_le_bytes());
    auth_pkt[4..8].copy_from_slice(&0x3000u32.to_le_bytes());
    let user_bytes = b"bblp";
    auth_pkt[16..16 + user_bytes.len()].copy_from_slice(user_bytes);
    let code_bytes = code.as_bytes();
    let copy_len = code_bytes.len().min(32);
    auth_pkt[48..48 + copy_len].copy_from_slice(&code_bytes[..copy_len]);

    tls.write_all(&auth_pkt)
        .context("Failed sending 80-byte auth header to P1S camera")?;
    tls.flush()?;

    // Read ONE 16-byte frame header + ONE single JPEG payload, then immediately disconnect!
    let mut hdr = [0u8; 16];
    tls.read_exact(&mut hdr)
        .context("P1S closed port 6000 before sending frame header (check 8-digit LAN Access Code)")?;

    let payload_size = u32::from_le_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as usize;
    if payload_size < 128 || payload_size > MAX_STILL_JPEG_BYTES {
        bail!(
            "Unexpected P1S camera JPEG frame size ({} bytes); check LAN Access Code.",
            payload_size
        );
    }

    let mut jpeg = vec![0u8; payload_size];
    tls.read_exact(&mut jpeg)
        .context("Interrupted while reading single JPEG still from P1S")?;
    let _ = tls.shutdown();

    // Verify JPEG SOI marker (0xFF 0xD8)
    if jpeg.len() < 4 || jpeg[0] != 0xFF || jpeg[1] != 0xD8 {
        bail!("Received frame from P1S port 6000 did not start with a valid JPEG SOI marker.");
    }

    Ok(jpeg)
}

/// Captures ONE occasional still from the Bambu Lab P1S chamber camera, saves the compact `.jpg` into
/// `<UserDestinationFolder>/camera_stills/` (if `save_still` is true), evaluates the model's critical structures,
/// and frees all image buffers immediately.
pub fn capture_and_evaluate_p1s_still(
    printer_ip: &str,
    access_code: &str,
    model_analysis: Option<&MeshAnalysis>,
    brand: &FilamentBrandSpec,
    print_progress_pct: Option<u8>,
    save_still: bool,
    dest_dir: Option<&Path>,
) -> Result<CameraStructureEvaluation> {
    let jpeg_bytes = capture_p1s_single_chamber_still(printer_ip, access_code, Duration::from_secs(5))?;

    let saved_still_path = if save_still {
        let ws = WorkspaceSettings::load().with_override_dir(dest_dir);
        let dir = ws.camera_stills_dir();
        fs::create_dir_all(&dir)?;
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let p = dir.join(format!("p1s_still_{}.jpg", ts));
        fs::write(&p, &jpeg_bytes)?;
        Some(p)
    } else {
        None
    };

    evaluate_still_image_bytes(
        &jpeg_bytes,
        format!("Bambu P1S LAN Still ({}:6000)", printer_ip),
        saved_still_path,
        model_analysis,
        brand,
        print_progress_pct,
    )
}

/// Evaluates an existing still image file (`.jpg` or `.png` snapshot) without opening any video stream.
pub fn evaluate_still_image_file(
    image_path: &Path,
    model_analysis: Option<&MeshAnalysis>,
    brand: &FilamentBrandSpec,
    print_progress_pct: Option<u8>,
) -> Result<CameraStructureEvaluation> {
    let bytes = fs::read(image_path)
        .with_context(|| format!("Failed reading still image {}", image_path.display()))?;
    evaluate_still_image_bytes(
        &bytes,
        format!("Still Snapshot ({})", image_path.display()),
        Some(image_path.to_path_buf()),
        model_analysis,
        brand,
        print_progress_pct,
    )
}

/// Lightweight single-frame computer-vision evaluator:
/// Downscales immediately to a `320×180` (`57.6 KB`) luma buffer, drops the full-resolution image from RAM,
/// and inspects ROIs mapped to the 3D model's important structures!
pub fn evaluate_still_image_bytes(
    encoded_bytes: &[u8],
    source_description: String,
    saved_still_path: Option<PathBuf>,
    model_analysis: Option<&MeshAnalysis>,
    brand: &FilamentBrandSpec,
    print_progress_pct: Option<u8>,
) -> Result<CameraStructureEvaluation> {
    let decoded = image::load_from_memory(encoded_bytes)
        .context("Could not decode JPEG/PNG camera still")?;
    let orig_dims = [decoded.width(), decoded.height()];

    // Immediately convert & downscale to 320x180 grayscale (57.6 KB) and drop `decoded` to save memory!
    let small_gray = decoded
        .resize_exact(EVAL_W, EVAL_H, FilterType::Triangle)
        .to_luma8();
    drop(decoded);

    let pixels = small_gray.as_raw();
    let mean_luma = pixels.iter().map(|&p| p as f32).sum::<f32>() / (pixels.len() as f32);
    let chamber_lighting_ok = mean_luma >= 26.0;

    // Precompute 320x180 Sobel gradient magnitude & directional chaos + Laplacian high-frequency roughness
    let w = EVAL_W as usize;
    let h = EVAL_H as usize;
    let mut grad_mag = vec![0.0f32; w * h];
    let mut lap_abs = vec![0.0f32; w * h];
    // 4 orientation bins (0°, 45°, 90°, 135°) to distinguish uniform parallel slicer lines from chaotic spaghetti!
    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let idx = y * w + x;
            let p = |dx: isize, dy: isize| -> f32 {
                pixels[((y as isize + dy) as usize) * w + ((x as isize + dx) as usize)] as f32
            };
            let gx = -p(-1, -1) + p(1, -1) - 2.0 * p(-1, 0) + 2.0 * p(1, 0) - p(-1, 1) + p(1, 1);
            let gy = -p(-1, -1) - 2.0 * p(0, -1) - p(1, -1) + p(-1, 1) + 2.0 * p(0, 1) + p(1, 1);
            grad_mag[idx] = (gx * gx + gy * gy).sqrt();

            let lap = 4.0 * p(0, 0) - p(-1, 0) - p(1, 0) - p(0, -1) - p(0, 1);
            lap_abs[idx] = lap.abs();
        }
    }

    // Determine which structures are present on the 3D model and active at `print_progress_pct`
    let pct = print_progress_pct.unwrap_or(60);
    let has_wide_roof = model_analysis
        .map(|a| a.flat_top_surface_area_mm2 >= 900.0 || a.bbox_size_mm[0].max(a.bbox_size_mm[1]) >= 110.0)
        .unwrap_or(true);
    let has_overhangs_or_supports = model_analysis
        .map(|a| a.overhang_area_45_mm2 > 20.0 || a.bridge_candidate_area_mm2 > 30.0 || a.has_enclosed_support_cavity)
        .unwrap_or(true);
    let has_pockets_or_base = model_analysis
        .map(|a| a.recessed_bottom_pocket_area_mm2 > 10.0 || pct <= 25)
        .unwrap_or(pct <= 25);

    // Build plate projection ROIs in P1S chamber camera view (bed occupies roughly x: 0.16..0.86, y: 0.28..0.90)
    let center_roi = [0.34, 0.44, 0.68, 0.74];
    let border_ring_rois = [
        [0.20, 0.34, 0.33, 0.78],
        [0.69, 0.34, 0.82, 0.78],
        [0.33, 0.75, 0.69, 0.87],
    ];

    let center_roughness = roi_mean(&lap_abs, w, h, center_roi);
    let border_roughness = (roi_mean(&lap_abs, w, h, border_ring_rois[0])
        + roi_mean(&lap_abs, w, h, border_ring_rois[1])
        + roi_mean(&lap_abs, w, h, border_ring_rois[2]))
        / 3.0;
    let center_to_border_roughness_ratio = center_roughness / border_roughness.max(2.5);

    // Scan 8x6 grid across the build plate ROI [0.18..0.84, 0.34..0.88] for isolated high-contrast clumps ("boogers")
    let max_isolated_clump_sigma = compute_isolated_tile_outlier_sigma(&lap_abs, w, h, [0.18, 0.34, 0.84, 0.88]);

    // Compute multi-directional strand chaos (0..1) inside active overhang/pocket zone
    let active_zone_roi = if pct <= 20 {
        [0.22, 0.52, 0.80, 0.88] // Lower bed plane on early layers
    } else {
        [0.25, 0.26, 0.78, 0.68] // Mid-upper overhang/hook region
    };
    let chaotic_strand_score = compute_directional_chaos(pixels, &grad_mag, w, h, active_zone_roi);

    let mut inspected_structures = Vec::new();
    let mut suggestions = Vec::new();
    let mut suggested_remediation: Option<DefectSymptom> = None;

    if !chamber_lighting_ok {
        suggestions.push(
            "Chamber still is very dark (mean brightness < 26/255). Turn ON the Bambu Lab P1S chamber LED bar before capturing occasional stills."
                .to_string(),
        );
    }

    // Structure 1: Wide Flat Top Surface (Center Runway vs Smooth Border — Turn 13, 27, 31!)
    if has_wide_roof && pct >= 25 {
        let tearing_detected = chamber_lighting_ok && center_to_border_roughness_ratio >= 1.62 && center_roughness >= 9.5;
        let health = if tearing_detected {
            (100.0 - (center_to_border_roughness_ratio - 1.0) * 38.0).clamp(20.0, 62.0)
        } else {
            (96.0 - (center_to_border_roughness_ratio - 1.0).max(0.0) * 22.0).clamp(68.0, 99.0)
        };
        inspected_structures.push(StructureInspectionScore {
            structure: CriticalModelStructure::WideFlatTopSurfaceCenterVsBorder,
            label: CriticalModelStructure::WideFlatTopSurfaceCenterVsBorder.label().into(),
            roi_norm: center_roi,
            health_score: health,
            metric_detail: format!(
                "Center/Border texture roughness ratio = {:.2}x (center {:.1}, perimeter {:.1})",
                center_to_border_roughness_ratio, center_roughness, border_roughness
            ),
            healthy: !tearing_detected,
        });
        if tearing_detected {
            suggested_remediation = Some(DefectSymptom::TopLayerTearingRipplingPillowing);
            suggestions.push(format!(
                "Wide Flat Roof Alert: Center runway is {:.2}x rougher than perimeter borders (characteristic of P1S top-layer tearing, internal bridge sagging over gyroid, or 'Monotonic line' sheet peeling). Switch to 'Monotonic', drop {} nozzle temp by 5-8°C (to ~{}°C), raise Min Fan to 55% (Aux 0%), and cap Top Surface at 60 mm/s.",
                center_to_border_roughness_ratio,
                brand.display_name(),
                brand.datasheet_nozzle_temp_c[1].saturating_sub(7)
            ));
        }
    }

    // Structure 2: Outer Plate Edge Nozzle-Blob ("Booger") & Corner Plowing Watch (Turn 25!)
    {
        let blob_detected = chamber_lighting_ok && max_isolated_clump_sigma >= 3.35;
        let health = if blob_detected {
            (100.0 - max_isolated_clump_sigma * 14.0).clamp(25.0, 64.0)
        } else {
            (98.0 - (max_isolated_clump_sigma - 1.5).max(0.0) * 12.0).clamp(72.0, 99.0)
        };
        inspected_structures.push(StructureInspectionScore {
            structure: CriticalModelStructure::PlateEdgeBlobAndCornerLift,
            label: CriticalModelStructure::PlateEdgeBlobAndCornerLift.label().into(),
            roi_norm: [0.18, 0.34, 0.84, 0.88],
            health_score: health,
            metric_detail: format!(
                "Localized outlier clump deviation = {:.2}σ across 48 plate tiles",
                max_isolated_clump_sigma
            ),
            healthy: !blob_detected,
        });
        if blob_detected {
            if suggested_remediation.is_none() {
                suggested_remediation = Some(DefectSymptom::MidPrintNozzleBlobNearEdge);
            }
            suggestions.push(format!(
                "Localized Clump / Edge Blob ({:.1}σ outlier): Inspect plate corners through glass—if a PETG 'booger' or lifted corner is clicking the nozzle, Pause -> snip raised peaks -> wipe tip -> Resume. Next run: lower nozzle temp 5°C or trim Flow ratio -0.015.",
                max_isolated_clump_sigma
            ));
        }
    }

    // Structure 3: Layer-1 Base & Recessed Pockets (early print <= 25% or pocketed models — Turn 19!)
    if has_pockets_or_base {
        let pocket_spaghetti = chamber_lighting_ok && chaotic_strand_score >= 0.68;
        let health = if pocket_spaghetti {
            (100.0 - chaotic_strand_score * 75.0).clamp(20.0, 60.0)
        } else {
            (96.0 - chaotic_strand_score * 25.0).clamp(72.0, 98.0)
        };
        inspected_structures.push(StructureInspectionScore {
            structure: CriticalModelStructure::FirstLayerBaseAndPockets,
            label: CriticalModelStructure::FirstLayerBaseAndPockets.label().into(),
            roi_norm: [0.22, 0.52, 0.80, 0.88],
            health_score: health,
            metric_detail: format!(
                "Bed-plane multi-angle strand chaos index = {:.2}",
                chaotic_strand_score
            ),
            healthy: !pocket_spaghetti,
        });
        if pocket_spaghetti && pct <= 25 {
            suggested_remediation = Some(DefectSymptom::LocalizedBedSidePocketSpaghetti);
            suggestions.push(
                "Bed-Plane Loose Strand Alert: High multi-directional strand entropy on early layers. Check if bottom pockets detached or floated above Layer 1; boost L1 bed to 75-80°C, L1 line width to 0.50 mm @ 30 mm/s, and wash PEI with dish soap."
                    .to_string(),
            );
        }
    }

    // Structure 4: Steep Overhang Hooks & Support Interfaces (Turn 11!)
    if has_overhangs_or_supports && pct > 20 {
        let overhang_curl = chamber_lighting_ok && chaotic_strand_score >= 0.70;
        let health = if overhang_curl {
            (100.0 - chaotic_strand_score * 72.0).clamp(25.0, 63.0)
        } else {
            (95.0 - chaotic_strand_score * 24.0).clamp(74.0, 98.0)
        };
        inspected_structures.push(StructureInspectionScore {
            structure: CriticalModelStructure::OverhangHooksAndSupportInterfaces,
            label: CriticalModelStructure::OverhangHooksAndSupportInterfaces.label().into(),
            roi_norm: [0.25, 0.26, 0.78, 0.68],
            health_score: health,
            metric_detail: format!(
                "Overhang/interface edge curl & strand entropy = {:.2}",
                chaotic_strand_score
            ),
            healthy: !overhang_curl,
        });
        if overhang_curl && suggested_remediation.is_none() {
            suggested_remediation = Some(DefectSymptom::LooseSupportedUndersidesAndRoughOverhangs);
            suggestions.push(
                "Overhang / Support Interface Alert: Chaotic curling detected in upper overhang zone. Tighten Support Top Z to 0.22-0.24 mm (0.15 mm spacing), lock Overhang Fan to 100%, slow 50-100% overhangs to 25/15 mm/s, and uncheck Thick bridges."
                    .to_string(),
            );
        }
    }

    if suggestions.is_empty() {
        suggestions.push(format!(
            "All {} inspected structural zones look clean and uniform for {} — no mid-print profile adjustments needed.",
            inspected_structures.len(),
            brand.display_name()
        ));
    }

    Ok(CameraStructureEvaluation {
        source_description,
        saved_still_path,
        frame_dimensions: orig_dims,
        print_progress_pct,
        mean_luma,
        chamber_lighting_ok,
        center_to_border_roughness_ratio,
        max_isolated_clump_sigma,
        chaotic_strand_score,
        inspected_structures,
        suggestions,
        suggested_remediation,
    })
}

fn roi_mean(buf: &[f32], w: usize, h: usize, roi: [f32; 4]) -> f32 {
    let x0 = ((roi[0] * w as f32) as usize).clamp(1, w - 2);
    let y0 = ((roi[1] * h as f32) as usize).clamp(1, h - 2);
    let x1 = ((roi[2] * w as f32) as usize).clamp(x0 + 1, w - 1);
    let y1 = ((roi[3] * h as f32) as usize).clamp(y0 + 1, h - 1);
    let mut sum = 0.0f32;
    let mut count = 0usize;
    for y in y0..y1 {
        let row = y * w;
        for x in x0..x1 {
            sum += buf[row + x];
            count += 1;
        }
    }
    if count > 0 { sum / count as f32 } else { 0.0 }
}

/// Splits `roi` into an `8 × 6` tile grid and computes the highest Z-score (`(max_tile - mean) / std`)
/// to detect a localized nozzle blob ("booger") or corner snag sitting on an otherwise smooth layer!
fn compute_isolated_tile_outlier_sigma(lap: &[f32], w: usize, h: usize, roi: [f32; 4]) -> f32 {
    const GX: usize = 8;
    const GY: usize = 6;
    let mut tiles = Vec::with_capacity(GX * GY);
    let dx = (roi[2] - roi[0]) / GX as f32;
    let dy = (roi[3] - roi[1]) / GY as f32;
    for iy in 0..GY {
        for ix in 0..GX {
            let sub = [
                roi[0] + ix as f32 * dx,
                roi[1] + iy as f32 * dy,
                roi[0] + (ix + 1) as f32 * dx,
                roi[1] + (iy + 1) as f32 * dy,
            ];
            tiles.push(roi_mean(lap, w, h, sub));
        }
    }
    let n = tiles.len() as f32;
    let mean = tiles.iter().sum::<f32>() / n;
    let var = tiles
        .iter()
        .map(|&v| (v - mean) * (v - mean))
        .sum::<f32>()
        / n;
    let std = var.sqrt().max(1.2);
    let max_v = tiles.into_iter().fold(0.0f32, f32::max);
    ((max_v - mean) / std).max(0.0)
}

/// Measures normalized Shannon orientation entropy (`0.0..1.0`) of strong edges weighted by edge density:
/// Neat parallel infill/wall extrusions concentrate gradient energy into 1-2 orientation bins (low chaos),
/// whereas spaghetti loops or severe curled overhangs scatter strong edges across all 8 angle bins!
fn compute_directional_chaos(
    luma: &[u8],
    grad_mag: &[f32],
    w: usize,
    h: usize,
    roi: [f32; 4],
) -> f32 {
    let x0 = ((roi[0] * w as f32) as usize).clamp(1, w - 2);
    let y0 = ((roi[1] * h as f32) as usize).clamp(1, h - 2);
    let x1 = ((roi[2] * w as f32) as usize).clamp(x0 + 1, w - 1);
    let y1 = ((roi[3] * h as f32) as usize).clamp(y0 + 1, h - 1);

    let mut bins = [0.0f32; 8];
    let mut strong_pixels = 0usize;
    let mut total_pixels = 0usize;

    for y in y0..y1 {
        for x in x0..x1 {
            total_pixels += 1;
            let idx = y * w + x;
            let mag = grad_mag[idx];
            if mag < 42.0 {
                continue;
            }
            strong_pixels += 1;
            let gx = luma[idx + 1] as f32 - luma[idx - 1] as f32;
            let gy = luma[idx + w] as f32 - luma[idx - w] as f32;
            let ang = gy.atan2(gx) + std::f32::consts::PI; // 0..2pi
            let bin = (((ang / (2.0 * std::f32::consts::PI)) * 8.0).floor() as usize).min(7);
            bins[bin] += mag;
        }
    }

    let total_e: f32 = bins.iter().sum();
    if total_e < 1e-3 || total_pixels == 0 {
        return 0.0;
    }
    let edge_density = (strong_pixels as f32 / total_pixels as f32).clamp(0.0, 1.0);
    // Require meaningful edge density (>8% of ROI) so faint noise on smooth plates never false-triggers
    let density_gate = (edge_density / 0.14).clamp(0.0, 1.0);

    let mut entropy = 0.0f32;
    for &b in &bins {
        if b > 0.0 {
            let p = b / total_e;
            entropy -= p * p.ln();
        }
    }
    let norm_entropy = (entropy / 8.0_f32.ln()).clamp(0.0, 1.0);
    (norm_entropy * density_gate).clamp(0.0, 1.0)
}

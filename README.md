# P1S Printing Assistant

An ultra-lightweight, **brand-adaptable Rust** companion app, CLI, High-Yield Calibration Suite, occasional-still P1S chamber camera evaluator, and native **OrcaSlicer** plugin built specifically for the **Bambu Lab P1S** equipped with **0.2 / 0.4 / 0.6 / 0.8 mm nozzles**, **Bambu AMS**, and a **Creality Filament Dryer**.

Designed for **Windows 10/11** (and cross-platform macOS/Linux) with zero Electron or WebView bloat (`eframe`/`egui` + `rayon`), saving **100% of outputs to a user-specified destination folder** (never `%APPDATA%`).

---

## Core Capabilities

1. **User-Specified Destination Folder (Zero `%APPDATA%` Writes)**
   - Pick any destination directory in the GUI header (`Choose Folder...`) or via `printing-assistant set-destination <FOLDER>` / `--dest-dir <FOLDER>`.
   - All exported Bambu Studio & OrcaSlicer presets, custom/calibrated brand specifications, calibration `.3mf` plates, empirical test logs, OrcaSlicer plugins, and occasional camera stills are stored cleanly inside your chosen folder.

2. **Adaptable Brand & Spool Specification Engine (`brand_specs.rs`)**
   - Built-in catalog of 18+ real-world brand formulations (**Creality Ender PETG**, **Creality Hyper PETG/PLA**, **Bambu Lab PETG HF / PLA Basic / Silk / ABS / TPU 95A HF**, **Elegoo Rapid PETG**, **eSUN PLA+**, **SUNLU PETG**, **Polymaker PolyLite PETG/ASA**, **Overture TPU 95A**, **NinjaFlex 85A**).
   - **Paste Any Store Listing or Spool Label**: Paste an Amazon/store title or spool sticker string (e.g. `"Creality Ender PETG 3D Printer Filament 1.75mm 1KG ..."` or `"Hatchbox PETG 220-245C Bed 70-80C 1.27"`) in the GUI or via `--spec-text`.

3. **High-Yield Calibration Suite & Closed-Loop Parameter Updater (`calibration.rs`)**
   - Generates compact, minimal-filament `.3mf` test plates (`~3.4–4.1 g` each, or the **`~11 g` All-in-One High-Yield Master Plate** yielding **7 real-world test metrics in ~24 minutes**):
     - **Coupon 1 (`Flow + PA Pinholes + Flat-Roof Tearing Matrix`)**: Stepped `2/4/5` top-shell roof + wide diagonal runway + crisp 90°/45° turnaround corners.
     - **Coupon 2 (`Clean-Snap Support Z-Gap & Curved Overhang Rig`)**: `18 mm` supported horizontal deck + `0.50 mm` adjacent vertical pillar clearance + `35°–65°` overhang ramp.
     - **Coupon 3 (`Volumetric Ceiling + 20mm Caliper + Layer-1 Pocket Gauge`)**: `20.00 × 20.00 mm` dimensional boss + `0.24 mm` micro-recessed bottom pocket + glossy-to-matte speed wall.
   - **Closed-Loop Real-World Data Ingestion**: Record physical observations & caliper/speed measurements in Tab 4 or via `calibrate-record` to automatically update the brand's Flow Ratio, Pressure Advance (`K`), Nozzle Temp trim, Min Fan floor, Max Volumetric Speed, and Support Top Z offset for all future prints.

4. **Occasional Still-Only P1S Chamber Camera Evaluator (`camera_eval.rs`)**
   - **Memory & Performance First (No Continuous Video)**: Connects briefly to Bambu Lab P1S LAN port `6000` (TLS 1.2 `bblp` + 8-digit LAN Access Code), grabs **ONE single JPEG still**, downscales immediately to a `57.6 KB` (`320 × 180`) luma buffer, closes the socket immediately, and frees image memory right after scoring (or evaluates any saved `.jpg`/`.png` snapshot).
   - Evaluates the model's **critical structural zones** (Wide Flat Roof Center vs Smooth Border for tearing/rippling, 48-tile Outlier Clump scan for PETG edge "boogers"/corner lift, Layer-1 Bed/Pocket strand chaos, and Steep Overhang Hook curling) and offers 1-click profile remediation.

5. **Coupled Geometry + Thermal + Slicer Rules (`optimizer.rs`)**
   - **3D Orientation & Printing-Angle Solver**: Evaluates flat planar base snaps, orthogonal flips, and `15°–45°` tilted printing angles in parallel (`rayon`), checking P1S `256 × 256 × 256 mm` limits + the front-left `18 × 28 mm` AMS cutter exclusion zone.
   - **Wide-Flat-Plate Anti-Tearing & Layer-Time Cooling Trap**: Locks `Monotonic` (never unconnected `Monotonic line`), steps down non-HF slow-pass nozzle temp (`250°C -> 243°C`), raises Min Fan (`30% -> 55%`, Aux `0%`), steps `0.24 mm` MVS down (`12.0 -> 10.5 mm³/s`), and selects **`tree_slim`** over `Tree Hybrid` inside enclosed pillar cages.

---

## Quickstart on Windows

```powershell
.\scripts\build-windows.ps1 -DestinationDir "D:\3DPrinting\P1S_Assistant" -ExportOrcaPlugin
```

### CLI Examples

```powershell
# Set your custom destination folder (replaces AppData):
printing-assistant.exe set-destination "D:\3DPrinting\P1S_Assistant"

# Generate the ~11g All-in-One High-Yield Master Calibration Plate (.3mf) for Creality Ender PETG:
printing-assistant.exe calibrate-generate --coupon master --brand creality-ender-petg --nozzle 0.4s

# Record real-world empirical observations from the printed coupon to update tool parameters:
printing-assistant.exe calibrate-record --brand creality-ender-petg --top-surface gaps --corners pinholes --support-snap loose-noodles --matte-speed 135 --caliper-x 19.96 --caliper-y 19.98

# Grab ONE occasional P1S chamber camera still (zero continuous video) and evaluate model structures at 58% progress:
printing-assistant.exe camera-check --ip 192.168.1.120 --access-code 12345678 --model plate.3mf --brand creality-ender-petg --progress 58
```
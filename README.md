# P1S Printing Assistant

An ultra-lightweight, **brand-adaptable Rust** companion for **Bambu Studio** and **OrcaSlicer**, engineered specifically around the **Bambu Lab P1S** equipped with **0.2 / 0.4 / 0.6 / 0.8 mm nozzles**, **Bambu AMS**, and a **Creality Filament Dryer**.

Built with pure Rust (`eframe`/`egui` + `rayon`, zero Electron or WebView bloat), it compiles to a single portable Windows executable (plus an optional **native OrcaSlicer plugin & PyO3 wheel**) and stores **100% of generated files in a user-specified destination folder** (never `%APPDATA%`).

### Quick Install (Windows 10 / 11 PowerShell — No Rust Required)

**While this repository is Private** (uses your signed-in Git for Windows Credential Manager or `gh` CLI automatically):
```powershell
# Using Git for Windows (Git Credential Manager):
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; $env:GITHUB_TOKEN = ([string](("protocol=https`nhost=github.com`n`n" | git credential fill) -match '^password=') -replace '^password=','').Trim(); irm "https://api.github.com/repos/jasonperalta-code/PrintingAssistant/contents/scripts/install.ps1" -Headers @{ Authorization = "Bearer $env:GITHUB_TOKEN"; Accept = "application/vnd.github.raw"; "User-Agent" = "PowerShell" } | iex

# Or if GitHub CLI (`gh`) is installed:
(gh api repos/jasonperalta-code/PrintingAssistant/contents/scripts/install.ps1 -H "Accept: application/vnd.github.raw" | Out-String) | iex
```

**If the repository is Public**:
```powershell
irm https://raw.githubusercontent.com/jasonperalta-code/PrintingAssistant/main/scripts/install.ps1 | iex
```

*(Prompts you for your user-specified install & destination folders, verifies SHA-256 release checksums, configures your workspace, and optionally adds `printing-assistant` to your User `PATH` and exports the native OrcaSlicer plugin. See [full PowerShell installation options](#windows-powershell-installation--build) below.)*

---

## Table of Contents

- [Why This Tool Exists](#why-this-tool-exists)
- [Architecture & Workspace Layout](#architecture--workspace-layout)
- [User-Specified Destination Folder (Zero AppData)](#user-specified-destination-folder-zero-appdata)
- [Bambu Lab P1S Hardware, AMS & Creality Dryer Matrix](#bambu-lab-p1s-hardware-ams--creality-dryer-matrix)
- [Adaptable Brand & Spool Specification Engine](#adaptable-brand--spool-specification-engine)
- [Coupled Geometry, Thermal & Slicer Optimization Rules](#coupled-geometry-thermal--slicer-optimization-rules)
- [High-Yield Calibration Suite & Closed-Loop Learning](#high-yield-calibration-suite--closed-loop-learning)
- [Occasional Still-Only P1S Chamber Camera Evaluator](#occasional-still-only-p1s-chamber-camera-evaluator)
- [Interactive Defect Troubleshooter](#interactive-defect-troubleshooter)
- [Windows PowerShell Installation & Build](#windows-powershell-installation--build)
- [Desktop GUI Walkthrough](#desktop-gui-walkthrough)
- [Complete CLI Reference](#complete-cli-reference)
- [Slicer Integrations (Bambu Studio & Native OrcaSlicer Plugin)](#slicer-integrations-bambu-studio--native-orcaslicer-plugin)

---

## Why This Tool Exists

Default slicer profiles treat print settings, filament specifications, and model geometry independently. On a high-speed enclosed CoreXY printer like the **Bambu Lab P1S**, those subsystems strongly interact:

- **Datasheet vs. CoreXY Residence Time**: A standard non-HF spool (such as *Creality Ender PETG*, rated `210–250°C` at `<= 100 mm/s`) needs top-of-range heat (`250°C`) and a strict volumetric ceiling (`12 mm³/s` at `0.20 mm`, `10.5 mm³/s` at `0.24 mm`) on fast walls—yet on **slowed wide flat roofs**, longer hotend residence time turns `250–255°C` PETG soupy while `>30 s` layer times trap the slicer's cooling curve at `Min Fan (30%)`, causing internal bridge sagging and sheet-like peeling.
- **Slicer Pattern & Tree Support Traps**: `Monotonic line` disconnects turnaround loops into unanchored strips that peel on wide PETG surfaces (unlike continuous `Monotonic`), while `Tree Hybrid` fills enclosed multi-pillar cages with dense solid-core blocks instead of extractable `tree_slim` branches.
- **AMS & Dryer Hardware Safety**: Flexible `85A–95A` TPU jams AMS hub gears and clogs `0.2 mm` nozzles unless routed directly from an active `55°C` **Creality Filament Dryer** via rear PTFE, while the P1S left-wall **Auxiliary Fan** causes severe one-sided warping on PETG, ABS, and ASA unless locked to `0%`.

**P1S Printing Assistant** analyzes the imported `.3mf` or `.stl` geometry, adapts to exact filament brand specs, solves build orientation and tilted printing angles, writes ready-to-slice `.3mf` files and presets, learns from real-world **High-Yield Calibration Coupons**, and inspects **occasional single-frame P1S chamber camera stills**.

---

## Architecture & Workspace Layout

```mermaid
flowchart LR
    Model["Input .3MF / .STL"] --> Core["pa-core (Pure Rust Engine)"]
    Brand["Brand Catalog / Pasted Spool Spec"] --> Core
    Cal["High-Yield Coupons & Empirical Logs"] --> Core
    Cam["Occasional P1S Port-6000 JPEG Still"] --> Core

    Core --> GUI["pa-app: Native egui Desktop GUI"]
    Core --> CLI["pa-app: Fast CLI & G-Code Hook"]
    Core --> PyO3["pa-py + orca_plugin: Native OrcaSlicer Tab & Dock"]

    GUI --> Dest["User-Specified Destination Folder"]
    CLI --> Dest
    PyO3 --> Dest
```

```text
PrintingAssistant/
├── Cargo.toml                         # Workspace configuration (LTO + stripped release profile)
├── crates/
│   ├── pa-core/                       # Pure-Rust engine (zero GUI dependencies)
│   │   ├── src/mesh.rs                # 3D math, overhangs, flat roofs, recessed pockets & cage cavities
│   │   ├── src/io_stl.rs              # Binary & ASCII STL reader/writer with vertex welding
│   │   ├── src/io_3mf.rs              # Multi-component Bambu/Orca .3mf parser & non-destructive patcher
│   │   ├── src/hardware.rs            # P1S nozzles (0.2-0.8mm), plates, AMS interlocks & Creality Dryer plans
│   │   ├── src/brand_specs.rs         # 18+ brand catalog, store-listing parser & custom brand storage
│   │   ├── src/orientation.rs         # Parallel (`rayon`) 3D orientation & 15°-45° printing-angle solver
│   │   ├── src/optimizer.rs           # Coupled process, support interface, thermal & volumetric synthesizer
│   │   ├── src/calibration.rs         # High-Yield 3MF coupon generator & closed-loop parameter updater
│   │   ├── src/camera_eval.rs         # Occasional single-still P1S TLS port 6000 camera structure evaluator
│   │   ├── src/diagnostics.rs         # Defect root-cause troubleshooter & 1-click preset remediation
│   │   ├── src/slicer_integration.rs  # Bambu/Orca preset JSON exporter, launcher & G-code post-processor
│   │   └── src/workspace.rs           # Portable user-specified destination directory manager
│   ├── pa-app/                        # Single-binary `printing-assistant` desktop GUI + CLI
│   │   ├── src/gui.rs                 # Dark-themed `eframe`/`egui` app with software 3D P1S bed viewport
│   │   ├── src/cli.rs                 # Full `clap` CLI subcommands
│   │   └── src/main.rs                # Unified CLI + GUI + Windows Explorer drag-and-drop entrypoint
│   └── pa-py/                         # Optional `PyO3` (`abi3-py312`) native extension (`printing_assistant_native`)
├── orca_plugin/
│   └── p1s_printing_assistant.py      # PEP 723 native OrcaSlicer main-window Tab + Dock Panel + Slicing Guard
├── scripts/
│   ├── install.ps1                    # Prebuilt GitHub Release PowerShell installer (zero AppData)
│   └── build-windows.ps1              # Local Windows Rust release builder & destination configurator
└── .github/workflows/
    └── build-windows.yml              # Automated Windows x86_64 `.exe` CI & GitHub Release publisher
```

---

## User-Specified Destination Folder (Zero AppData)

Nothing is ever written silently to `%APPDATA%`. You choose a single **Destination Folder** (via **Choose Folder...** in the GUI header, `printing-assistant set-destination <PATH>`, or `--dest-dir <PATH>`). A tiny `printing_assistant_workspace.json` pointer next to the executable remembers your chosen directory:

```text
<Your_Chosen_Destination_Folder>/
├── brands/
│   └── custom_brands.json             # Custom & empirically calibrated brand filament specs
├── calibration_suite/
│   ├── P1S_HighYield_Master_*.3mf     # Generated minimal-filament calibration plates
│   └── empirical_test_points.json     # Timestamped real-world test log & parameter diffs
├── camera_stills/
│   └── p1s_still_<timestamp>.jpg      # Optional occasional single-frame chamber stills
├── presets/
│   ├── BambuStudio/{process,filament} # Ready-to-import Bambu Studio JSON + .info presets
│   └── OrcaSlicer/{process,filament}  # Ready-to-import OrcaSlicer JSON + .info presets
└── orca_plugins/
    └── p1s_printing_assistant/        # Exported native OrcaSlicer plugin bundle
```

> **Tip:** If you point your Destination Folder directly at a folder that already contains `process/` and `filament/` subdirectories (or `orca_plugins`), presets/plugins export directly in place without extra nesting.

---

## Bambu Lab P1S Hardware, AMS & Creality Dryer Matrix

| Subsystem | Supported Configurations & Built-In Physics |
| :--- | :--- |
| **Printer & Bed** | **Bambu Lab P1S** (`256 × 256 × 256 mm` enclosed CoreXY) + automatic front-left **`18 × 28 mm` AMS filament-cutter keep-out corner** check. Supports **Textured PEI**, **Smooth PEI / High-Temp**, **Cool Plate / SuperTack**, and **Engineering Plate** (with release-agent reminders for PETG/TPU on smooth sheets). |
| **P1S Nozzles** | **`0.2 mm` Stainless** (detail/miniatures, `0.26×` flow), **`0.4 mm` Stainless** (`1.00×`), **`0.4 mm` Hardened** (`+5°C` thermal conductivity offset, `+2°C` on slow flat roofs), **`0.6 mm` Hardened** (`+5°C`, `1.32×` flow), **`0.8 mm` Hardened** (`+8°C`, `1.50×` flow). Includes automatic ideal-nozzle recommendations from mesh detail vs. volume. |
| **AMS vs. Creality Dryer** | **PLA / PLA+ / Silk / Matte**: AMS-safe (`<= 0.8 mm` retraction), Creality Dryer `48–50°C`, P1S door/top-glass vent alert when bed `>= 50°C` to prevent extruder heat creep.<br>**PETG / PCTG**: Creality Dryer `60–65°C` for `5–8 h` (`<= 15% RH`) -> sealed AMS or active dryer feed, `0%` Aux fan.<br>**ABS / ASA**: Creality Dryer `65–70°C` for `6–8 h`, sealed P1S door/lid + 15-min `100°C` bed heat-soak, `0%` Aux fan.<br>**TPU 95A & 85A–90A Soft**: **Critical AMS Bypass Interlock** forces direct rear-PTFE feeding from the active `55°C` Creality Dryer, blocks `0.2 mm` nozzle clog hazards, disables Z-hop, and equalizes wall/infill speeds. |

---

## Adaptable Brand & Spool Specification Engine

1. **18 Pre-Calibrated Brand Formulations**:
   - *Creality*: `Ender PETG` (`1.23 g/cm³`, non-HF empirical v2 baseline), `Hyper PETG`, `Hyper PLA`, `Ender PLA`, `CR-ABS`
   - *Bambu Lab*: `PETG HF`, `PLA Basic / Matte`, `PLA Silk`, `ABS`, `TPU 95A HF`
   - *Third-Party Favorites*: `Elegoo Rapid PETG`, `SUNLU Standard PETG`, `Polymaker PolyLite PETG`, `Polymaker PolyLite ASA`, `eSUN PLA+`, `3DFuel Pro PCTG`, `Overture TPU 95A`, `NinjaTek NinjaFlex 85A`
2. **Standard Bed-Slinger vs. High-Speed CoreXY Classification**:
   - Non-HF spools inherit conservative `Generic <Material>` baselines (never `Bambu <Material> HF`), run near the top of their rated temp window on fast CoreXY moves, cap volumetric speed conservatively, and step temperature *down* when slowed on wide roofs.
3. **Paste Any Store Title or Spool Label**:
   - Paste an unstructured Amazon listing or spool sticker (e.g., `"Creality Ender PETG 3D Printer Filament 1.75mm 1KG..."` or `"Hatchbox PETG 220-245C Bed 70-80C 1.27"`) in the GUI sidebar or via `--spec-text` to auto-extract brand, resin family, HF grade, nozzle/bed temperature ranges, and density.

---

## Coupled Geometry, Thermal & Slicer Optimization Rules

- **Multi-Objective 3D Orientation & Tilted Printing Angles**: Parallel `rayon` sweep across orthogonal flips, top 10 dominant planar faces snapped to `-Z`, and **`15°–45°` tilted printing angles** (diagonal layer-line shear reinforcement for `StructuralStrength` and anti-stair-stepping for `FineDetailSurface`).
- **Wide-Flat-Roof Anti-Tearing & Cooling-Trap Override**: When `flat_top_surface_area_mm2` indicates a wide flat plate:
  - Locks **`monotonic`** top & internal solid infill patterns (banning unconnected `monotonicline` strips that peel in sheets).
  - Enforces `>= 22%` `gyroid` infill + `>= 5` top shell layers (`~1.20 mm`) + `0.40–0.42 mm` top line width.
  - Caps top surface (`60 mm/s`), internal solid (`70 mm/s`), internal bridge (`35 mm/s`), and bridge (`28 mm/s`) speeds.
  - Steps non-HF nozzle temperature **down** (`250°C -> 243°C`) for longer slow-pass residence time while raising **Min Fan (`30% -> 55%` @ `30 s`, Overhang `100%`, Aux `0%`)**.
  - Steps `>= 0.24 mm` thick-layer non-HF Max Volumetric Speed down (`12.0 -> 10.5 mm³/s`).
- **Clean-Snap Support Interface & Cage `tree_slim` Selector**:
  - Detects interior overhangs surrounded by outer vertical pillars (`has_enclosed_support_cavity`) and selects **`tree_slim`** instead of `Tree Hybrid` to prevent dense solid-core blocks inside open cages.
  - Configures `0.22–0.24 mm` Top Z (`0.28 mm` Bottom Z), `3` `rectilinear` interface layers (`0.15 mm` spacing), `0.50 mm` XY pillar clearance, `4.5 mm` support expansion with `0.45 mm` Layer-1 ring gap, `thick_bridges = false`, `0.93` bridge flow, and an optional **AMS Zero-Scar PLA/PETG Dissimilar Interface** recipe (`0.00 mm` Top Z, `600–800 mm³` flush).
- **Near-Bed Recessed Pockets & Smart Brim Suppression**:
  - Detects downward faces floating `0.16–1.60 mm` above `Z = 0` (`recessed_bottom_pocket_area_mm2`) that cause localized Layer-1 pocket spaghetti, boosting Layer-1 bed/nozzle temps and widening Layer-1 line width to `0.50 mm` at `30 mm/s`.
  - Distinguishes **Model Brim** (`no_brim` on wide stable bases and near-full-bed footprints that would collide with plate edges/cutter zone) from **Support Brim** (`4.5 mm` tree trunk expansion).

---

## High-Yield Calibration Suite & Closed-Loop Learning

Generate minimal-filament `.3mf` test plates (`<Destination>/calibration_suite/`) and feed real-world observations back into the engine:

| Coupon Option | Filament / Time | Empirical Parameters Measured |
| :--- | :--- | :--- |
| **`master` (All-in-One Plate)** | `~11–18 g` | Runs all 3 coupons below in one quick job (**7 empirical data metrics**). |
| **`flow-matrix` (Coupon 1)** | `~4 g` / `~11 min` | Flow Ratio line fusion, 90°/45° Pressure Advance turnaround pinholes, and `2/4/5`-shell wide-center flat-roof tearing. |
| **`support-rig` (Coupon 2)** | `~4 g` / `~13 min` | `18 mm` deck Support Top Z clean snap-off force, underside strand flattening, `0.50 mm` vertical pillar XY clearance, and `35°–65°` curved overhang cooling. |
| **`volumetric-gauge` (Coupon 3)** | `~3.5 g` / `~10 min` | `20.00 × 20.00 mm` X/Y caliper accuracy, `0.00 mm` flush vs. `0.24 mm` micro-recessed Layer-1 pocket adhesion, and glossy-to-matte volumetric melt ceiling. |

Recording your observations (GUI **Tab 4** or `calibrate-record`) automatically updates the brand's `baseline_flow_ratio`, `baseline_pressure_advance_04mm`, `max_volumetric_speed_04mm`, `empirical_temp_trim_c`, `empirical_min_fan_boost_pct`, and `empirical_support_top_z_offset_mm`—immediately refining all future optimizations.

---

## Occasional Still-Only P1S Chamber Camera Evaluator

Designed for **minimal RAM and zero background CPU**—the tool **never** decodes or streams continuous video:

1. **100 ms Single-Frame Grab**: Connects on demand to `<P1S_IP>:6000` over TLS 1.2 (`bblp` + 8-digit LAN Access Code from *P1S Touchscreen -> Settings -> WLAN*), reads **one JPEG still**, and **immediately closes the socket** (or loads any saved `.jpg`/`.png` photo).
2. **57.6 KB Working Footprint**: Downscales in memory to a `320 × 180` grayscale buffer, drops the full-resolution image immediately, and scores ROIs mapped to your model's critical structures:
   - **Wide Flat Roof (Center vs. Smooth Border Roughness Ratio)** — catches mid-print top-layer tearing, internal gyroid bridge sagging, and sheet peeling.
   - **48-Tile Outlier Clump Detector (`σ` Z-score)** — catches localized PETG nozzle blobs ("boogers") or lifted corners plowing into the tip.
   - **Bed-Plane & Upper Overhang Directional Chaos Entropy** — catches localized Layer-1 pocket spaghetti and steep overhang hook curling.
3. **Optional Milestone Timer**: When enabled in GUI **Tab 5**, sleeps at `0%` CPU between occasional snapshots (`5–60 min` intervals).

---

## Interactive Defect Troubleshooter

Available in GUI **Tab 6** (with **1-Click Apply Fix to Current Preset**) and `printing-assistant diagnose`:

- **Loose/rounded lines on supported undersides & rough curved overhangs**
- **Top-layer tearing / rippling / sheet-peeling / pillowing on wide flat surfaces**
- **Top-surface parallel gaps (under-extrusion) & perimeter turnaround pinholes**
- **Localized spaghetti strands inside bottom / bed-side pockets**
- **Localized rough blob ("booger") or scraping near plate edge mid-print**
- Plus the **5-Step Non-Confounding Brand Dial-In Sequence**: `1. Dry Spool -> 2. Flow Dynamics (PA) -> 3. Flow Rate -> 4. Temp Tower -> 5. Max Volumetric Speed`.

---

## Windows PowerShell Installation & Build

All installation methods install into **your user-specified folder** and store all presets, calibration coupons, brand catalogs, plugins, and occasional camera stills in your chosen **Destination Folder** (**never `%APPDATA%`**).

### Option A (Recommended): One-Line Interactive PowerShell Install (No Rust Required)

Open **Windows PowerShell** (`powershell.exe` 5.1+) or **PowerShell 7** (`pwsh`):

- **If the repository is Private** (authenticates automatically via Git for Windows Credential Manager, `gh` CLI, or a Personal Access Token—because GitHub returns `404: Not Found` on unauthenticated `raw.githubusercontent.com` requests for private repos):
  ```powershell
  # Option 1 — Using Git for Windows (Git Credential Manager):
  [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
  $env:GITHUB_TOKEN = ([string](("protocol=https`nhost=github.com`n`n" | git credential fill) -match '^password=') -replace '^password=','').Trim()
  irm "https://api.github.com/repos/jasonperalta-code/PrintingAssistant/contents/scripts/install.ps1" -Headers @{ Authorization = "Bearer $env:GITHUB_TOKEN"; Accept = "application/vnd.github.raw"; "User-Agent" = "PowerShell" } | iex

  # Option 2 — Using GitHub CLI (`gh`):
  (gh api repos/jasonperalta-code/PrintingAssistant/contents/scripts/install.ps1 -H "Accept: application/vnd.github.raw" | Out-String) | iex

  # Option 3 — Using a GitHub Personal Access Token (`repo` read scope) if neither Git nor `gh` is installed:
  [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
  $sec = Read-Host "GitHub PAT" -AsSecureString; $env:GITHUB_TOKEN = [Runtime.InteropServices.Marshal]::PtrToStringAuto([Runtime.InteropServices.Marshal]::SecureStringToBSTR($sec))
  irm "https://api.github.com/repos/jasonperalta-code/PrintingAssistant/contents/scripts/install.ps1" -Headers @{ Authorization = "Bearer $env:GITHUB_TOKEN"; Accept = "application/vnd.github.raw"; "User-Agent" = "PowerShell" } | iex
  ```

- **If the repository is Public**:
  ```powershell
  irm https://raw.githubusercontent.com/jasonperalta-code/PrintingAssistant/main/scripts/install.ps1 | iex
  ```

What this installer does:
1. Prompts you for your **Install Folder** (defaults to `$HOME\PrintingAssistant` if you press `Enter`) and your **User Destination Folder** (defaults to `<InstallFolder>\PrintingAssistant_Output` — never `%APPDATA%`).
2. Downloads `PrintingAssistant-Windows-x86_64.zip` and `SHA256SUMS.txt` from the latest [GitHub Release](https://github.com/jasonperalta-code/PrintingAssistant/releases/latest) (handling private-repo API stream redirects safely on Windows PowerShell 5.1 & 7) and verifies the **SHA-256 checksum**.
3. Extracts `printing-assistant.exe` and `p1s_printing_assistant.py`, clears Windows Mark-of-the-Web (`Unblock-File`), and persists your chosen destination folder via `printing-assistant.exe set-destination`.
4. Optionally adds the install folder to your **User `PATH`**, exports the **native OrcaSlicer plugin** bundle into `<DestinationDir>\orca_plugins\p1s_printing_assistant`, and creates a **Desktop shortcut**.

---

### Option B: Custom-Folder / Unattended PowerShell Install

To specify custom drives/folders, pin a specific release tag (e.g., `-Version v0.1.0`), or run non-interactively:

```powershell
# Private repo parameterized install (via Git Credential Manager):
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$env:GITHUB_TOKEN = ([string](("protocol=https`nhost=github.com`n`n" | git credential fill) -match '^password=') -replace '^password=','').Trim()
& ([scriptblock]::Create((irm "https://api.github.com/repos/jasonperalta-code/PrintingAssistant/contents/scripts/install.ps1" -Headers @{ Authorization = "Bearer $env:GITHUB_TOKEN"; Accept = "application/vnd.github.raw"; "User-Agent" = "PowerShell" }))) `
  -InstallDir "D:\Tools\PrintingAssistant" `
  -DestinationDir "D:\3DPrinting\P1S_Workspace" `
  -AddToPath -CreateShortcut -ExportOrcaPlugin -Launch -NonInteractive

# Public repo parameterized install:
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/jasonperalta-code/PrintingAssistant/main/scripts/install.ps1))) `
  -InstallDir "D:\Tools\PrintingAssistant" `
  -DestinationDir "D:\3DPrinting\P1S_Workspace" `
  -AddToPath -CreateShortcut -ExportOrcaPlugin -Launch -NonInteractive
```

| `install.ps1` Parameter | Description |
| :--- | :--- |
| `-InstallDir <Path>` | Folder where `printing-assistant.exe` is installed. |
| `-DestinationDir <Path>` | User-specified Destination Folder for presets, custom brands, calibration `.3mf` plates, plugins, and camera stills (never `%APPDATA%`). |
| `-Version <Tag>` | Specific release tag to install (e.g., `v0.1.0`); defaults to `latest`. |
| `-GitHubToken <Token>` | Optional GitHub token for private repositories (auto-detected from `$env:GITHUB_TOKEN`, `gh auth token`, or Git Credential Manager when omitted). |
| `-AddToPath` | Adds `-InstallDir` to your Windows User `PATH` so `printing-assistant` works from any terminal. |
| `-ExportOrcaPlugin` | Exports the native OrcaSlicer Tab + Dock Panel extension into `<DestinationDir>\orca_plugins`. |
| `-CreateShortcut` | Creates a **P1S Printing Assistant** shortcut on your Windows Desktop. |
| `-FromSource` | Clones the repository and compiles `printing-assistant.exe` locally via Cargo instead of downloading the release `.zip`. |
| `-Launch` | Launches the native desktop GUI immediately after installation finishes. |
| `-NonInteractive` | Skips all `Read-Host` prompts (ideal for automated setup scripts). |

---

### Option C: Direct GitHub Release `.zip` Download via PowerShell

If you prefer manual extraction without running the installer script:

```powershell
$InstallDir = "D:\Tools\PrintingAssistant"
$DestDir    = "D:\3DPrinting\P1S_Workspace"
New-Item -ItemType Directory -Force -Path $InstallDir, $DestDir | Out-Null

Invoke-WebRequest "https://github.com/jasonperalta-code/PrintingAssistant/releases/latest/download/PrintingAssistant-Windows-x86_64.zip" `
  -OutFile "$env:TEMP\PrintingAssistant-Windows-x86_64.zip"
Expand-Archive -Path "$env:TEMP\PrintingAssistant-Windows-x86_64.zip" -DestinationPath $InstallDir -Force
Get-ChildItem $InstallDir -Recurse -File | Unblock-File

& "$InstallDir\printing-assistant.exe" set-destination "$DestDir"
& "$InstallDir\printing-assistant.exe"
```

---

### Option D: Build from Source on Windows (PowerShell + Rust)

From a local clone of the repository:

```powershell
Set-ExecutionPolicy -Scope Process -ExecutionPolicy Bypass -Force
.\scripts\build-windows.ps1 -DestinationDir "D:\3DPrinting\P1S_Workspace" -ExportOrcaPlugin
```

*(Pass `-BuildNativeWheel` as well if `maturin` (`pip install maturin`) is installed and you also want the compiled PyO3 `.whl` extension alongside the portable `.exe`.)*

---

## Desktop GUI Walkthrough

- **Launch**: Double-click `printing-assistant.exe`, or drag-and-drop any `.3mf` or `.stl` file directly onto `printing-assistant.exe` in Windows Explorer (or onto the open window).
- **Header Bar**: Pick your **Destination Folder** (`Choose Folder...`), click **Load Demo Bracket** to test-drive immediately, or click **Open .3MF / .STL**.
- **Left Sidebar**: Select **Filament Brand & Line** (or expand *Customize / Paste Brand Spool Specs* to paste a store listing or edit datasheet values), **P1S Nozzle**, **Build Plate**, **AMS / Creality Dryer Route**, **Print Intent**, and optional **Layer Height**.
- **Interactive 3D P1S Viewport**: Left-drag to orbit, scroll to zoom, inspect red `>45°` overhang highlighting and the front-left `18 × 28 mm` AMS cutter keep-out zone, and toggle **Compare Imported (0°)**.
- **7 Workflow Tabs**:
  1. *Orientation & Angle* — Click any ranked orientation or tilted printing angle to preview live.
  2. *Brand & Print Settings* — Complete process, support interface, thermal/fan presets, AMS zero-scar tips, and engineering rationales.
  3. *P1S + AMS + Dryer* — Color-coded hardware safety interlocks and Creality Dryer schedule.
  4. *High-Yield Calibration Suite* — Generate `.3mf` coupons and record real-world empirical data points.
  5. *Occasional Camera Check* — Single-still P1S LAN capture, saved photo inspection, and milestone timer.
  6. *Defect Troubleshooter* — Root-cause cards with 1-click preset remediation.
  7. *Destination & Slicer Sync* — Export Bambu/Orca presets, export the native OrcaSlicer plugin, or copy the G-code post-processing hook.

---

## Complete CLI Reference

```powershell
# 1. Set your persistent user-specified destination folder (never AppData):
printing-assistant.exe set-destination "D:\3DPrinting\P1S_Assistant"

# 2. List all built-in and custom calibrated filament brands:
printing-assistant.exe list-brands

# 3. Optimize a model for Creality Ender PETG at 0.24mm layer height, write .3mf & Bambu presets, and open in Bambu Studio:
printing-assistant.exe optimize plate.3mf -o "D:\3DPrinting\plate_p1s.3mf" `
  --nozzle 0.4s --brand creality-ender-petg --layer-height 0.24 --feed dryer-to-ams `
  --export-bambu --open-bambu

# 4. Auto-parse a pasted store listing / spool sticker and save it to your custom brand catalog:
printing-assistant.exe optimize hanger.stl `
  --spec-text "Creality Ender PETG 3D Printer Filament 1.75mm 1KG, 210-250C, Bed 70-80C, 1.23" `
  --save-brand

# 5. Generate the High-Yield Master Calibration Plate (.3mf):
printing-assistant.exe calibrate-generate --coupon master --brand creality-ender-petg --nozzle 0.4s

# 6. Record empirical test observations from the printed coupon to update brand parameters:
printing-assistant.exe calibrate-record --brand creality-ender-petg `
  --top-surface gaps --corners pinholes --support-snap loose-noodles `
  --matte-speed 135 --caliper-x 19.97 --caliper-y 19.99

# 7. Grab ONE occasional P1S chamber camera still (or pass `--image photo.jpg`) and inspect critical structures:
printing-assistant.exe camera-check --ip 192.168.1.120 --access-code 12345678 `
  --model plate.3mf --brand creality-ender-petg --progress 58

# 8. Print brand calibration sequence & defect troubleshooting guide:
printing-assistant.exe diagnose --brand creality-ender-petg --symptom tearing
```

---

## Slicer Integrations (Bambu Studio & Native OrcaSlicer Plugin)

### 1. Bambu Studio & OrcaSlicer G-Code Post-Processing Safety Guard
In Bambu Studio or OrcaSlicer, enable **Advanced** mode, go to **Process -> Others -> Post-processing scripts**, and paste:

```text
"D:\path\to\printing-assistant.exe" post-process
```

Every sliced G-code file is audited automatically—flagging accidental TPU + AMS slot (`M620 S0–S3`) assignments and clamping stray `M106 P2` P1S left-wall Aux fan commands to `0%` on PETG, ABS, ASA, and TPU.

### 2. Native OrcaSlicer Extension (`orca_plugin/p1s_printing_assistant.py`)
Export the plugin via GUI **Tab 7** or `printing-assistant.exe install-orca-plugin`, install/enable **P1S Printing Assistant** in **OrcaSlicer -> Plugins**, and gain three native capabilities inside OrcaSlicer:
- **`P1S Assistant` Main-Window Tab** (`orca.pages.PagesPluginCapabilityBase`) right beside *Prepare / Preview / Device*.
- **`Open P1S Docked Sidebar`** (`orca.host.ui.create_dock_panel`) docked alongside the 3D viewport, reading live plater meshes via `orca.host.model()` and live-reloading presets via `orca.host.preset.bundles.reload_local()`.
- **`P1S AMS and Aux Fan Safety Guard`** (`orca.slicing.SlicingPipelineCapabilityBase`) running automatically at `psGCodePostProcess`.

---

## License

MIT
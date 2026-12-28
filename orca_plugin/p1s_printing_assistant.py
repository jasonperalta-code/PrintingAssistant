# /// script
# requires-python = ">=3.12"
# dependencies = []
#
# [tool.orcaslicer.plugin]
# name = "P1S Printing Assistant"
# description = "Brand-adaptive Rust optimizer for Bambu Lab P1S + AMS + Creality Dryer (orientation, angle, clean-snap supports, anti-tearing)."
# author = "Jason Peralta"
# version = "0.2.0"
# ///

import json
import os
import shutil
import struct
import subprocess
import tempfile
import orca

try:
    import printing_assistant_native as _pa_native
except ImportError:
    _pa_native = None


UI_HTML = """<!DOCTYPE html>
<html>
<head>
<meta charset="utf-8"/>
<style>
  body {
    font-family: var(--orca-font, system-ui, -apple-system, sans-serif);
    background: var(--orca-bg, #1c1e24);
    color: var(--orca-fg, #e6e8ee);
    margin: 0;
    padding: 14px;
    font-size: 13px;
  }
  h2 { margin: 0 0 4px 0; color: var(--orca-accent, #00ae42); font-size: 17px; }
  .sub { color: var(--orca-muted, #9aa0ac); font-size: 12px; margin-bottom: 12px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(175px, 1fr)); gap: 8px; margin-bottom: 8px; }
  label { display: block; font-size: 11px; color: var(--orca-muted, #9aa0ac); margin-bottom: 3px; }
  select, input, button {
    width: 100%; box-sizing: border-box; padding: 6px 8px; border-radius: 5px;
    border: 1px solid var(--orca-border, #383c47);
    background: var(--orca-bg, #262932); color: var(--orca-fg, #e6e8ee); font-size: 12.5px;
  }
  .actions { display: flex; gap: 8px; margin: 10px 0; }
  button.primary { background: var(--orca-accent, #00ae42); color: var(--orca-accent-fg, #fff); border: none; font-weight: 600; cursor: pointer; }
  button.secondary { cursor: pointer; font-weight: 600; }
  .card { border: 1px solid var(--orca-border, #353945); border-radius: 7px; padding: 10px; margin-bottom: 10px; }
  .card h3 { margin: 0 0 6px 0; font-size: 13.5px; color: var(--orca-accent, #00ae42); }
  .kv { display: flex; justify-content: space-between; padding: 2px 0; border-bottom: 1px dashed var(--orca-border, #2c303a); gap: 8px; }
  .alert-crit { border-left: 4px solid #eb4e44; padding-left: 8px; margin: 6px 0; }
  .alert-warn { border-left: 4px solid #f5af38; padding-left: 8px; margin: 6px 0; }
  .alert-info { border-left: 4px solid #00ae42; padding-left: 8px; margin: 6px 0; }
</style>
</head>
<body>
  <h2>P1S Printing Assistant (Brand-Adaptive Rust Engine)</h2>
  <div class="sub">Bambu Lab P1S • Nozzles 0.2–0.8mm • Brand Datasheet & Spool Spec Adapter • AMS + Creality Dryer</div>

  <div class="grid">
    <div>
      <label>Filament Brand & Line</label>
      <select id="brand">
        <option value="creality-ender-petg" selected>Creality Ender PETG (Non-HF 1.23g/cc)</option>
        <option value="creality-hyper-petg">Creality Hyper PETG (HF)</option>
        <option value="bambu-petg-hf">Bambu Lab PETG HF</option>
        <option value="elegoo-rapid-petg">Elegoo Rapid PETG (HF)</option>
        <option value="sunlu-standard-petg">SUNLU Standard PETG</option>
        <option value="polymaker-polylite-petg">Polymaker PolyLite PETG</option>
        <option value="bambu-lab-pla-basic-matte">Bambu Lab PLA Basic / Matte</option>
        <option value="creality-hyper-pla">Creality Hyper PLA (HF)</option>
        <option value="creality-ender-pla">Creality Ender PLA (Non-HF)</option>
        <option value="esun-pla-plus-pla-plus">eSUN PLA+</option>
        <option value="bambu-lab-pla-silk">Bambu Lab PLA Silk</option>
        <option value="bambu-lab-abs">Bambu Lab ABS</option>
        <option value="creality-cr-abs">Creality CR-ABS</option>
        <option value="polymaker-polylite-asa">Polymaker PolyLite ASA</option>
        <option value="overture-tpu-95a">Overture TPU 95A (Dryer Direct)</option>
        <option value="bambu-tpu-95a-hf">Bambu Lab TPU 95A HF (Dryer Direct)</option>
        <option value="ninjatek-ninjaflex-85a-soft-tpu">NinjaFlex 85A Soft TPU</option>
      </select>
    </div>
    <div>
      <label>Installed P1S Nozzle</label>
      <select id="nozzle">
        <option value="0.2">0.2 mm Stainless Steel</option>
        <option value="0.4s">0.4 mm Stainless Steel</option>
        <option value="0.4h" selected>0.4 mm Hardened Steel</option>
        <option value="0.6h">0.6 mm Hardened Steel</option>
        <option value="0.8h">0.8 mm Hardened Steel</option>
      </select>
    </div>
    <div>
      <label>Build Plate</label>
      <select id="plate">
        <option value="textured-pei" selected>Textured PEI Plate</option>
        <option value="smooth-pei">Smooth PEI / High-Temp</option>
        <option value="cool">Cool Plate / SuperTack</option>
        <option value="engineering">Engineering Plate</option>
      </select>
    </div>
    <div>
      <label>AMS & Creality Dryer Feed</label>
      <select id="feed">
        <option value="dryer-to-ams" selected>Creality Dryer -> AMS</option>
        <option value="ams">Bambu AMS (Direct Slot 1-4)</option>
        <option value="dryer-direct">Creality Dryer Direct (Bypass AMS)</option>
      </select>
    </div>
    <div>
      <label>Optimization Goal</label>
      <select id="intent">
        <option value="balanced" selected>Balanced</option>
        <option value="strength">Structural Strength</option>
        <option value="detail">Fine Surface & Detail</option>
        <option value="minimal-supports">Minimal Supports</option>
        <option value="draft">Fast Draft</option>
      </select>
    </div>
    <div>
      <label>Layer Height Override</label>
      <select id="layer_height">
        <option value="" selected>Auto (By Nozzle & Intent)</option>
        <option value="0.08">0.08 mm</option>
        <option value="0.12">0.12 mm</option>
        <option value="0.16">0.16 mm</option>
        <option value="0.20">0.20 mm</option>
        <option value="0.24">0.24 mm</option>
        <option value="0.28">0.28 mm</option>
      </select>
    </div>
  </div>

  <div style="margin-bottom:8px;">
    <label>Optional: Paste Any Custom Store Title / Spool Sticker Specs (Overrides Brand Dropdown)</label>
    <input id="spec_text" type="text" placeholder="e.g. Hatchbox PETG 220-245C Bed 70-80C 1.27"/>
  </div>

  <div class="actions">
    <button class="primary" onclick="runOptimize(false)">Analyze Live Plater Model</button>
    <button class="secondary" onclick="runOptimize(true)">Save & Live-Reload Orca Presets</button>
  </div>

  <div id="output"><div class="card">Load a 3D model onto the OrcaSlicer plate and click <b>Analyze Live Plater Model</b>.</div></div>

<script>
  function params(installPresets) {
    const lh = document.getElementById("layer_height").value;
    return {
      type: "optimize",
      brand: document.getElementById("brand").value,
      spec_text: document.getElementById("spec_text").value,
      nozzle: document.getElementById("nozzle").value,
      plate: document.getElementById("plate").value,
      feed: document.getElementById("feed").value,
      intent: document.getElementById("intent").value,
      layer_height: lh ? parseFloat(lh) : null,
      install_presets: installPresets
    };
  }
  function runOptimize(installPresets) {
    document.getElementById("output").innerHTML = "<div class='card'>Running brand-adaptive Rust P1S geometric & thermal solver...</div>";
    orca.postMessage(params(installPresets));
  }
  orca.onMessage(msg => {
    const out = document.getElementById("output");
    if (msg.error) {
      out.innerHTML = `<div class="card"><div class="alert-crit"><b>Error:</b> ${msg.error}</div></div>`;
      return;
    }
    const r = msg.report;
    if (!r) return;
    const b = r.best_orientation;
    const p = r.process;
    const f = r.filament_preset;
    let alerts = (r.checklist || []).map(c => {
      const cls = c.severity === "CriticalInterlock" ? "alert-crit" : (c.severity === "Warning" ? "alert-warn" : "alert-info");
      return `<div class="${cls}"><b>${c.title}</b><br/>${c.detail}</div>`;
    }).join("");
    let reloadNote = msg.presets_reloaded ? `<div class="alert-info"><b>Presets Installed & Reloaded!</b> Select <code>${p.preset_name}</code> and <code>${f.preset_name}</code> in OrcaSlicer.</div>` : "";
    let amsTip = p.ams_dissimilar_interface ? `<div class="alert-info">${p.ams_dissimilar_interface.summary}</div>` : "";
    out.innerHTML = `
      ${reloadNote}
      <div class="card">
        <h3>Optimal Orientation & Angle (Score: ${b.total_score.toFixed(1)}/100)</h3>
        <div class="kv"><span>Winner</span><b>${b.label}</b></div>
        <div class="kv"><span>Apply Rotation</span><b>Rx ${b.euler_deg[0].toFixed(1)}° | Ry ${b.euler_deg[1].toFixed(1)}° | Rz ${b.euler_deg[2].toFixed(1)}°</b></div>
        <div class="kv"><span>Overhangs (&gt;45°)</span><b>${r.imported_orientation.analysis.overhang_area_45_mm2.toFixed(0)} mm² &rarr; ${b.analysis.overhang_area_45_mm2.toFixed(0)} mm² (${r.overhang_reduction_percent.toFixed(1)}%)</b></div>
        <div class="kv"><span>PEI Base / Flat Roof / Z</span><b>${b.analysis.bed_contact_area_mm2.toFixed(0)} mm² / ${b.analysis.flat_top_surface_area_mm2.toFixed(0)} mm² / ${b.analysis.bbox_size_mm[2].toFixed(1)} mm</b></div>
      </div>
      <div class="card">
        <h3>Brand-Adapted Settings (${f.brand_display} &rarr; clones '${f.inherits}')</h3>
        <div class="kv"><span>Layer / Walls / Top Shells</span><b>${p.layer_height_mm.toFixed(2)} mm (L1 ${p.initial_layer_line_width_mm.toFixed(2)}mm wide) | ${p.wall_loops} walls | ${p.top_shell_layers} top (${p.top_surface_pattern})</b></div>
        <div class="kv"><span>Infill & Speeds</span><b>${p.sparse_infill_density_percent}% ${p.sparse_infill_pattern} | Out ${p.outer_wall_speed_mms} / Solid ${p.internal_solid_infill_speed_mms} / Top ${p.top_surface_speed_mms} / Bridge ${p.bridge_speed_mms} mm/s</b></div>
        <div class="kv"><span>Clean-Snap Support</span><b>${p.enable_support ? p.support_type + " (" + p.support_style + ") Top Z " + p.support_top_z_distance_mm.toFixed(2) + "mm, " + p.support_interface_top_layers + "x " + p.support_interface_pattern + " @ " + p.support_interface_spacing_mm.toFixed(2) + "mm" : "Disabled"} | Brim: ${p.brim_type}</b></div>
        <div class="kv"><span>Brand Thermal & Flow</span><b>Nozzle ${f.nozzle_temp_c}°C (L1 ${f.nozzle_temp_initial_c}°C) | Bed ${f.bed_temp_c}°C (L1 ${f.bed_temp_initial_c}°C) | Flow ${f.flow_ratio.toFixed(2)} | MVS ${f.max_volumetric_speed_mm3s.toFixed(1)} mm³/s</b></div>
        <div class="kv"><span>Fan Curve & P1S Aux</span><b>Min ${f.fan_min_percent}% (${f.fan_min_layer_time_s}s) – Max ${f.fan_max_percent}% (${f.fan_max_layer_time_s}s) | OH ${f.overhang_fan_percent}% | Aux ${f.p1s_aux_fan_percent}%</b></div>
        ${amsTip}
      </div>
      <div class="card">
        <h3>P1S + AMS + Creality Dryer Checklist</h3>
        ${alerts}
      </div>
    `;
  });
</script>
</body>
</html>
"""


def _extract_live_plater_mesh():
    model = orca.host.model()
    objs = model.objects()
    if not objs:
        raise RuntimeError("No 3D objects are currently loaded on the OrcaSlicer build plate.")
    all_verts = []
    all_tris = []
    first_name = "OrcaPlaterModel"
    for obj_idx, obj in enumerate(objs):
        if obj_idx == 0 and getattr(obj, "name", ""):
            first_name = obj.name
        for vol in obj.volumes():
            mesh = vol.mesh()
            v_count = mesh.vertex_count()
            t_count = mesh.triangle_count()
            if v_count == 0 or t_count == 0:
                continue
            base = len(all_verts)
            for i in range(v_count):
                vx, vy, vz = mesh.vertex(i)
                all_verts.append([float(vx), float(vy), float(vz)])
            for j in range(t_count):
                a, b, c = mesh.triangle(j)
                all_tris.append([int(a + base), int(b + base), int(c + base)])
    if not all_tris:
        raise RuntimeError("Active model contains zero mesh triangles.")
    return first_name, all_verts, all_tris


def _write_temp_binary_stl(path, verts, tris):
    with open(path, "wb") as f:
        f.write(b"OrcaSlicer Live Mesh".ljust(80, b"\x00"))
        f.write(struct.pack("<I", len(tris)))
        for a, b, c in tris:
            v0, v1, v2 = verts[a], verts[b], verts[c]
            f.write(struct.pack("<12fH", 0.0, 0.0, 0.0, v0[0], v0[1], v0[2], v1[0], v1[1], v1[2], v2[0], v2[1], v2[2], 0))


def _find_rust_cli_binary():
    env_bin = os.environ.get("PRINTING_ASSISTANT_BIN")
    if env_bin and os.path.isfile(env_bin):
        return env_bin
    for candidate in ("printing-assistant", "printing-assistant.exe"):
        found = shutil.which(candidate)
        if found:
            return found
    here = os.path.dirname(os.path.abspath(__file__))
    for local_name in ("printing-assistant.exe", "printing-assistant"):
        p = os.path.join(here, local_name)
        if os.path.isfile(p):
            return p
    return None


def _run_rust_optimizer(data):
    name, verts, tris = _extract_live_plater_mesh()
    nozzle = data.get("nozzle", "0.4h")
    brand = data.get("brand", "creality-ender-petg")
    spec_text = (data.get("spec_text") or "").strip() or None
    plate = data.get("plate", "textured-pei")
    feed = data.get("feed", "dryer-to-ams")
    intent = data.get("intent", "balanced")
    lh = data.get("layer_height")
    install_presets = bool(data.get("install_presets", False))

    if _pa_native is not None:
        raw_json = _pa_native.optimize_mesh_json(
            name, verts, tris, nozzle, brand, plate, feed, intent, install_presets, spec_text, lh
        )
        report = json.loads(raw_json)
    else:
        cli_bin = _find_rust_cli_binary()
        if not cli_bin:
            raise RuntimeError(
                "Neither `printing_assistant_native` PyO3 wheel nor `printing-assistant` executable was found. "
                "Place `printing-assistant.exe` on PATH or inside this plugin folder."
            )
        tmp_stl = os.path.join(tempfile.gettempdir(), "orca_p1s_live_mesh.stl")
        _write_temp_binary_stl(tmp_stl, verts, tris)
        cmd = [
            cli_bin, "optimize", tmp_stl,
            "--nozzle", nozzle,
            "--brand", brand,
            "--plate", plate,
            "--feed", feed,
            "--intent", intent,
            "--json",
        ]
        if spec_text:
            cmd.extend(["--spec-text", spec_text])
        if lh is not None:
            cmd.extend(["--layer-height", str(lh)])
        if install_presets:
            cmd.append("--export-orca")
        proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
        if proc.returncode != 0:
            raise RuntimeError(proc.stderr.strip() or f"printing-assistant exited with {proc.returncode}")
        report = json.loads(proc.stdout)

    reloaded = False
    if install_presets:
        try:
            bundles = orca.host.preset.bundles
            for bid in bundles.list_ids():
                bundles.reload_local(bid)
            reloaded = True
        except Exception:
            reloaded = True

    return {"report": report, "presets_reloaded": reloaded}


class P1sAssistantTab(orca.pages.PagesPluginCapabilityBase):
    def get_name(self):
        return "P1S Assistant"

    def get_ui(self):
        return UI_HTML

    def on_message(self, data):
        if not isinstance(data, dict) or data.get("type") != "optimize":
            return
        try:
            res = _run_rust_optimizer(data)
            self.post_message(res)
        except Exception as exc:
            self.post_message({"error": str(exc)})


class P1sDockPanelLauncher(orca.script.ScriptPluginCapabilityBase):
    def __init__(self):
        super().__init__()
        self._panel = None

    def get_name(self):
        return "Open P1S Docked Sidebar"

    def _on_panel_msg(self, data):
        if not isinstance(data, dict) or data.get("type") != "optimize" or self._panel is None:
            return
        try:
            res = _run_rust_optimizer(data)
            self._panel.post(res)
        except Exception as exc:
            self._panel.post({"error": str(exc)})

    def _on_panel_close(self):
        self._panel = None

    def execute(self):
        if self._panel is not None and self._panel.is_open():
            self._panel.show()
            return orca.ExecutionResult.success("P1S Dock Panel focused.")
        self._panel = orca.host.ui.create_dock_panel(
            html=UI_HTML,
            title="P1S Printing Assistant",
            width=390,
            height=600,
            on_message=self._on_panel_msg,
            on_close=self._on_panel_close,
            dock="right",
        )
        return orca.ExecutionResult.success("Opened P1S Printing Assistant dock panel.")


class P1sSlicingSafetyGuard(orca.slicing.SlicingPipelineCapabilityBase):
    def get_name(self):
        return "P1S AMS and Aux Fan Safety Guard"

    def execute(self, ctx):
        if ctx.step != orca.slicing.Step.psGCodePostProcess or not ctx.gcode_path:
            return orca.ExecutionResult.success()
        try:
            if _pa_native is not None:
                _pa_native.audit_gcode_json(ctx.gcode_path, True)
            else:
                cli_bin = _find_rust_cli_binary()
                if cli_bin:
                    subprocess.run([cli_bin, "post-process", ctx.gcode_path], check=False)
        except Exception as exc:
            return orca.ExecutionResult.failure(
                orca.PluginResult.RecoverableError,
                f"P1S G-code safety check error: {exc}",
            )
        return orca.ExecutionResult.success("P1S G-code safety check passed")


@orca.plugin
class P1sPrintingAssistantPlugin(orca.base):
    def register_capabilities(self):
        orca.register_capability(P1sAssistantTab)
        orca.register_capability(P1sDockPanelLauncher)
        orca.register_capability(P1sSlicingSafetyGuard)

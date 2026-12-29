use crate::mesh::{Affine3mf, Mat3, P1S_BED_X, P1S_BED_Y, TriangleMesh, Vec3};
use crate::optimizer::OptimizationReport;
use crate::slicer_integration::{build_filament_preset_json, build_process_preset_json};
use anyhow::{Context, Result, bail};
use quick_xml::Reader;
use quick_xml::events::Event;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// One individual build-plate item/object inside a `.3mf` or `.stl` project.
#[derive(Debug, Clone)]
pub struct LoadedBuildPart {
    pub object_id: String,
    pub name: String,
    /// World-space mesh for this individual build item.
    pub mesh: TriangleMesh,
}

/// Loaded `.3mf` or `.stl` project representation.
#[derive(Debug, Clone)]
pub struct LoadedProject {
    pub source_format: ProjectFormat,
    pub name: String,
    /// Combined world-space mesh in the project's current build orientation.
    pub mesh: TriangleMesh,
    /// Individual build-plate items (1 for STL / single-object 3MF, >1 for multi-part 3MF plates).
    pub parts: Vec<LoadedBuildPart>,
    /// Embedded `Metadata/project_settings.config` JSON from Bambu Studio / OrcaSlicer, if present.
    pub embedded_project_settings: Option<Map<String, Value>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectFormat {
    Stl,
    ThreeMf,
}

/// Explicit `.3MF` mutation & embedding options controlled from the `.3MF File Modifiers` section.
#[derive(Debug, Clone, Copy)]
pub struct ThreeMfExportOptions<'a> {
    pub source_path: Option<&'a Path>,
    /// When `true`, rotates the model (or each build item in place on multi-part plates) to `rotation`.
    /// When `false`, preserves the exact imported build-plate layout untouched.
    pub modify_orientation: bool,
    pub rotation: Mat3,
    pub parts: Option<&'a [LoadedBuildPart]>,
    /// Embeds the optimized Print Settings (Process profile) into `Metadata/project_settings.config`
    /// (`different_settings_to_system[0]`) and `Metadata/PrintingAssistant_Print_Settings.json`.
    pub include_process_settings: bool,
    /// Embeds the tuned Filament Profile into `Metadata/project_settings.config`
    /// (`different_settings_to_system[1..=N]`) and `Metadata/PrintingAssistant_Filament_Profile.json`.
    pub include_filament_profile: bool,
    pub report: Option<&'a OptimizationReport>,
}

#[derive(Debug, Default, Clone)]
struct ParsedObject {
    name: Option<String>,
    mesh: Option<TriangleMesh>,
    components: Vec<ComponentRef>,
}

#[derive(Debug, Clone)]
struct ComponentRef {
    path: Option<String>,
    object_id: String,
    transform: Affine3mf,
}

#[derive(Debug, Clone)]
struct BuildItem {
    object_id: String,
    transform: Affine3mf,
}

#[derive(Debug, Default)]
struct ParsedModelDoc {
    unit_scale_to_mm: f32,
    objects: HashMap<String, ParsedObject>,
    build_items: Vec<BuildItem>,
}

fn normalize_zip_path(p: &str) -> String {
    p.replace('\\', "/").trim_start_matches('/').to_string()
}

fn unit_to_mm(unit: &str) -> f32 {
    match unit.trim().to_ascii_lowercase().as_str() {
        "micron" => 0.001,
        "millimeter" | "" => 1.0,
        "centimeter" => 10.0,
        "inch" => 25.4,
        "foot" => 304.8,
        "meter" => 1000.0,
        _ => 1.0,
    }
}

fn local_tag_name(raw: &[u8]) -> &[u8] {
    match raw.iter().rposition(|&b| b == b':') {
        Some(pos) => &raw[pos + 1..],
        None => raw,
    }
}

fn parse_3mf_model_xml(xml: &str) -> Result<ParsedModelDoc> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut doc = ParsedModelDoc {
        unit_scale_to_mm: 1.0,
        ..Default::default()
    };

    let mut cur_obj_id: Option<String> = None;
    let mut cur_obj = ParsedObject::default();
    let mut in_mesh = false;
    let mut cur_vertices: Vec<[f32; 3]> = Vec::new();
    let mut cur_triangles: Vec<[u32; 3]> = Vec::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => {
                let qname = e.name();
                let tag = local_tag_name(qname.as_ref());
                match tag {
                    b"model" => {
                        for attr in e.attributes().flatten() {
                            if local_tag_name(attr.key.as_ref()) == b"unit"
                                && let Ok(val) = attr.unescape_value()
                            {
                                doc.unit_scale_to_mm = unit_to_mm(&val);
                            }
                        }
                    }
                    b"object" => {
                        let mut id = String::new();
                        let mut name = None;
                        for attr in e.attributes().flatten() {
                            let k = local_tag_name(attr.key.as_ref());
                            if k == b"id" {
                                id = attr.unescape_value().unwrap_or_default().into_owned();
                            } else if k == b"name" {
                                name = attr.unescape_value().ok().map(|v| v.into_owned());
                            }
                        }
                        cur_obj_id = Some(id);
                        cur_obj = ParsedObject {
                            name,
                            mesh: None,
                            components: Vec::new(),
                        };
                    }
                    b"mesh" => {
                        in_mesh = true;
                        cur_vertices.clear();
                        cur_triangles.clear();
                    }
                    b"vertex" if in_mesh => {
                        let (mut x, mut y, mut z) = (0.0f32, 0.0f32, 0.0f32);
                        for attr in e.attributes().flatten() {
                            match local_tag_name(attr.key.as_ref()) {
                                b"x" => {
                                    x = attr
                                        .unescape_value()
                                        .ok()
                                        .and_then(|s| s.parse().ok())
                                        .unwrap_or(0.0);
                                }
                                b"y" => {
                                    y = attr
                                        .unescape_value()
                                        .ok()
                                        .and_then(|s| s.parse().ok())
                                        .unwrap_or(0.0);
                                }
                                b"z" => {
                                    z = attr
                                        .unescape_value()
                                        .ok()
                                        .and_then(|s| s.parse().ok())
                                        .unwrap_or(0.0);
                                }
                                _ => {}
                            }
                        }
                        let s = doc.unit_scale_to_mm;
                        let vx = if x.is_finite() { x * s } else { 0.0 };
                        let vy = if y.is_finite() { y * s } else { 0.0 };
                        let vz = if z.is_finite() { z * s } else { 0.0 };
                        cur_vertices.push([vx, vy, vz]);
                    }
                    b"triangle" if in_mesh => {
                        let (mut v1, mut v2, mut v3) = (0u32, 0u32, 0u32);
                        for attr in e.attributes().flatten() {
                            match local_tag_name(attr.key.as_ref()) {
                                b"v1" => {
                                    v1 = attr
                                        .unescape_value()
                                        .ok()
                                        .and_then(|s| s.parse().ok())
                                        .unwrap_or(0);
                                }
                                b"v2" => {
                                    v2 = attr
                                        .unescape_value()
                                        .ok()
                                        .and_then(|s| s.parse().ok())
                                        .unwrap_or(0);
                                }
                                b"v3" => {
                                    v3 = attr
                                        .unescape_value()
                                        .ok()
                                        .and_then(|s| s.parse().ok())
                                        .unwrap_or(0);
                                }
                                _ => {}
                            }
                        }
                        cur_triangles.push([v1, v2, v3]);
                    }
                    b"component" if cur_obj_id.is_some() => {
                        let mut path = None;
                        let mut object_id = String::new();
                        let mut transform = Affine3mf::IDENTITY;
                        for attr in e.attributes().flatten() {
                            match local_tag_name(attr.key.as_ref()) {
                                b"path" => {
                                    path = attr
                                        .unescape_value()
                                        .ok()
                                        .map(|s| normalize_zip_path(&s));
                                }
                                b"objectid" => {
                                    object_id =
                                        attr.unescape_value().unwrap_or_default().into_owned();
                                }
                                b"transform" => {
                                    if let Ok(val) = attr.unescape_value()
                                        && let Some(mut tf) = Affine3mf::parse_3mf_str(&val)
                                    {
                                        tf.translation = tf.translation.scale(doc.unit_scale_to_mm);
                                        transform = tf;
                                    }
                                }
                                _ => {}
                            }
                        }
                        cur_obj.components.push(ComponentRef {
                            path,
                            object_id,
                            transform,
                        });
                    }
                    b"item" => {
                        let mut object_id = String::new();
                        let mut transform = Affine3mf::IDENTITY;
                        for attr in e.attributes().flatten() {
                            match local_tag_name(attr.key.as_ref()) {
                                b"objectid" => {
                                    object_id =
                                        attr.unescape_value().unwrap_or_default().into_owned();
                                }
                                b"transform" => {
                                    if let Ok(val) = attr.unescape_value()
                                        && let Some(mut tf) = Affine3mf::parse_3mf_str(&val)
                                    {
                                        tf.translation = tf.translation.scale(doc.unit_scale_to_mm);
                                        transform = tf;
                                    }
                                }
                                _ => {}
                            }
                        }
                        if !object_id.is_empty() {
                            doc.build_items.push(BuildItem {
                                object_id,
                                transform,
                            });
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::End(ref e)) => {
                let qname = e.name();
                let tag = local_tag_name(qname.as_ref());
                match tag {
                    b"mesh" => {
                        in_mesh = false;
                        let vlen = cur_vertices.len() as u32;
                        cur_triangles.retain(|&[a, b, c]| {
                            a < vlen && b < vlen && c < vlen && a != b && b != c && a != c
                        });
                        if !cur_vertices.is_empty() && !cur_triangles.is_empty() {
                            cur_obj.mesh = Some(TriangleMesh {
                                name: cur_obj
                                    .name
                                    .clone()
                                    .unwrap_or_else(|| "mesh".to_string()),
                                vertices: std::mem::take(&mut cur_vertices),
                                triangles: std::mem::take(&mut cur_triangles),
                            });
                        }
                    }
                    b"object" => {
                        if let Some(id) = cur_obj_id.take() {
                            doc.objects.insert(id, std::mem::take(&mut cur_obj));
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(err) => bail!("Invalid XML in 3MF model file: {}", err),
            _ => {}
        }
    }

    Ok(doc)
}

fn find_doc_case_insensitive<'a>(
    docs: &'a HashMap<String, ParsedModelDoc>,
    key: &str,
) -> Option<(&'a str, &'a ParsedModelDoc)> {
    if let Some((k, v)) = docs.get_key_value(key) {
        return Some((k.as_str(), v));
    }
    docs.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(k, v)| (k.as_str(), v))
}

fn resolve_object_meshes(
    docs: &HashMap<String, ParsedModelDoc>,
    doc_key: &str,
    object_id: &str,
    parent_tf: Affine3mf,
    depth: usize,
    out: &mut Vec<TriangleMesh>,
) {
    if depth > 12 {
        return;
    }
    let Some((resolved_key, doc)) = find_doc_case_insensitive(docs, doc_key) else {
        return;
    };
    let Some(obj) = doc.objects.get(object_id) else {
        return;
    };
    if let Some(ref mesh) = obj.mesh {
        out.push(mesh.transformed(parent_tf));
    }
    for comp in &obj.components {
        let target_doc = comp.path.as_deref().unwrap_or(resolved_key);
        let child_tf = Affine3mf::compose(parent_tf, comp.transform);
        resolve_object_meshes(docs, target_doc, &comp.object_id, child_tf, depth + 1, out);
    }
}

pub fn load_3mf_file(path: &Path) -> Result<LoadedProject> {
    let bytes =
        fs::read(path).with_context(|| format!("Failed to read 3MF file {}", path.display()))?;
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("project")
        .to_string();
    parse_3mf_bytes(&bytes, name)
}

pub fn parse_3mf_bytes(bytes: &[u8], project_name: String) -> Result<LoadedProject> {
    let cursor = Cursor::new(bytes);
    let mut zip = ZipArchive::new(cursor).context("File is not a valid 3MF ZIP archive")?;

    let mut docs: HashMap<String, ParsedModelDoc> = HashMap::new();
    let mut main_doc_key: Option<String> = None;
    let mut embedded_project_settings: Option<Map<String, Value>> = None;

    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let entry_name = normalize_zip_path(entry.name());
        if entry_name.to_ascii_lowercase().ends_with(".model") {
            let mut xml = String::new();
            entry.read_to_string(&mut xml)?;
            let parsed = parse_3mf_model_xml(&xml)
                .with_context(|| format!("Failed parsing 3MF entry {}", entry_name))?;
            if entry_name.eq_ignore_ascii_case("3D/3dmodel.model") || main_doc_key.is_none() {
                main_doc_key = Some(entry_name.clone());
            }
            docs.insert(entry_name, parsed);
        } else if entry_name.eq_ignore_ascii_case("Metadata/project_settings.config") {
            let mut json_text = String::new();
            if entry.read_to_string(&mut json_text).is_ok()
                && let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&json_text)
            {
                embedded_project_settings = Some(map);
            }
        }
    }

    let Some(root_key) = main_doc_key else {
        bail!("3MF archive contains no .model geometry entries");
    };

    let mut build_parts: Vec<LoadedBuildPart> = Vec::new();
    let mut resolved_parts: Vec<TriangleMesh> = Vec::new();

    if let Some(root_doc) = docs.get(&root_key) {
        if !root_doc.build_items.is_empty() {
            for (idx, item) in root_doc.build_items.iter().enumerate() {
                let mut item_meshes = Vec::new();
                resolve_object_meshes(
                    &docs,
                    &root_key,
                    &item.object_id,
                    item.transform,
                    0,
                    &mut item_meshes,
                );
                if !item_meshes.is_empty() {
                    let obj_name = root_doc
                        .objects
                        .get(&item.object_id)
                        .and_then(|o| o.name.clone())
                        .unwrap_or_else(|| format!("Part_{}", idx + 1));
                    let merged_item = TriangleMesh::merge_many(&obj_name, &item_meshes);
                    resolved_parts.extend(item_meshes);
                    build_parts.push(LoadedBuildPart {
                        object_id: item.object_id.clone(),
                        name: obj_name,
                        mesh: merged_item,
                    });
                }
            }
        } else {
            for (idx, obj_id) in root_doc.objects.keys().enumerate() {
                let mut item_meshes = Vec::new();
                resolve_object_meshes(
                    &docs,
                    &root_key,
                    obj_id,
                    Affine3mf::IDENTITY,
                    0,
                    &mut item_meshes,
                );
                if !item_meshes.is_empty() {
                    let obj_name = format!("Part_{}", idx + 1);
                    let merged_item = TriangleMesh::merge_many(&obj_name, &item_meshes);
                    resolved_parts.extend(item_meshes);
                    build_parts.push(LoadedBuildPart {
                        object_id: obj_id.clone(),
                        name: obj_name,
                        mesh: merged_item,
                    });
                }
            }
        }
    }

    if resolved_parts.is_empty() {
        for doc in docs.values() {
            for (obj_id, obj) in &doc.objects {
                if let Some(ref m) = obj.mesh {
                    resolved_parts.push(m.clone());
                    build_parts.push(LoadedBuildPart {
                        object_id: obj_id.clone(),
                        name: m.name.clone(),
                        mesh: m.clone(),
                    });
                }
            }
        }
    }

    if resolved_parts.is_empty() {
        bail!("3MF archive contained no triangle mesh geometry");
    }

    let merged = TriangleMesh::merge_many(project_name.clone(), &resolved_parts);
    Ok(LoadedProject {
        source_format: ProjectFormat::ThreeMf,
        name: project_name,
        mesh: merged,
        parts: build_parts,
        embedded_project_settings,
    })
}

/// Auto-loads either `.3mf` or `.stl` by extension or magic bytes.
pub fn load_project(path: &Path) -> Result<LoadedProject> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if ext == "3mf" {
        return load_3mf_file(path);
    }
    if ext == "stl" {
        let mesh = crate::io_stl::load_stl_file(path)?;
        let part = LoadedBuildPart {
            object_id: "1".into(),
            name: mesh.name.clone(),
            mesh: mesh.clone(),
        };
        return Ok(LoadedProject {
            source_format: ProjectFormat::Stl,
            name: mesh.name.clone(),
            mesh,
            parts: vec![part],
            embedded_project_settings: None,
        });
    }

    let head = fs::read(path).with_context(|| format!("Cannot read {}", path.display()))?;
    if head.starts_with(b"PK\x03\x04") {
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("project")
            .to_string();
        parse_3mf_bytes(&head, name)
    } else {
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("model")
            .to_string();
        let mesh = crate::io_stl::parse_stl_bytes(&head, name.clone())?;
        let part = LoadedBuildPart {
            object_id: "1".into(),
            name: name.clone(),
            mesh: mesh.clone(),
        };
        Ok(LoadedProject {
            source_format: ProjectFormat::Stl,
            name,
            mesh,
            parts: vec![part],
            embedded_project_settings: None,
        })
    }
}

/// Computes the world-space delta `Affine3mf` that rotates `mesh` by `rotation` and drops it flush
/// onto the Bambu Lab P1S build plate center `(128, 128, 0)`.
pub fn compute_p1s_bed_placement_transform(mesh: &TriangleMesh, rotation: Mat3) -> Affine3mf {
    compute_target_xy_bed_transform(mesh, rotation, P1S_BED_X * 0.5, P1S_BED_Y * 0.5)
}

/// Computes the world-space delta `Affine3mf` that rotates `mesh` by `rotation`, keeps its XY center
/// at `(target_cx, target_cy)`, and drops its bottom `min_z` flush onto `Z = 0`.
pub fn compute_target_xy_bed_transform(
    mesh: &TriangleMesh,
    rotation: Mat3,
    target_cx: f32,
    target_cy: f32,
) -> Affine3mf {
    let mut rx_min = f32::INFINITY;
    let mut rx_max = f32::NEG_INFINITY;
    let mut ry_min = f32::INFINITY;
    let mut ry_max = f32::NEG_INFINITY;
    let mut rz_min = f32::INFINITY;

    for &v in &mesh.vertices {
        let p = rotation.transform(Vec3::from_array(v));
        rx_min = rx_min.min(p.x);
        rx_max = rx_max.max(p.x);
        ry_min = ry_min.min(p.y);
        ry_max = ry_max.max(p.y);
        rz_min = rz_min.min(p.z);
    }

    if !rz_min.is_finite() {
        return Affine3mf::IDENTITY;
    }

    let cx = 0.5 * (rx_min + rx_max);
    let cy = 0.5 * (ry_min + ry_max);
    Affine3mf {
        linear: rotation,
        translation: Vec3::new(target_cx - cx, target_cy - cy, -rz_min),
    }
}

/// Ensures `3D/3dmodel.model` contains `<metadata name="BambuStudio:3mfVersion">1</metadata>` so Bambu Studio
/// and OrcaSlicer load `Metadata/project_settings.config` even when patching a generic CAD `.3mf`.
fn ensure_bambu_3mf_version_metadata(xml: &str) -> String {
    if xml.contains("BambuStudio:3mfVersion") {
        return xml.to_string();
    }
    if let Some(model_idx) = xml.find("<model ")
        && let Some(end_rel) = xml[model_idx..].find('>')
    {
        let insert_at = model_idx + end_rel + 1;
        let mut out = String::with_capacity(xml.len() + 140);
        let model_open = &xml[model_idx..insert_at];
        if !model_open.contains("xmlns:BambuStudio") {
            out.push_str(&xml[..insert_at - 1]);
            out.push_str(" xmlns:BambuStudio=\"http://schemas.bambulab.com/package/2021\">");
        } else {
            out.push_str(&xml[..insert_at]);
        }
        out.push_str("\n  <metadata name=\"BambuStudio:3mfVersion\">1</metadata>");
        out.push_str(&xml[insert_at..]);
        return out;
    }
    xml.to_string()
}

/// Patches `<item ... transform="..."/>` tags inside `3D/3dmodel.model` XML using either per-item
/// in-place rotations (for multi-part plates) or a single plate-centered `delta_tf`.
fn patch_3mf_build_items_xml(xml: &str, per_item_deltas: &[Affine3mf], fallback_tf: Affine3mf) -> String {
    let mut out = String::with_capacity(xml.len() + 256);
    let mut rest = xml;
    let mut item_idx = 0usize;

    while let Some(item_pos) = rest.find("<item ") {
        out.push_str(&rest[..item_pos]);
        let after_start = &rest[item_pos..];
        let Some(end_pos) = after_start.find('>') else {
            out.push_str(after_start);
            return out;
        };
        let tag_str = &after_start[..=end_pos];
        let tf = per_item_deltas.get(item_idx).copied().unwrap_or(fallback_tf);
        let patched_tag = patch_single_item_tag(tag_str, tf);
        out.push_str(&patched_tag);
        rest = &after_start[end_pos + 1..];
        item_idx += 1;
    }
    out.push_str(rest);
    out
}

fn patch_single_item_tag(tag: &str, delta_tf: Affine3mf) -> String {
    if let Some(tf_idx) = tag.find("transform=\"") {
        let val_start = tf_idx + "transform=\"".len();
        if let Some(val_end_rel) = tag[val_start..].find('"') {
            let val_end = val_start + val_end_rel;
            let old_tf =
                Affine3mf::parse_3mf_str(&tag[val_start..val_end]).unwrap_or(Affine3mf::IDENTITY);
            let new_tf = Affine3mf::compose(delta_tf, old_tf);
            let mut res = String::with_capacity(tag.len() + 64);
            res.push_str(&tag[..val_start]);
            res.push_str(&new_tf.to_3mf_string());
            res.push_str(&tag[val_end..]);
            return res;
        }
    }
    let tf_attr = format!(" transform=\"{}\"", delta_tf.to_3mf_string());
    if let Some(close_idx) = tag.rfind("/>") {
        let mut res = String::with_capacity(tag.len() + tf_attr.len());
        res.push_str(&tag[..close_idx]);
        res.push_str(&tf_attr);
        res.push_str("/>");
        res
    } else if let Some(close_idx) = tag.rfind('>') {
        let mut res = String::with_capacity(tag.len() + tf_attr.len());
        res.push_str(&tag[..close_idx]);
        res.push_str(&tf_attr);
        res.push('>');
        res
    } else {
        tag.to_string()
    }
}

/// Full-featured `.3mf` exporter supporting independent toggles for orientation transform,
/// embedded Print Settings (Process), and embedded Filament Profile (plus standalone JSON attachments inside `Metadata/`).
pub fn write_optimized_3mf_with_options(
    output_path: &Path,
    mesh: &TriangleMesh,
    options: &ThreeMfExportOptions<'_>,
) -> Result<()> {
    let eff_rot = if options.modify_orientation {
        options.rotation
    } else {
        Mat3::IDENTITY
    };
    let fallback_tf = compute_p1s_bed_placement_transform(mesh, eff_rot);

    // For multi-part plates, rotate each part around its own XY center and drop each part flush onto Z=0!
    let per_item_deltas: Vec<Affine3mf> = if options.modify_orientation
        && let Some(parts) = options.parts
        && parts.len() > 1
    {
        parts
            .iter()
            .map(|part| {
                let bb = part.mesh.aabb();
                let c = bb.center();
                compute_target_xy_bed_transform(&part.mesh, options.rotation, c.x, c.y)
            })
            .collect()
    } else {
        Vec::new()
    };

    if let Some(src) = options.source_path
        && src
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("3mf"))
            .unwrap_or(false)
        && src.exists()
    {
        return patch_existing_3mf(
            src,
            output_path,
            options.modify_orientation,
            &per_item_deltas,
            fallback_tf,
            options,
            None,
        );
    }

    let overrides = options.report.map(|rep| {
        rep.build_3mf_project_settings_config(
            None,
            options.include_process_settings,
            options.include_filament_profile,
        )
    });
    create_fresh_bambu_orca_3mf(
        output_path,
        mesh,
        fallback_tf,
        overrides.as_ref(),
        options,
    )
}

/// Writes an optimized `.3mf` file ready for Bambu Studio and OrcaSlicer (convenience wrapper).
pub fn write_optimized_3mf(
    output_path: &Path,
    source_path: Option<&Path>,
    mesh: &TriangleMesh,
    rotation: Mat3,
    settings_overrides: &Map<String, Value>,
) -> Result<()> {
    let delta_tf = compute_p1s_bed_placement_transform(mesh, rotation);
    let default_opts = ThreeMfExportOptions {
        source_path,
        modify_orientation: true,
        rotation,
        parts: None,
        include_process_settings: true,
        include_filament_profile: true,
        report: None,
    };

    if let Some(src) = source_path
        && src
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("3mf"))
            .unwrap_or(false)
        && src.exists()
    {
        return patch_existing_3mf(
            src,
            output_path,
            rotation != Mat3::IDENTITY,
            &[],
            delta_tf,
            &default_opts,
            Some(settings_overrides),
        );
    }

    create_fresh_bambu_orca_3mf(
        output_path,
        mesh,
        delta_tf,
        Some(settings_overrides),
        &default_opts,
    )
}

fn write_embedded_standalone_preset_jsons<W: Write + std::io::Seek>(
    writer: &mut ZipWriter<W>,
    zip_opts: SimpleFileOptions,
    export_opts: &ThreeMfExportOptions<'_>,
) -> Result<()> {
    if let Some(rep) = export_opts.report {
        if export_opts.include_process_settings {
            let proc_json = serde_json::to_string_pretty(&build_process_preset_json(rep))?;
            writer.start_file("Metadata/PrintingAssistant_Print_Settings.json", zip_opts)?;
            writer.write_all(proc_json.as_bytes())?;
        }
        if export_opts.include_filament_profile {
            let fil_json = serde_json::to_string_pretty(&build_filament_preset_json(rep))?;
            writer.start_file("Metadata/PrintingAssistant_Filament_Profile.json", zip_opts)?;
            writer.write_all(fil_json.as_bytes())?;
        }
    }
    Ok(())
}

fn patch_existing_3mf(
    source_3mf: &Path,
    output_path: &Path,
    modify_orientation: bool,
    per_item_deltas: &[Affine3mf],
    fallback_tf: Affine3mf,
    export_opts: &ThreeMfExportOptions<'_>,
    raw_overrides_fallback: Option<&Map<String, Value>>,
) -> Result<()> {
    let src_bytes = fs::read(source_3mf)?;
    let mut archive = ZipArchive::new(Cursor::new(src_bytes))?;

    let out_file = fs::File::create(output_path)
        .with_context(|| format!("Failed to create {}", output_path.display()))?;
    let mut writer = ZipWriter::new(out_file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let mut wrote_project_settings = false;
    let want_any_settings = export_opts
        .report
        .map(|_| export_opts.include_process_settings || export_opts.include_filament_profile)
        .unwrap_or_else(|| raw_overrides_fallback.map(|m| !m.is_empty()).unwrap_or(false));

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let name = entry.name().to_string();
        if entry.is_dir() {
            writer.add_directory(&name, opts)?;
            continue;
        }

        let clean = normalize_zip_path(&name);
        if clean.eq_ignore_ascii_case("Metadata/PrintingAssistant_Print_Settings.json")
            || clean.eq_ignore_ascii_case("Metadata/PrintingAssistant_Filament_Profile.json")
        {
            // Replaced fresh below
            continue;
        }

        if clean.eq_ignore_ascii_case("3D/3dmodel.model") {
            let mut xml = String::new();
            entry.read_to_string(&mut xml)?;
            let with_ver = if want_any_settings {
                ensure_bambu_3mf_version_metadata(&xml)
            } else {
                xml
            };
            let patched = if modify_orientation {
                patch_3mf_build_items_xml(&with_ver, per_item_deltas, fallback_tf)
            } else {
                with_ver
            };
            writer.start_file(&name, opts)?;
            writer.write_all(patched.as_bytes())?;
        } else if clean.eq_ignore_ascii_case("Metadata/project_settings.config") {
            let mut raw = String::new();
            entry.read_to_string(&mut raw)?;
            let existing_map = serde_json::from_str::<Map<String, Value>>(&raw).unwrap_or_default();
            let final_map = if let Some(rep) = export_opts.report {
                if want_any_settings {
                    rep.build_3mf_project_settings_config(
                        Some(&existing_map),
                        export_opts.include_process_settings,
                        export_opts.include_filament_profile,
                    )
                } else {
                    existing_map
                }
            } else if let Some(ov) = raw_overrides_fallback {
                let mut merged = existing_map;
                for (k, v) in ov {
                    merged.insert(k.clone(), v.clone());
                }
                merged
            } else {
                existing_map
            };
            let serialized = serde_json::to_string_pretty(&Value::Object(final_map))?;
            writer.start_file(&name, opts)?;
            writer.write_all(serialized.as_bytes())?;
            wrote_project_settings = true;
        } else {
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf)?;
            writer.start_file(&name, opts)?;
            writer.write_all(&buf)?;
        }
    }

    if !wrote_project_settings && want_any_settings {
        let final_map = if let Some(rep) = export_opts.report {
            rep.build_3mf_project_settings_config(
                None,
                export_opts.include_process_settings,
                export_opts.include_filament_profile,
            )
        } else if let Some(ov) = raw_overrides_fallback {
            ov.clone()
        } else {
            Map::new()
        };
        if !final_map.is_empty() {
            let serialized = serde_json::to_string_pretty(&Value::Object(final_map))?;
            writer.start_file("Metadata/project_settings.config", opts)?;
            writer.write_all(serialized.as_bytes())?;
        }
    }

    write_embedded_standalone_preset_jsons(&mut writer, opts, export_opts)?;

    writer.finish()?;
    Ok(())
}

fn create_fresh_bambu_orca_3mf(
    output_path: &Path,
    mesh: &TriangleMesh,
    placement_tf: Affine3mf,
    settings_overrides: Option<&Map<String, Value>>,
    export_opts: &ThreeMfExportOptions<'_>,
) -> Result<()> {
    let out_file = fs::File::create(output_path)
        .with_context(|| format!("Failed to create {}", output_path.display()))?;
    let mut writer = ZipWriter::new(out_file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let content_types = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
  <Default Extension="config" ContentType="text/xml"/>
  <Default Extension="json" ContentType="application/json"/>
</Types>"#;
    writer.start_file("[Content_Types].xml", opts)?;
    writer.write_all(content_types.as_bytes())?;

    let rels = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Target="/3D/3dmodel.model" Id="rel-1" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
</Relationships>"#;
    writer.start_file("_rels/.rels", opts)?;
    writer.write_all(rels.as_bytes())?;

    let mut model_xml =
        String::with_capacity(mesh.vertices.len() * 48 + mesh.triangles.len() * 44 + 1024);
    let safe_name: String = mesh
        .name
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-' || *c == ' ')
        .collect();
    let obj_label = if safe_name.is_empty() {
        "OptimizedModel"
    } else {
        &safe_name
    };
    model_xml.push_str(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" xmlns:BambuStudio="http://schemas.bambulab.com/package/2021">
  <metadata name="Application">PrintingAssistant-P1S</metadata>
  <metadata name="BambuStudio:3mfVersion">1</metadata>
  <resources>
    <object id="1" name=""#,
    );
    model_xml.push_str(obj_label);
    model_xml.push_str(
        r#"" type="model">
      <mesh>
        <vertices>
"#,
    );
    for &[x, y, z] in &mesh.vertices {
        use std::fmt::Write as _;
        let _ = writeln!(
            model_xml,
            "          <vertex x=\"{:.5}\" y=\"{:.5}\" z=\"{:.5}\"/>",
            x, y, z
        );
    }
    model_xml.push_str("        </vertices>\n        <triangles>\n");
    for &[v1, v2, v3] in &mesh.triangles {
        use std::fmt::Write as _;
        let _ = writeln!(
            model_xml,
            "          <triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>",
            v1, v2, v3
        );
    }
    model_xml.push_str(&format!(
        r#"        </triangles>
      </mesh>
    </object>
  </resources>
  <build>
    <item objectid="1" transform="{}" printable="1"/>
  </build>
</model>
"#,
        placement_tf.to_3mf_string()
    ));

    writer.start_file("3D/3dmodel.model", opts)?;
    writer.write_all(model_xml.as_bytes())?;

    // Include Bambu Studio / OrcaSlicer `Metadata/model_settings.config` so single-plate project metadata opens natively
    let model_settings_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<config>
  <object id="1">
    <metadata key="name" value="{}"/>
    <metadata key="extruder" value="1"/>
  </object>
  <plate>
    <metadata key="plater_id" value="1"/>
    <metadata key="plater_name" value="P1S Plate 1"/>
    <metadata key="locked" value="false"/>
    <model_instance>
      <metadata key="object_id" value="1"/>
      <metadata key="instance_id" value="0"/>
    </model_instance>
  </plate>
</config>
"#,
        obj_label
    );
    writer.start_file("Metadata/model_settings.config", opts)?;
    writer.write_all(model_settings_xml.as_bytes())?;

    if let Some(ov) = settings_overrides
        && !ov.is_empty()
    {
        let serialized = serde_json::to_string_pretty(&Value::Object(ov.clone()))?;
        writer.start_file("Metadata/project_settings.config", opts)?;
        writer.write_all(serialized.as_bytes())?;
    }

    write_embedded_standalone_preset_jsons(&mut writer, opts, export_opts)?;

    writer.finish()?;
    Ok(())
}

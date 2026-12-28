use crate::mesh::{Affine3mf, Mat3, P1S_BED_X, P1S_BED_Y, TriangleMesh, Vec3};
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

/// Loaded `.3mf` or `.stl` project representation.
#[derive(Debug, Clone)]
pub struct LoadedProject {
    pub source_format: ProjectFormat,
    pub name: String,
    /// Combined world-space mesh in the project's current build orientation.
    pub mesh: TriangleMesh,
    /// Embedded `Metadata/project_settings.config` JSON from Bambu Studio / OrcaSlicer, if present.
    pub embedded_project_settings: Option<Map<String, Value>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectFormat {
    Stl,
    ThreeMf,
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
                        cur_vertices.push([x * s, y * s, z * s]);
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
                                        .map(|s| s.trim_start_matches('/').to_string());
                                }
                                b"objectid" => {
                                    object_id = attr.unescape_value().unwrap_or_default().into_owned();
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
                                    object_id = attr.unescape_value().unwrap_or_default().into_owned();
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
                        if !cur_vertices.is_empty() && !cur_triangles.is_empty() {
                            cur_obj.mesh = Some(TriangleMesh {
                                name: cur_obj.name.clone().unwrap_or_else(|| "mesh".to_string()),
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
    let Some(doc) = docs.get(doc_key) else {
        return;
    };
    let Some(obj) = doc.objects.get(object_id) else {
        return;
    };
    if let Some(ref mesh) = obj.mesh {
        out.push(mesh.transformed(parent_tf));
    }
    for comp in &obj.components {
        let target_doc = comp.path.as_deref().unwrap_or(doc_key);
        let child_tf = Affine3mf::compose(parent_tf, comp.transform);
        resolve_object_meshes(docs, target_doc, &comp.object_id, child_tf, depth + 1, out);
    }
}

pub fn load_3mf_file(path: &Path) -> Result<LoadedProject> {
    let bytes = fs::read(path).with_context(|| format!("Failed to read 3MF file {}", path.display()))?;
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
        let entry_name = entry.name().trim_start_matches('/').to_string();
        if entry_name.ends_with(".model") {
            let mut xml = String::new();
            entry.read_to_string(&mut xml)?;
            let parsed = parse_3mf_model_xml(&xml)
                .with_context(|| format!("Failed parsing 3MF entry {}", entry_name))?;
            if entry_name.eq_ignore_ascii_case("3D/3dmodel.model") || main_doc_key.is_none() {
                if entry_name.eq_ignore_ascii_case("3D/3dmodel.model") {
                    main_doc_key = Some(entry_name.clone());
                } else if main_doc_key.is_none() {
                    main_doc_key = Some(entry_name.clone());
                }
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

    let mut resolved_parts: Vec<TriangleMesh> = Vec::new();
    if let Some(root_doc) = docs.get(&root_key) {
        if !root_doc.build_items.is_empty() {
            for item in &root_doc.build_items {
                resolve_object_meshes(&docs, &root_key, &item.object_id, item.transform, 0, &mut resolved_parts);
            }
        } else {
            for obj_id in root_doc.objects.keys() {
                resolve_object_meshes(&docs, &root_key, obj_id, Affine3mf::IDENTITY, 0, &mut resolved_parts);
            }
        }
    }

    // Fallback: if component references used different casing, gather all raw meshes
    if resolved_parts.is_empty() {
        for doc in docs.values() {
            for obj in doc.objects.values() {
                if let Some(ref m) = obj.mesh {
                    resolved_parts.push(m.clone());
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
        return Ok(LoadedProject {
            source_format: ProjectFormat::Stl,
            name: mesh.name.clone(),
            mesh,
            embedded_project_settings: None,
        });
    }

    // Sniff PK\x03\x04 ZIP header for extensionless 3MF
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
        Ok(LoadedProject {
            source_format: ProjectFormat::Stl,
            name,
            mesh,
            embedded_project_settings: None,
        })
    }
}

/// Computes the world-space delta `Affine3mf` that rotates `mesh` by `rotation` and drops it flush
/// onto the Bambu Lab P1S build plate center `(128, 128, 0)`.
pub fn compute_p1s_bed_placement_transform(mesh: &TriangleMesh, rotation: Mat3) -> Affine3mf {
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
        translation: Vec3::new(P1S_BED_X * 0.5 - cx, P1S_BED_Y * 0.5 - cy, -rz_min),
    }
}

/// Patches `<item ... transform="..."/>` tags inside `3D/3dmodel.model` XML by left-multiplying `delta_tf`.
fn patch_3mf_build_items_xml(xml: &str, delta_tf: Affine3mf) -> String {
    let mut out = String::with_capacity(xml.len() + 256);
    let mut rest = xml;

    while let Some(item_pos) = rest.find("<item ") {
        out.push_str(&rest[..item_pos]);
        let after_start = &rest[item_pos..];
        let Some(end_pos) = after_start.find('>') else {
            out.push_str(after_start);
            return out;
        };
        let tag_str = &after_start[..=end_pos];
        let patched_tag = patch_single_item_tag(tag_str, delta_tf);
        out.push_str(&patched_tag);
        rest = &after_start[end_pos + 1..];
    }
    out.push_str(rest);
    out
}

fn patch_single_item_tag(tag: &str, delta_tf: Affine3mf) -> String {
    if let Some(tf_idx) = tag.find("transform=\"") {
        let val_start = tf_idx + "transform=\"".len();
        if let Some(val_end_rel) = tag[val_start..].find('"') {
            let val_end = val_start + val_end_rel;
            let old_tf = Affine3mf::parse_3mf_str(&tag[val_start..val_end]).unwrap_or(Affine3mf::IDENTITY);
            let new_tf = Affine3mf::compose(delta_tf, old_tf);
            let mut res = String::with_capacity(tag.len() + 64);
            res.push_str(&tag[..val_start]);
            res.push_str(&new_tf.to_3mf_string());
            res.push_str(&tag[val_end..]);
            return res;
        }
    }
    // No transform attribute yet -> inject before `/>` or `>`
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

/// Writes an optimized `.3mf` file ready for Bambu Studio and OrcaSlicer:
/// - If `source_3mf_path` is an existing `.3mf`, preserves all objects, painted regions, and thumbnails
///   while updating build-plate orientation transforms and merging `settings_overrides` into
///   `Metadata/project_settings.config`.
/// - Otherwise creates a clean, standalone Bambu/Orca-compatible `.3mf` from `mesh`.
pub fn write_optimized_3mf(
    output_path: &Path,
    source_path: Option<&Path>,
    mesh: &TriangleMesh,
    rotation: Mat3,
    settings_overrides: &Map<String, Value>,
) -> Result<()> {
    let delta_tf = compute_p1s_bed_placement_transform(mesh, rotation);

    if let Some(src) = source_path
        && src
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("3mf"))
            .unwrap_or(false)
        && src.exists()
    {
        return patch_existing_3mf(src, output_path, delta_tf, settings_overrides);
    }

    create_fresh_bambu_orca_3mf(output_path, mesh, delta_tf, settings_overrides)
}

fn patch_existing_3mf(
    source_3mf: &Path,
    output_path: &Path,
    delta_tf: Affine3mf,
    settings_overrides: &Map<String, Value>,
) -> Result<()> {
    let src_bytes = fs::read(source_3mf)?;
    let mut archive = ZipArchive::new(Cursor::new(src_bytes))?;

    let out_file = fs::File::create(output_path)
        .with_context(|| format!("Failed to create {}", output_path.display()))?;
    let mut writer = ZipWriter::new(out_file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let mut wrote_project_settings = false;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let name = entry.name().to_string();
        if entry.is_dir() {
            writer.add_directory(&name, opts)?;
            continue;
        }

        let clean = name.trim_start_matches('/');
        if clean.eq_ignore_ascii_case("3D/3dmodel.model") {
            let mut xml = String::new();
            entry.read_to_string(&mut xml)?;
            let patched = patch_3mf_build_items_xml(&xml, delta_tf);
            writer.start_file(&name, opts)?;
            writer.write_all(patched.as_bytes())?;
        } else if clean.eq_ignore_ascii_case("Metadata/project_settings.config") {
            let mut raw = String::new();
            entry.read_to_string(&mut raw)?;
            let mut merged = serde_json::from_str::<Map<String, Value>>(&raw).unwrap_or_default();
            for (k, v) in settings_overrides {
                merged.insert(k.clone(), v.clone());
            }
            let serialized = serde_json::to_string_pretty(&Value::Object(merged))?;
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

    if !wrote_project_settings && !settings_overrides.is_empty() {
        let serialized = serde_json::to_string_pretty(&Value::Object(settings_overrides.clone()))?;
        writer.start_file("Metadata/project_settings.config", opts)?;
        writer.write_all(serialized.as_bytes())?;
    }

    writer.finish()?;
    Ok(())
}

fn create_fresh_bambu_orca_3mf(
    output_path: &Path,
    mesh: &TriangleMesh,
    placement_tf: Affine3mf,
    settings_overrides: &Map<String, Value>,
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
</Types>"#;
    writer.start_file("[Content_Types].xml", opts)?;
    writer.write_all(content_types.as_bytes())?;

    let rels = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Target="/3D/3dmodel.model" Id="rel-1" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
</Relationships>"#;
    writer.start_file("_rels/.rels", opts)?;
    writer.write_all(rels.as_bytes())?;

    // Bake orientation & P1S bed center directly into mesh or <item transform>?
    // Putting raw mesh in Object 1 and placement_tf on <item transform="..."> lets Bambu Studio & OrcaSlicer
    // show the exact transform in their Rotate gizmo so the user can even inspect or reset it!
    let mut model_xml = String::with_capacity(mesh.vertices.len() * 48 + mesh.triangles.len() * 44 + 1024);
    let safe_name: String = mesh
        .name
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-' || *c == ' ')
        .collect();
    model_xml.push_str(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" xmlns:BambuStudio="http://schemas.bambulab.com/package/2021">
  <metadata name="Application">PrintingAssistant-P1S</metadata>
  <metadata name="BambuStudio:3mfVersion">1</metadata>
  <resources>
    <object id="1" name=""#,
    );
    model_xml.push_str(if safe_name.is_empty() { "OptimizedModel" } else { &safe_name });
    model_xml.push_str(
        r#"" type="model">
      <mesh>
        <vertices>
"#,
    );
    for &[x, y, z] in &mesh.vertices {
        use std::fmt::Write as _;
        let _ = writeln!(model_xml, "          <vertex x=\"{:.5}\" y=\"{:.5}\" z=\"{:.5}\"/>", x, y, z);
    }
    model_xml.push_str("        </vertices>\n        <triangles>\n");
    for &[v1, v2, v3] in &mesh.triangles {
        use std::fmt::Write as _;
        let _ = writeln!(model_xml, "          <triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>", v1, v2, v3);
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

    if !settings_overrides.is_empty() {
        let serialized = serde_json::to_string_pretty(&Value::Object(settings_overrides.clone()))?;
        writer.start_file("Metadata/project_settings.config", opts)?;
        writer.write_all(serialized.as_bytes())?;
    }

    writer.finish()?;
    Ok(())
}

use crate::mesh::TriangleMesh;
use anyhow::{Context, Result, bail};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::Path;

/// Quantized vertex key (`1e-4 mm` precision) for welding disconnected STL soup into an indexed mesh.
#[inline]
fn quantize_vertex(v: [f32; 3]) -> (i64, i64, i64) {
    (
        (v[0] as f64 * 10_000.0).round() as i64,
        (v[1] as f64 * 10_000.0).round() as i64,
        (v[2] as f64 * 10_000.0).round() as i64,
    )
}

pub fn load_stl_file(path: &Path) -> Result<TriangleMesh> {
    let bytes = fs::read(path).with_context(|| format!("Failed to read STL file {}", path.display()))?;
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("model")
        .to_string();
    parse_stl_bytes(&bytes, name)
}

pub fn parse_stl_bytes(bytes: &[u8], name: String) -> Result<TriangleMesh> {
    if bytes.len() >= 84 {
        let tri_count = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
        let expected_len = 84usize.saturating_add(tri_count.saturating_mul(50));
        // Binary STL matches exact size (or has trailing padding while not starting with ASCII `solid ` + newline)
        let looks_ascii = bytes.starts_with(b"solid")
            && std::str::from_utf8(&bytes[..bytes.len().min(256)])
                .map(|s| s.contains("facet") && s.contains("vertex"))
                .unwrap_or(false);
        if !looks_ascii && bytes.len() >= expected_len && tri_count > 0 {
            return parse_binary_stl(bytes, tri_count, name);
        }
    }
    parse_ascii_stl(bytes, name)
}

fn parse_binary_stl(bytes: &[u8], tri_count: usize, name: String) -> Result<TriangleMesh> {
    let mut vertices: Vec<[f32; 3]> = Vec::with_capacity(tri_count / 2 + 4);
    let mut triangles: Vec<[u32; 3]> = Vec::with_capacity(tri_count);
    let mut weld_map: HashMap<(i64, i64, i64), u32> = HashMap::with_capacity(tri_count / 2 + 4);

    let mut offset = 84usize;
    for _ in 0..tri_count {
        if offset + 50 > bytes.len() {
            break;
        }
        // Skip 12-byte normal, read 3 x (3 x f32) vertices
        let mut idx = [0u32; 3];
        for k in 0..3 {
            let base = offset + 12 + k * 12;
            let x = f32::from_le_bytes([bytes[base], bytes[base + 1], bytes[base + 2], bytes[base + 3]]);
            let y = f32::from_le_bytes([
                bytes[base + 4],
                bytes[base + 5],
                bytes[base + 6],
                bytes[base + 7],
            ]);
            let z = f32::from_le_bytes([
                bytes[base + 8],
                bytes[base + 9],
                bytes[base + 10],
                bytes[base + 11],
            ]);
            if !x.is_finite() || !y.is_finite() || !z.is_finite() {
                offset += 50;
                continue;
            }
            let v = [x, y, z];
            let key = quantize_vertex(v);
            let vi = *weld_map.entry(key).or_insert_with(|| {
                let id = vertices.len() as u32;
                vertices.push(v);
                id
            });
            idx[k] = vi;
        }
        if idx[0] != idx[1] && idx[1] != idx[2] && idx[0] != idx[2] {
            triangles.push(idx);
        }
        offset += 50;
    }

    if triangles.is_empty() {
        bail!("Binary STL contained zero valid triangles");
    }

    Ok(TriangleMesh {
        name,
        vertices,
        triangles,
    })
}

fn parse_ascii_stl(bytes: &[u8], name: String) -> Result<TriangleMesh> {
    let text = std::str::from_utf8(bytes).context("STL is neither valid binary STL nor UTF-8 ASCII STL")?;
    let mut vertices: Vec<[f32; 3]> = Vec::new();
    let mut triangles: Vec<[u32; 3]> = Vec::new();
    let mut weld_map: HashMap<(i64, i64, i64), u32> = HashMap::new();
    let mut tri_buf: Vec<u32> = Vec::with_capacity(3);

    for line in text.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix("vertex") {
            let mut it = rest.split_whitespace();
            if let (Some(xs), Some(ys), Some(zs)) = (it.next(), it.next(), it.next())
                && let (Ok(x), Ok(y), Ok(z)) = (xs.parse::<f32>(), ys.parse::<f32>(), zs.parse::<f32>())
            {
                let v = [x, y, z];
                let key = quantize_vertex(v);
                let vi = *weld_map.entry(key).or_insert_with(|| {
                    let id = vertices.len() as u32;
                    vertices.push(v);
                    id
                });
                tri_buf.push(vi);
                if tri_buf.len() == 3 {
                    if tri_buf[0] != tri_buf[1] && tri_buf[1] != tri_buf[2] && tri_buf[0] != tri_buf[2] {
                        triangles.push([tri_buf[0], tri_buf[1], tri_buf[2]]);
                    }
                    tri_buf.clear();
                }
            }
        }
    }

    if triangles.is_empty() {
        bail!("ASCII STL contained zero valid triangles");
    }

    Ok(TriangleMesh {
        name,
        vertices,
        triangles,
    })
}

pub fn write_binary_stl(path: &Path, mesh: &TriangleMesh) -> Result<()> {
    let mut file = fs::File::create(path)
        .with_context(|| format!("Failed to create output STL {}", path.display()))?;
    let mut header = [0u8; 80];
    let title = b"PrintingAssistant Optimized Mesh (Bambu Lab P1S)";
    header[..title.len()].copy_from_slice(title);
    file.write_all(&header)?;
    file.write_all(&(mesh.triangles.len() as u32).to_le_bytes())?;

    for &[i0, i1, i2] in &mesh.triangles {
        let v0 = mesh.vertices[i0 as usize];
        let v1 = mesh.vertices[i1 as usize];
        let v2 = mesh.vertices[i2 as usize];
        let ux = v1[0] - v0[0];
        let uy = v1[1] - v0[1];
        let uz = v1[2] - v0[2];
        let vx = v2[0] - v0[0];
        let vy = v2[1] - v0[1];
        let vz = v2[2] - v0[2];
        let nx = uy * vz - uz * vy;
        let ny = uz * vx - ux * vz;
        let nz = ux * vy - uy * vx;
        let len = (nx * nx + ny * ny + nz * nz).sqrt();
        let (nx, ny, nz) = if len > 1e-8 {
            (nx / len, ny / len, nz / len)
        } else {
            (0.0, 0.0, 0.0)
        };
        for val in [nx, ny, nz, v0[0], v0[1], v0[2], v1[0], v1[1], v1[2], v2[0], v2[1], v2[2]] {
            file.write_all(&val.to_le_bytes())?;
        }
        file.write_all(&0u16.to_le_bytes())?;
    }
    Ok(())
}

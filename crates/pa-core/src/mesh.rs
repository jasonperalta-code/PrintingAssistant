use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Bambu Lab P1S physical build volume in millimeters.
pub const P1S_BED_X: f32 = 256.0;
pub const P1S_BED_Y: f32 = 256.0;
pub const P1S_BED_Z: f32 = 256.0;
/// Front-left AMS filament cutter lever exclusion zone on P1S (18 x 28 mm).
pub const P1S_CUTTER_EXCLUSION_X: f32 = 18.0;
pub const P1S_CUTTER_EXCLUSION_Y: f32 = 28.0;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    pub const Z_UP: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 1.0,
    };
    pub const NEG_Z: Self = Self {
        x: 0.0,
        y: 0.0,
        z: -1.0,
    };

    #[inline]
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    #[inline]
    pub fn from_array(a: [f32; 3]) -> Self {
        Self::new(a[0], a[1], a[2])
    }

    #[inline]
    pub fn to_array(self) -> [f32; 3] {
        [self.x, self.y, self.z]
    }

    #[inline]
    pub fn dot(self, rhs: Self) -> f32 {
        self.x * rhs.x + self.y * rhs.y + self.z * rhs.z
    }

    #[inline]
    pub fn cross(self, rhs: Self) -> Self {
        Self {
            x: self.y * rhs.z - self.z * rhs.y,
            y: self.z * rhs.x - self.x * rhs.z,
            z: self.x * rhs.y - self.y * rhs.x,
        }
    }

    #[inline]
    pub fn length_sq(self) -> f32 {
        self.dot(self)
    }

    #[inline]
    pub fn length(self) -> f32 {
        self.length_sq().sqrt()
    }

    #[inline]
    pub fn normalized(self) -> Self {
        let len = self.length();
        if len > 1e-8 {
            Self::new(self.x / len, self.y / len, self.z / len)
        } else {
            Self::ZERO
        }
    }

    #[inline]
    pub fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z)
    }

    #[inline]
    pub fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y, self.z + rhs.z)
    }

    #[inline]
    pub fn scale(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }
}

/// 3x3 column/row rotation matrix (stored row-major: `m[row][col]`, acts on column vectors `M * v`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Mat3 {
    pub m: [[f32; 3]; 3],
}

impl Mat3 {
    pub const IDENTITY: Self = Self {
        m: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    };

    #[inline]
    pub fn transform(self, v: Vec3) -> Vec3 {
        Vec3::new(
            self.m[0][0] * v.x + self.m[0][1] * v.y + self.m[0][2] * v.z,
            self.m[1][0] * v.x + self.m[1][1] * v.y + self.m[1][2] * v.z,
            self.m[2][0] * v.x + self.m[2][1] * v.y + self.m[2][2] * v.z,
        )
    }

    #[inline]
    pub fn mul(self, rhs: Self) -> Self {
        let mut out = [[0.0f32; 3]; 3];
        for r in 0..3 {
            for c in 0..3 {
                out[r][c] = self.m[r][0] * rhs.m[0][c]
                    + self.m[r][1] * rhs.m[1][c]
                    + self.m[r][2] * rhs.m[2][c];
            }
        }
        Self { m: out }
    }

    pub fn from_axis_angle(axis: Vec3, angle_rad: f32) -> Self {
        let a = axis.normalized();
        if a.length_sq() < 1e-8 || angle_rad.abs() < 1e-7 {
            return Self::IDENTITY;
        }
        let (s, c) = angle_rad.sin_cos();
        let t = 1.0 - c;
        Self {
            m: [
                [
                    t * a.x * a.x + c,
                    t * a.x * a.y - s * a.z,
                    t * a.x * a.z + s * a.y,
                ],
                [
                    t * a.x * a.y + s * a.z,
                    t * a.y * a.y + c,
                    t * a.y * a.z - s * a.x,
                ],
                [
                    t * a.x * a.z - s * a.y,
                    t * a.y * a.z + s * a.x,
                    t * a.z * a.z + c,
                ],
            ],
        }
    }

    /// Rotation mapping unit vector `from` onto unit vector `to` (e.g., snapping a face normal to -Z).
    pub fn rotation_align(from: Vec3, to: Vec3) -> Self {
        let f = from.normalized();
        let t = to.normalized();
        let dot = f.dot(t).clamp(-1.0, 1.0);
        if dot > 0.999_99 {
            return Self::IDENTITY;
        }
        if dot < -0.999_99 {
            // 180-degree flip around an orthogonal axis
            let ortho = if f.x.abs() < 0.9 {
                Vec3::new(1.0, 0.0, 0.0)
            } else {
                Vec3::new(0.0, 1.0, 0.0)
            };
            let axis = f.cross(ortho).normalized();
            return Self::from_axis_angle(axis, std::f32::consts::PI);
        }
        let axis = f.cross(t).normalized();
        let angle = dot.acos();
        Self::from_axis_angle(axis, angle)
    }

    /// Builds `Rz * Ry * Rx` from Euler angles in degrees.
    pub fn from_euler_deg(rx_deg: f32, ry_deg: f32, rz_deg: f32) -> Self {
        let rx = Self::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), rx_deg.to_radians());
        let ry = Self::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), ry_deg.to_radians());
        let rz = Self::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), rz_deg.to_radians());
        rz.mul(ry).mul(rx)
    }

    /// Extracts XYZ extrinsic Euler angles in degrees `(rx, ry, rz)` such that `Rz * Ry * Rx == self`.
    pub fn to_euler_deg(self) -> [f32; 3] {
        let sy = (-self.m[2][0]).clamp(-1.0, 1.0);
        let ry = sy.asin();
        let cy = ry.cos();
        let (rx, rz) = if cy.abs() > 1e-5 {
            let rx = self.m[2][1].atan2(self.m[2][2]);
            let rz = self.m[1][0].atan2(self.m[0][0]);
            (rx, rz)
        } else {
            let rx = (-self.m[1][2]).atan2(self.m[1][1]);
            (rx, 0.0)
        };
        [rx.to_degrees(), ry.to_degrees(), rz.to_degrees()]
    }

    pub fn determinant(self) -> f32 {
        self.m[0][0] * (self.m[1][1] * self.m[2][2] - self.m[1][2] * self.m[2][1])
            - self.m[0][1] * (self.m[1][0] * self.m[2][2] - self.m[1][2] * self.m[2][0])
            + self.m[0][2] * (self.m[1][0] * self.m[2][1] - self.m[1][1] * self.m[2][0])
    }
}

/// 3MF 3x4 affine transform (`m00 m01 m02 m10 m11 m12 m20 m21 m22 tx ty tz`).
/// Per 3MF core specification, row-vector `[x, y, z, 1]` multiplies:
/// `x' = x*m00 + y*m10 + z*m20 + tx`
/// `y' = x*m01 + y*m11 + z*m21 + ty`
/// `z' = x*m02 + y*m12 + z*m22 + tz`
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Affine3mf {
    /// Column-vector linear part `M * v + t` where `linear.m[0] = [m00, m10, m20]`.
    pub linear: Mat3,
    pub translation: Vec3,
}

impl Affine3mf {
    pub const IDENTITY: Self = Self {
        linear: Mat3::IDENTITY,
        translation: Vec3::ZERO,
    };

    pub fn parse_3mf_str(s: &str) -> Option<Self> {
        let nums: Vec<f32> = s
            .split_whitespace()
            .filter_map(|tok| tok.parse::<f32>().ok())
            .collect();
        if nums.len() != 12 {
            return None;
        }
        let (m00, m01, m02) = (nums[0], nums[1], nums[2]);
        let (m10, m11, m12) = (nums[3], nums[4], nums[5]);
        let (m20, m21, m22) = (nums[6], nums[7], nums[8]);
        let (tx, ty, tz) = (nums[9], nums[10], nums[11]);
        Some(Self {
            linear: Mat3 {
                m: [[m00, m10, m20], [m01, m11, m21], [m02, m12, m22]],
            },
            translation: Vec3::new(tx, ty, tz),
        })
    }

    pub fn to_3mf_string(self) -> String {
        let m00 = self.linear.m[0][0];
        let m10 = self.linear.m[0][1];
        let m20 = self.linear.m[0][2];
        let m01 = self.linear.m[1][0];
        let m11 = self.linear.m[1][1];
        let m21 = self.linear.m[1][2];
        let m02 = self.linear.m[2][0];
        let m12 = self.linear.m[2][1];
        let m22 = self.linear.m[2][2];
        format!(
            "{:.6} {:.6} {:.6} {:.6} {:.6} {:.6} {:.6} {:.6} {:.6} {:.4} {:.4} {:.4}",
            m00,
            m01,
            m02,
            m10,
            m11,
            m12,
            m20,
            m21,
            m22,
            self.translation.x,
            self.translation.y,
            self.translation.z
        )
    }

    #[inline]
    pub fn transform_point(self, p: Vec3) -> Vec3 {
        self.linear.transform(p).add(self.translation)
    }

    /// Composes `outer(inner(p))`.
    pub fn compose(outer: Self, inner: Self) -> Self {
        Self {
            linear: outer.linear.mul(inner.linear),
            translation: outer.linear.transform(inner.translation).add(outer.translation),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    pub fn empty() -> Self {
        Self {
            min: Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY),
            max: Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY),
        }
    }

    #[inline]
    pub fn include(&mut self, p: Vec3) {
        self.min.x = self.min.x.min(p.x);
        self.min.y = self.min.y.min(p.y);
        self.min.z = self.min.z.min(p.z);
        self.max.x = self.max.x.max(p.x);
        self.max.y = self.max.y.max(p.y);
        self.max.z = self.max.z.max(p.z);
    }

    #[inline]
    pub fn size(&self) -> Vec3 {
        if self.min.x > self.max.x {
            Vec3::ZERO
        } else {
            self.max.sub(self.min)
        }
    }

    #[inline]
    pub fn center(&self) -> Vec3 {
        if self.min.x > self.max.x {
            Vec3::ZERO
        } else {
            self.min.add(self.max).scale(0.5)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TriangleMesh {
    pub name: String,
    pub vertices: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrecomputedFace {
    pub normal: Vec3,
    pub area: f32,
    pub centroid: Vec3,
    pub v0: Vec3,
    pub v1: Vec3,
    pub v2: Vec3,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshAnalysis {
    pub model_name: String,
    pub vertex_count: usize,
    pub triangle_count: usize,
    pub volume_mm3: f32,
    pub surface_area_mm2: f32,
    pub bbox_min: [f32; 3],
    pub bbox_max: [f32; 3],
    pub bbox_size_mm: [f32; 3],
    pub center_of_mass_mm: [f32; 3],
    pub bed_contact_area_mm2: f32,
    pub overhang_area_35_mm2: f32,
    pub overhang_area_45_mm2: f32,
    pub overhang_area_60_mm2: f32,
    pub bridge_candidate_area_mm2: f32,
    pub shallow_top_stairstep_area_mm2: f32,
    /// Horizontal upward flat roof area (`normal.z > 0.985`) prone to P1S high-speed top-layer tearing / rippling.
    pub flat_top_surface_area_mm2: f32,
    /// Downward horizontal faces floating `0.16..1.60 mm` above `z_min` (causes localized bed-side pocket spaghetti!).
    pub recessed_bottom_pocket_area_mm2: f32,
    /// True when elevated overhangs sit inside surrounding vertical pillars/walls (use `tree_slim`, avoid `tree_hybrid`!).
    pub has_enclosed_support_cavity: bool,
    /// `0.0` (chunky large faces) to `1.0` (intricate micro-features / miniatures).
    pub fine_detail_score: f32,
    /// Minimum Z-slice cross-sectional area relative to average Z-slice area (`0.0..1.0`).
    /// Low values mean a fragile neck/stem perpendicular to layer lines.
    pub min_load_cross_section_ratio: f32,
    pub aspect_ratio_height_to_base: f32,
    /// Relative center-of-mass height (`0.0..1.0` of total Z height).
    pub com_height_ratio: f32,
    pub fits_p1s_standard: bool,
    pub fits_p1s_full_bed_bypass: bool,
}

impl TriangleMesh {
    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty() || self.triangles.is_empty()
    }

    pub fn aabb(&self) -> Aabb {
        let mut bb = Aabb::empty();
        for &v in &self.vertices {
            bb.include(Vec3::from_array(v));
        }
        bb
    }

    pub fn transformed(&self, affine: Affine3mf) -> Self {
        let flip_winding = affine.linear.determinant() < 0.0;
        let vertices = self
            .vertices
            .iter()
            .map(|&v| affine.transform_point(Vec3::from_array(v)).to_array())
            .collect();
        let triangles = if flip_winding {
            self.triangles
                .iter()
                .map(|&[a, b, c]| [a, c, b])
                .collect()
        } else {
            self.triangles.clone()
        };
        Self {
            name: self.name.clone(),
            vertices,
            triangles,
        }
    }

    /// Merges multiple meshes into a single world-space assembly mesh.
    pub fn merge_many(name: impl Into<String>, parts: &[TriangleMesh]) -> Self {
        let total_v: usize = parts.iter().map(|p| p.vertices.len()).sum();
        let total_t: usize = parts.iter().map(|p| p.triangles.len()).sum();
        let mut vertices = Vec::with_capacity(total_v);
        let mut triangles = Vec::with_capacity(total_t);
        for part in parts {
            let offset = vertices.len() as u32;
            vertices.extend_from_slice(&part.vertices);
            for &[a, b, c] in &part.triangles {
                triangles.push([a + offset, b + offset, c + offset]);
            }
        }
        Self {
            name: name.into(),
            vertices,
            triangles,
        }
    }

    /// Precomputes face normals, areas, and centroids once so orientation sweeps run in microseconds.
    pub fn precompute_faces(&self) -> Vec<PrecomputedFace> {
        let mut faces = Vec::with_capacity(self.triangles.len());
        for &[i0, i1, i2] in &self.triangles {
            let Some(&p0) = self.vertices.get(i0 as usize) else {
                continue;
            };
            let Some(&p1) = self.vertices.get(i1 as usize) else {
                continue;
            };
            let Some(&p2) = self.vertices.get(i2 as usize) else {
                continue;
            };
            let v0 = Vec3::from_array(p0);
            let v1 = Vec3::from_array(p1);
            let v2 = Vec3::from_array(p2);
            let cr = v1.sub(v0).cross(v2.sub(v0));
            let double_area = cr.length();
            if double_area <= 1e-9 {
                continue;
            }
            let normal = cr.scale(1.0 / double_area);
            let area = 0.5 * double_area;
            let centroid = v0.add(v1).add(v2).scale(1.0 / 3.0);
            faces.push(PrecomputedFace {
                normal,
                area,
                centroid,
                v0,
                v1,
                v2,
            });
        }
        faces
    }

    /// Clusters outward face normals by total planar area to find natural flat bottom surfaces.
    pub fn dominant_flat_normals(&self, faces: &[PrecomputedFace], max_clusters: usize) -> Vec<(Vec3, f32)> {
        let mut buckets: HashMap<(i32, i32, i32), (Vec3, f32)> = HashMap::new();
        for f in faces {
            // Quantize to ~3.5-degree bins
            let key = (
                (f.normal.x * 28.0).round() as i32,
                (f.normal.y * 28.0).round() as i32,
                (f.normal.z * 28.0).round() as i32,
            );
            let entry = buckets.entry(key).or_insert((Vec3::ZERO, 0.0));
            entry.0 = entry.0.add(f.normal.scale(f.area));
            entry.1 += f.area;
        }
        let mut sorted: Vec<(Vec3, f32)> = buckets
            .into_values()
            .filter_map(|(weighted_n, area)| {
                let n = weighted_n.normalized();
                if n.length_sq() > 0.5 && area > 0.25 {
                    Some((n, area))
                } else {
                    None
                }
            })
            .collect();
        sorted.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

        // Deduplicate normals within 8 degrees of an already selected dominant face
        let mut distinct: Vec<(Vec3, f32)> = Vec::with_capacity(max_clusters);
        let cos_8_deg = 8.0_f32.to_radians().cos();
        for (n, area) in sorted {
            if distinct.iter().all(|(en, _)| en.dot(n) < cos_8_deg) {
                distinct.push((n, area));
                if distinct.len() >= max_clusters {
                    break;
                }
            }
        }
        distinct
    }

    /// Computes intrinsic (rotation-invariant) fine-detail score `[0.0..1.0]` and signed volume.
    pub fn intrinsic_metrics(&self, faces: &[PrecomputedFace]) -> (f32, f32, Vec3, f32) {
        let mut signed_vol6 = 0.0f64;
        let mut surface_area = 0.0f32;
        let mut weighted_com = Vec3::ZERO;
        let mut short_edge_area = 0.0f32;

        for f in faces {
            surface_area += f.area;
            // Signed tetrahedron volume with origin
            let v6 = f.v0.dot(f.v1.cross(f.v2)) as f64;
            signed_vol6 += v6;
            let tet_centroid = f.v0.add(f.v1).add(f.v2).scale(0.25);
            weighted_com = weighted_com.add(tet_centroid.scale(v6 as f32));

            let e0 = f.v1.sub(f.v0).length();
            let e1 = f.v2.sub(f.v1).length();
            let e2 = f.v0.sub(f.v2).length();
            let min_edge = e0.min(e1).min(e2);
            if min_edge < 0.85 {
                short_edge_area += f.area;
            }
        }

        let volume_mm3 = (signed_vol6.abs() / 6.0) as f32;
        let com = if signed_vol6.abs() > 1e-6 {
            weighted_com.scale(1.0 / (signed_vol6 as f32))
        } else {
            self.aabb().center()
        };

        // Combine fine-edge surface fraction with surface-to-volume compactness
        let micro_fraction = if surface_area > 1e-5 {
            (short_edge_area / surface_area).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let bb_size = self.aabb().size();
        let max_dim = bb_size.x.max(bb_size.y).max(bb_size.z).max(1.0);
        let small_model_bonus = if max_dim < 35.0 {
            ((35.0 - max_dim) / 35.0) * 0.45
        } else {
            0.0
        };
        let fine_detail_score = (micro_fraction * 0.75 + small_model_bonus).clamp(0.0, 1.0);

        (volume_mm3, surface_area, com, fine_detail_score)
    }

    pub fn analyze(&self) -> MeshAnalysis {
        let faces = self.precompute_faces();
        let (volume_mm3, surface_area_mm2, com, fine_detail_score) = self.intrinsic_metrics(&faces);
        self.analyze_with_rotation(&faces, Mat3::IDENTITY, volume_mm3, surface_area_mm2, com, fine_detail_score)
    }

    /// Evaluates full geometric & printability metrics under candidate rotation `rot` without cloning the mesh!
    pub fn analyze_with_rotation(
        &self,
        faces: &[PrecomputedFace],
        rot: Mat3,
        volume_mm3: f32,
        surface_area_mm2: f32,
        local_com: Vec3,
        fine_detail_score: f32,
    ) -> MeshAnalysis {
        let mut bb = Aabb::empty();
        for &v in &self.vertices {
            bb.include(rot.transform(Vec3::from_array(v)));
        }
        let size = bb.size();
        let z_min = if bb.min.z.is_finite() { bb.min.z } else { 0.0 };
        let z_max = if bb.max.z.is_finite() { bb.max.z } else { 0.0 };
        let height_z = (z_max - z_min).max(1e-3);

        let bed_eps = 0.15f32;
        // Overhang angle from vertical build direction (+Z):
        // A horizontal downward ceiling has normal.z = -1.0 (90 deg overhang).
        // A 45-deg overhang has normal.z = -sin(45 deg)? Wait:
        // In slicer convention (Bambu Studio / OrcaSlicer "Overhang threshold angle" or angle from vertical):
        // Vertical wall has normal.z = 0 (0 deg overhang from vertical).
        // Overhang tilted theta degrees past vertical has normal.z = -sin(theta)!
        // Specifically:
        //   35° overhang past vertical -> normal.z < -sin(35°) = -0.5736
        //   45° overhang past vertical -> normal.z < -sin(45°) = -0.7071
        //   60° overhang past vertical -> normal.z < -sin(60°) = -0.8660
        let sin_35 = 35.0_f32.to_radians().sin();
        let sin_45 = 45.0_f32.to_radians().sin();
        let sin_60 = 60.0_f32.to_radians().sin();

        let mut bed_contact_area_mm2 = 0.0f32;
        let mut overhang_area_35_mm2 = 0.0f32;
        let mut overhang_area_45_mm2 = 0.0f32;
        let mut overhang_area_60_mm2 = 0.0f32;
        let mut bridge_candidate_area_mm2 = 0.0f32;
        let mut shallow_top_stairstep_area_mm2 = 0.0f32;
        let mut flat_top_surface_area_mm2 = 0.0f32;
        let mut recessed_bottom_pocket_area_mm2 = 0.0f32;

        let bb_center = bb.center();
        let mut wall_radial_weighted_sum = 0.0f32;
        let mut wall_radial_area = 0.0f32;
        let mut wall_max_r = 0.0f32;
        let mut overhang_radial_weighted_sum = 0.0f32;
        let mut overhang_elevated_area = 0.0f32;

        // 16 Z-bins to estimate cross-section profile along Z (detects narrow layer-line bottlenecks)
        const Z_BINS: usize = 16;
        let mut z_bin_area = [0.0f32; Z_BINS];

        for f in faces {
            let n = rot.transform(f.normal);
            let c = rot.transform(f.centroid);
            let rv0 = rot.transform(f.v0);
            let rv1 = rot.transform(f.v1);
            let rv2 = rot.transform(f.v2);
            let tri_z_max = rv0.z.max(rv1.z).max(rv2.z);
            let tri_z_min = rv0.z.min(rv1.z).min(rv2.z);

            // Distribute lateral wall surface across Z bins as a fast proxy for cross-section perimeter
            let bin_lo = (((tri_z_min - z_min) / height_z) * (Z_BINS as f32))
                .floor()
                .clamp(0.0, (Z_BINS - 1) as f32) as usize;
            let bin_hi = (((tri_z_max - z_min) / height_z) * (Z_BINS as f32))
                .floor()
                .clamp(0.0, (Z_BINS - 1) as f32) as usize;
            let span = (bin_hi - bin_lo + 1) as f32;
            for b in bin_lo..=bin_hi {
                z_bin_area[b] += f.area / span;
            }

            let dx = c.x - bb_center.x;
            let dy = c.y - bb_center.y;
            let r_xy = (dx * dx + dy * dy).sqrt();

            // Track outer vertical pillars/walls in mid-Z region for enclosed cage detection
            if n.z.abs() < 0.35 && (c.z - z_min) > 2.0 && (c.z - z_min) < height_z * 0.90 {
                wall_radial_weighted_sum += r_xy * f.area;
                wall_radial_area += f.area;
                wall_max_r = wall_max_r.max(r_xy);
            }

            // Bed contact check: downward-facing and lying right on z_min
            if n.z < -0.965 && (tri_z_max - z_min) <= bed_eps {
                bed_contact_area_mm2 += f.area;
                continue;
            }

            // Near-bed micro-recessed downward pockets (0.16..1.60 mm above bed -> Layer 1-6 spaghetti risk!)
            if n.z < -0.965 && (c.z - z_min) > bed_eps && (c.z - z_min) <= 1.60 {
                recessed_bottom_pocket_area_mm2 += f.area;
            }

            // Elevated downward surfaces -> overhangs & bridges
            if (c.z - z_min) > bed_eps {
                if n.z < -sin_35 {
                    overhang_area_35_mm2 += f.area;
                }
                if n.z < -sin_45 {
                    overhang_area_45_mm2 += f.area;
                    if (c.z - z_min) > 6.0 {
                        overhang_radial_weighted_sum += r_xy * f.area;
                        overhang_elevated_area += f.area;
                    }
                }
                if n.z < -sin_60 {
                    overhang_area_60_mm2 += f.area;
                }
                if n.z < -0.985 && (c.z - z_min) > 0.6 {
                    bridge_candidate_area_mm2 += f.area;
                }
            }

            // Horizontal flat upward roofs (prone to P1S high-speed top-layer tearing / rippling)
            if n.z >= 0.990 && (c.z - z_min) > 0.6 {
                flat_top_surface_area_mm2 += f.area;
            }

            // Shallow sloped top surfaces (between 3° and 20° from horizontal: cos(20°)=0.9397, cos(3°)=0.9986)
            // exhibit strong FDM stair-stepping unless variable layer height / fine nozzle / angle tilt is used.
            if n.z > 0.9397 && n.z < 0.9986 && (c.z - z_min) > 0.4 {
                shallow_top_stairstep_area_mm2 += f.area;
            }
        }

        // Enclosed interior support cavity detection (e.g., 6-pillar cage hanger where spokes/hub sit inside outer pillars):
        // Avoid `Tree Hybrid` here or it fills the cage interior with a massive solid normal-support core!
        let has_enclosed_support_cavity = if overhang_elevated_area > 25.0 && wall_radial_area > 60.0 && wall_max_r > 12.0 {
            let mean_oh_r = overhang_radial_weighted_sum / overhang_elevated_area;
            let mean_wall_r = wall_radial_weighted_sum / wall_radial_area;
            mean_oh_r < mean_wall_r * 0.82 && mean_oh_r < wall_max_r * 0.72
        } else {
            false
        };

        // Compute interior Z-slice bottleneck ratio (bins 2..14 ignore top/bottom tips)
        let interior = &z_bin_area[2..14];
        let mean_bin: f32 = interior.iter().copied().sum::<f32>() / (interior.len() as f32);
        let min_bin: f32 = interior
            .iter()
            .copied()
            .fold(f32::INFINITY, f32::min);
        let min_load_cross_section_ratio = if mean_bin > 1e-4 && min_bin.is_finite() {
            (min_bin / mean_bin).clamp(0.0, 1.0)
        } else {
            1.0
        };

        let rot_com = rot.transform(local_com);
        let com_height_ratio = ((rot_com.z - z_min) / height_z).clamp(0.0, 1.0);
        let base_min_span = size.x.min(size.y).max(0.5);
        let aspect_ratio_height_to_base = size.z / base_min_span;

        // P1S bed fit check (256 x 256 x 256 mm, plus front-left 18x28 cutter exclusion when centered)
        let fits_full_xy = (size.x <= P1S_BED_X && size.y <= P1S_BED_Y)
            || (size.y <= P1S_BED_X && size.x <= P1S_BED_Y);
        let fits_p1s_full_bed_bypass = fits_full_xy && size.z <= P1S_BED_Z;

        let avoids_cutter = (size.x <= (P1S_BED_X - P1S_CUTTER_EXCLUSION_X) && size.y <= P1S_BED_Y)
            || (size.x <= P1S_BED_X && size.y <= (P1S_BED_Y - P1S_CUTTER_EXCLUSION_Y));
        let fits_p1s_standard = avoids_cutter && size.z <= P1S_BED_Z;

        MeshAnalysis {
            model_name: self.name.clone(),
            vertex_count: self.vertices.len(),
            triangle_count: self.triangles.len(),
            volume_mm3,
            surface_area_mm2,
            bbox_min: bb.min.to_array(),
            bbox_max: bb.max.to_array(),
            bbox_size_mm: size.to_array(),
            center_of_mass_mm: [rot_com.x, rot_com.y, rot_com.z - z_min],
            bed_contact_area_mm2,
            overhang_area_35_mm2,
            overhang_area_45_mm2,
            overhang_area_60_mm2,
            bridge_candidate_area_mm2,
            shallow_top_stairstep_area_mm2,
            flat_top_surface_area_mm2,
            recessed_bottom_pocket_area_mm2,
            has_enclosed_support_cavity,
            fine_detail_score,
            min_load_cross_section_ratio,
            aspect_ratio_height_to_base,
            com_height_ratio,
            fits_p1s_standard,
            fits_p1s_full_bed_bypass,
        }
    }
}

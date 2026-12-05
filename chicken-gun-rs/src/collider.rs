// Oriented-box colliders (from MeshCollider data, inverse-world matrix form).
use crate::json::Json;
use glam::{Mat4, Vec3};

#[derive(Clone)]
pub struct Collider {
    pub c: Vec3,
    pub n: [Vec3; 3],
    pub half: [f32; 3],
    pub trig: bool,
}

fn f3(v: Option<&Json>) -> [f32; 3] {
    let mut out = [0f32; 3];
    if let Some(a) = v.and_then(|x| x.as_arr()) {
        for i in 0..3 {
            if let Some(n) = a.get(i).and_then(|n| n.as_f64()) {
                out[i] = n as f32;
            }
        }
    }
    out
}

impl Collider {
    /// v: { m: [16] column-major inverse-world, c: [3] local center, h: [3] half extents, trig }
    pub fn from_json(v: &Json) -> Option<Collider> {
        let m = v.get("m").and_then(|x| x.as_arr())?;
        if m.len() != 16 {
            return None;
        }
        let mut mm = [0f32; 16];
        for (i, e) in m.iter().enumerate() {
            mm[i] = e.as_f64()? as f32;
        }
        let minv = Mat4::from_cols_array(&mm);
        if minv.determinant().abs() < 1e-9 {
            return None;
        }
        let world = minv.inverse();
        let c_local = Vec3::from(f3(v.get("c")));
        let c = world.transform_point3(c_local);
        let h = f3(v.get("h"));
        let mut n = [Vec3::X, Vec3::Y, Vec3::Z];
        let mut half = [0f32; 3];
        for i in 0..3 {
            let col = match i {
                0 => world.x_axis,
                1 => world.y_axis,
                _ => world.z_axis,
            };
            let v = col.truncate() * h[i];
            half[i] = v.length();
            n[i] = if half[i] > 1e-6 {
                v / half[i]
            } else {
                Vec3::Y
            };
        }
        Some(Collider {
            c,
            n,
            half,
            trig: v.f("trig").unwrap_or(0.0) != 0.0,
        })
    }

    /// ray vs OBB, returns (t, world normal) for nearest entry
    pub fn ray(&self, ro: Vec3, rd: Vec3) -> Option<(f32, Vec3)> {
        let rel = ro - self.c;
        let mut tmin = 0.02f32;
        let mut tmax = f32::MAX;
        let mut axis_n = Vec3::Y;
        for i in 0..3 {
            let ni = self.n[i];
            let d = rd.dot(ni);
            let o = rel.dot(ni);
            if d.abs() < 1e-8 {
                if o.abs() > self.half[i] {
                    return None;
                }
                continue;
            }
            let mut t1 = (-self.half[i] - o) / d;
            let mut t2 = (self.half[i] - o) / d;
            let mut sign = -1.0f32;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
                sign = 1.0;
            }
            if t1 > tmin {
                tmin = t1;
                axis_n = ni * sign;
            }
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
        Some((tmin, axis_n))
    }

    /// resolve sphere against OBB; returns (push-out vector, ground flag)
    pub fn push_sphere(&self, p: Vec3, r: f32) -> Option<(Vec3, bool)> {
        let rel = p - self.c;
        let mut surf = self.c;
        let mut inside = true;
        for i in 0..3 {
            let q = rel.dot(self.n[i]).clamp(-self.half[i], self.half[i]);
            if (rel.dot(self.n[i]) - q).abs() > 1e-6 {
                inside = false;
            }
            surf += self.n[i] * q;
        }
        let diff = p - surf;
        let d2 = diff.length_squared();
        if inside {
            let depth = self.half[1];
            return Some((Vec3::Y * depth, true));
        }
        if d2 < r * r && d2 > 1e-12 {
            let d = diff.length();
            let corr = diff / d * (r - d);
            let up_frac = diff.dot(Vec3::Y) / d;
            return Some((corr, up_frac > 0.6));
        }
        None
    }

    pub fn contains(&self, p: Vec3, margin: f32) -> bool {
        let rel = p - self.c;
        for i in 0..3 {
            if rel.dot(self.n[i]).abs() > self.half[i] + margin {
                return false;
            }
        }
        true
    }
}

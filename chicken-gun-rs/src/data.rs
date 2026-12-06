// Asset loading: scene (SmallTown), colliders, chicken rig, weapons.
use crate::cgm::Cgm;
use crate::gfx::Vtx;
use crate::json::{f3, f4, Json};
use glam::{Mat4, Vec3};

#[cfg(target_arch = "wasm32")]
pub async fn fread(p: &str) -> Result<Vec<u8>, String> {
    macroquad::file::load_file(p)
        .await
        .map_err(|e| format!("read {}: {:?}", p, e))
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fread(p: &str) -> Result<Vec<u8>, String> {
    std::fs::read(p).map_err(|e| format!("read {}: {}", p, e))
}

pub use crate::collider::Collider;

// ---------- scene ----------

pub struct Material {
    pub tex: String,
    pub color: [f32; 4],
}

pub struct SceneData {
    pub mats: Vec<Material>,
    pub geo: Vec<(Vec<Vtx>, Vec<u16>)>, // per material merged
    pub colliders: Vec<Collider>,
    pub fog_color: Vec3,
    pub fog_end: f32,
    pub ambient: Vec3,
    pub spawn: Vec3,
}

fn part_bounds(c: &Cgm) -> ([f32; 3], [f32; 3]) {
    let mut mn = [f32::MAX; 3];
    let mut mx = [f32::MIN; 3];
    for v in &c.verts {
        for i in 0..3 {
            mn[i] = mn[i].min(v[i]);
            mx[i] = mx[i].max(v[i]);
        }
    }
    (mn, mx)
}

fn find_spawn(colliders: &[Collider]) -> Vec3 {
    let cands = [
        (0.0, 0.0),
        (10.0, 0.0),
        (-10.0, 0.0),
        (0.0, 10.0),
        (0.0, -10.0),
        (20.0, 0.0),
        (-20.0, 0.0),
        (0.0, 20.0),
        (0.0, -20.0),
        (30.0, 10.0),
        (-30.0, 10.0),
        (15.0, 15.0),
        (-15.0, -15.0),
        (40.0, 0.0),
        (0.0, 40.0),
        (50.0, 20.0),
        (-50.0, 20.0),
        (60.0, 0.0),
        (0.0, 60.0),
        (25.0, -25.0),
    ];
    for (x, z) in cands {
        // ray straight down
        let ro = Vec3::new(x, 60.0, z);
        let rd = Vec3::new(0.0, -1.0, 0.0);
        let mut best: Option<(f32, Vec3)> = None;
        for c in colliders.iter() {
            if c.trig {
                continue;
            }
            if let Some((t, n)) = c.ray(ro, rd) {
                if n.y > 0.6 {
                    if best.map_or(true, |(bt, _)| t > bt) {
                        best = Some((t, n));
                    }
                }
            }
        }
        if let Some((t, _)) = best {
            let y = 60.0 - t;
            if y > -5.0 && y < 30.0 {
                let head = Vec3::new(x, y + 1.6, z);
                let blocked = colliders
                    .iter()
                    .any(|c| !c.trig && c.contains(head, 0.3));
                if !blocked {
                    return Vec3::new(x, y, z);
                }
            }
        }
    }
    Vec3::new(0.0, 5.0, 0.0)
}

fn load_cgm_bytes(data: &[u8], what: &str) -> Cgm {
    match Cgm::decode(data) {
        Ok(m) => m,
        Err(e) => panic!("cgm {} : {}", what, e),
    }
}

fn cgm_verts(c: &Cgm, tint: [f32; 4]) -> (Vec<Vtx>, Vec<u16>) {
    crate::gfx::cgm_to_verts(c, tint)
}

pub async fn load_scene() -> Result<SceneData, String> {
    let raw = fread("assets/scene/SmallTown.json").await?;
    let txt = String::from_utf8(raw).map_err(|_| "scene utf8")?;
    let doc = Json::parse(&txt)?;

    let mats_json = doc.get("materials").and_then(|m| m.as_arr()).unwrap_or(&[]);
    let mut mats = Vec::new();
    for mj in mats_json {
        mats.push(Material {
            tex: mj.get("tex").and_then(|t| t.as_str()).unwrap_or("").to_string(),
            color: f4(mj.get("color")),
        });
    }

    let fog_color = Vec3::from(f3(doc.get("fog").and_then(|f| f.get("color"))));
    let fog_end = doc
        .get("fog")
        .and_then(|f| f.get("end"))
        .and_then(|e| e.as_f64())
        .unwrap_or(300.0) as f32;
    let ambient = Vec3::from(f3(doc.get("fog").and_then(|f| f.get("ambient"))));

    let mut geo: Vec<(Vec<Vtx>, Vec<u16>)> = mats.iter().map(|_| (Vec::new(), Vec::new())).collect();
    let mut colliders = Vec::new();

    if let Some(cols) = doc.get("colliders").and_then(|c| c.as_arr()) {
        for cj in cols {
            if let Some(c) = Collider::from_json(cj) {
                colliders.push(c);
            }
        }
    }

    if let Some(buckets) = doc.get("buckets").and_then(|b| b.as_arr()) {
        for b in buckets {
            let mesh = b.get("mesh").and_then(|m| m.as_str()).unwrap_or("");
            let mat = b.f("mat").unwrap_or(0.0) as usize;
            if mesh.is_empty() || mat >= mats.len() {
                continue;
            }
            let data = fread(&format!("assets/{}", mesh)).await?;
            let c = load_cgm_bytes(&data, mesh);
            let tint = mats[mat].color;
            let (verts, mut idx) = cgm_verts(&c, tint);
            let off = geo[mat].0.len() as u16;
            for i in idx.iter_mut() {
                *i += off;
            }
            geo[mat].0.extend(verts);
            geo[mat].1.extend(idx);
        }
    }

    let spawn = find_spawn(&colliders);

    Ok(SceneData {
        mats,
        geo,
        colliders,
        fog_color,
        fog_end,
        ambient,
        spawn,
    })
}

// ---------- chicken rig + weapons ----------

pub struct Part {
    pub verts: Vec<Vtx>,
    pub idx: Vec<u16>,
    /// model matrix for world-baked verts (rig parts only)
    pub rel: Option<Mat4>,
    pub tex: String,
}

pub struct WStats {
    pub max_ammo: i32,
    pub shoot_dur: f32,
    pub looped: bool,
    pub spread: [f32; 2],
    pub muzzle: Vec3,
    pub shoot_s: String,
    pub reload_s: String,
    pub dry_s: String,
    pub damage: f32,
    pub class: i32,
}

pub struct Weapon {
    pub id: String,
    pub parts: Vec<Part>,
    pub stats: WStats,
    pub center: Vec3,  // root-local bounds center
    pub extents: Vec3, // root-local bounds extents
}

pub struct Rig {
    pub parts: Vec<Part>,
    pub root_inv: Mat4,
    pub ymin: f32,
    pub ymax: f32,
}

fn bounds_to_root(verts: &[[f32; 8]], root_inv: &Mat4) -> (Vec3, Vec3) {
    // transform part AABB corners to root space, accumulate
    let (mn, mx) = {
        let mut mn = [f32::MAX; 3];
        let mut mx = [f32::MIN; 3];
        for v in verts {
            for i in 0..3 {
                mn[i] = mn[i].min(v[i]);
                mx[i] = mx[i].max(v[i]);
            }
        }
        (mn, mx)
    };
    let mut out_min = Vec3::splat(f32::MAX);
    let mut out_max = Vec3::splat(f32::MIN);
    for cx in [mn[0], mx[0]] {
        for cy in [mn[1], mx[1]] {
            for cz in [mn[2], mx[2]] {
                let p = root_inv.transform_point3(Vec3::new(cx, cy, cz));
                out_min = out_min.min(p);
                out_max = out_max.max(p);
            }
        }
    }
    (out_min, out_max)
}

pub async fn load_chicken() -> Result<(Rig, Vec<Weapon>), String> {
    let raw = fread("assets/chicken.json").await?;
    let txt = String::from_utf8(raw).map_err(|_| "chicken utf8")?;
    let doc = Json::parse(&txt)?;

    let root_w = f4m(doc.get("rig_root_w"));
    let root_inv = root_w.inverse();

    // ----- rig parts -----
    let mut rig_parts = Vec::new();
    let mut ymin = f32::MAX;
    let mut ymax = f32::MIN;
    if let Some(parts) = doc.get("rig").and_then(|r| r.as_arr()) {
        for pj in parts {
            if pj.get("active").and_then(|a| a.as_bool()) == Some(false) {
                continue;
            }
            let mesh = pj.get("mesh").and_then(|m| m.as_str()).unwrap_or("");
            if mesh.is_empty() {
                continue;
            }
            let data = fread(&format!("assets/{}", mesh)).await?;
            let c = load_cgm_bytes(&data, mesh);
            let tint = f4(pj.get("color"));
            let (verts, idx) = cgm_verts(&c, tint);
            let w = f4m(pj.get("w"));
            let rel = root_inv * w;
            let (pmin, pmax) = bounds_to_root(&c.verts, &root_inv);
            ymin = ymin.min(pmin.y);
            ymax = ymax.max(pmax.y);
            rig_parts.push(Part {
                verts,
                idx,
                rel: Some(rel),
                tex: pj
                    .get("tex")
                    .and_then(|t| t.as_str())
                    .unwrap_or("")
                    .to_string(),
            });
        }
    }
    if ymin == f32::MAX {
        ymin = 0.0;
        ymax = 1.0;
    }

    // ----- weapons -----
    let mut weapons = Vec::new();
    if let Some(ws) = doc.get("weapons").and_then(|w| w.as_arr()) {
        for wj in ws {
            let id = wj
                .get("id")
                .and_then(|i| i.as_str())
                .unwrap_or("?")
                .to_string();
            let mut parts = Vec::new();
            let mut wmin = Vec3::splat(f32::MAX);
            let mut wmax = Vec3::splat(f32::MIN);
            if let Some(ps) = wj.get("parts").and_then(|p| p.as_arr()) {
                for pj in ps {
                    let mesh = pj.get("mesh").and_then(|m| m.as_str()).unwrap_or("");
                    if mesh.is_empty() {
                        continue;
                    }
                    let data = fread(&format!("assets/{}", mesh)).await?;
                    let c = load_cgm_bytes(&data, mesh);
                    let tint = f4(pj.get("color"));
                    let (verts, idx) = cgm_verts(&c, tint);
                    let (pmin, pmax) = bounds_to_root(&c.verts, &root_inv);
                    wmin = wmin.min(pmin);
                    wmax = wmax.max(pmax);
                    parts.push(Part {
                        verts,
                        idx,
                        rel: None,
                        tex: pj
                            .get("tex")
                            .and_then(|t| t.as_str())
                            .unwrap_or("")
                            .to_string(),
                    });
                }
            }
            if wmin.x == f32::MAX {
                wmin = Vec3::ZERO;
                wmax = Vec3::ONE;
            }
            let st = wj.get("stats");
            let stats = WStats {
                max_ammo: st
                    .and_then(|s| s.get("maxAmmo"))
                    .and_then(|a| a.as_f64())
                    .unwrap_or(30.0) as i32,
                shoot_dur: st
                    .and_then(|s| s.get("shootDuration"))
                    .and_then(|a| a.as_f64())
                    .unwrap_or(0.15) as f32,
                looped: st
                    .and_then(|s| s.get("isLoopShooting"))
                    .and_then(|a| a.as_f64())
                    .unwrap_or(0.0)
                    != 0.0,
                spread: {
                    let sp = f3(st.and_then(|s| s.get("spread")));
                    [sp[0], sp[1]]
                },
                muzzle: Vec3::from(f3(st.and_then(|s| s.get("muzzle")))),
                shoot_s: st
                    .and_then(|s| s.get("shootSound"))
                    .and_then(|a| a.as_str())
                    .unwrap_or("")
                    .to_string(),
                reload_s: st
                    .and_then(|s| s.get("reloadSound"))
                    .and_then(|a| a.as_str())
                    .unwrap_or("")
                    .to_string(),
                dry_s: st
                    .and_then(|s| s.get("dryFireClip"))
                    .and_then(|a| a.as_str())
                    .unwrap_or("")
                    .to_string(),
                damage: st
                    .and_then(|s| s.get("damage"))
                    .and_then(|a| a.as_f64())
                    .unwrap_or(10.0) as f32,
                class: st
                    .and_then(|s| s.get("weaponClass"))
                    .and_then(|a| a.as_f64())
                    .unwrap_or(0.0) as i32,
            };
            weapons.push(Weapon {
                id,
                parts,
                stats,
                center: (wmin + wmax) * 0.5,
                extents: wmax - wmin,
            });
        }
    }

    Ok((
        Rig {
            parts: rig_parts,
            root_inv,
            ymin,
            ymax,
        },
        weapons,
    ))
}

fn f4m(v: Option<&Json>) -> Mat4 {
    let mut m = [1f32, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    if let Some(a) = v.and_then(|x| x.as_arr()) {
        for i in 0..16 {
            if let Some(n) = a.get(i).and_then(|n| n.as_f64()) {
                m[i] = n as f32;
            }
        }
    }
    Mat4::from_cols_array(&m)
}

// ---------- misc ----------

pub fn is_melee(id: &str) -> bool {
    matches!(id, "knife" | "knife2" | "axe")
}

// ---------- extras: projectile/pickup meshes + bot names ----------

pub struct Extras {
    pub egg_grenade: (Vec<Vtx>, Vec<u16>),
    pub heart: (Vec<Vtx>, Vec<u16>),
    pub ammo: (Vec<Vtx>, Vec<u16>),
    pub names: Vec<String>,
}

fn load_sync_mesh(data: &[u8], tint: [f32; 4]) -> (Vec<Vtx>, Vec<u16>) {
    match Cgm::decode(data) {
        Ok(c) => crate::gfx::cgm_to_verts(&c, tint),
        Err(e) => panic!("cgm extras: {}", e),
    }
}

pub async fn load_extras() -> Result<Extras, String> {
    let egg = load_sync_mesh(&fread("assets/models/parts/egg_grenade.cgm").await?, [1.0, 1.0, 1.0, 1.0]);
    let heart = load_sync_mesh(&fread("assets/models/parts/heart_bonus.cgm").await?, [0.95, 0.15, 0.15, 1.0]);
    let ammo = load_sync_mesh(&fread("assets/models/parts/egg_bullet.cgm").await?, [1.0, 0.9, 0.35, 1.0]);
    // bot names from the map's own name list
    let mut names = Vec::new();
    if let Ok(raw) = fread("assets/scene/SmallTown_names.json").await {
        if let Ok(txt) = String::from_utf8(raw) {
            if let Ok(doc) = crate::json::Json::parse(&txt) {
                if let Some(arr) = doc.as_arr() {
                    for it in arr {
                        if let Some(s) = it.as_str() {
                            let s = s.trim();
                            let letters = s.chars().filter(|c| c.is_alphabetic()).count();
                            if s.len() >= 4 && letters >= 4 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == ' ' || c == '_') {
                                if !names.iter().any(|n: &String| n.eq_ignore_ascii_case(s)) {
                                    names.push(s.to_string());
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(Extras {
        egg_grenade: egg,
        heart,
        ammo,
        names,
    })
}

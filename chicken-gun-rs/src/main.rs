// Chicken Gun (OpenCG) → Rust + macroquad/miniquad FPS demo
mod cgm;
mod collider;
mod data;
mod gfx;
mod json;
mod qoi;

use data::*;
use gfx::{Camera, Gfx, U3d};
use glam::{Mat4, Vec3, Vec4};
use macroquad::prelude::*;
use miniquad::PassAction;

#[cfg(target_arch = "wasm32")]
use macroquad::audio::{play_sound_once, Sound};

fn conf() -> Conf {
    Conf {
        window_title: "Chicken Gun RS (OpenCG port)".to_owned(),
        window_width: 1280,
        window_height: 720,
        ..Default::default()
    }
}

// viewmodel tuning
const VM_OFFSET: Vec3 = Vec3::new(0.3, -0.26, -0.55);
const FLASH_POS: Vec3 = Vec3::new(0.3, -0.2, -1.05);

const GRAV: f32 = 22.0;
const JUMP_V: f32 = 8.5;
const RUN: f32 = 6.5;
const SENS: f32 = 0.0022;

struct Effect {
    pos: Vec3,
    normal: Vec3, // billboard right hint (for impacts)
    kind: u8,     // 0 flash 1 tracer 2 impact 3 hitmark (HUD only)
    to: Vec3,     // tracer end
    t: f32,
    life: f32,
}

#[cfg(target_arch = "wasm32")]
struct Snd {
    map: std::collections::HashMap<String, Sound>,
}
#[cfg(target_arch = "wasm32")]
impl Snd {
    async fn load(weapons: &[Weapon]) -> Snd {
        let mut map = std::collections::HashMap::new();
        for w in weapons {
            for p in [&w.stats.shoot_s, &w.stats.reload_s, &w.stats.dry_s] {
                if p.is_empty() || map.contains_key(p) {
                    continue;
                }
                if let Ok(bytes) = fread(&format!("assets/{}", p)).await {
                    if let Ok(s) = macroquad::audio::load_sound_from_bytes(&bytes).await {
                        map.insert(p.clone(), s);
                    }
                }
            }
        }
        Snd { map }
    }
    fn play(&self, p: &str) {
        if let Some(s) = self.map.get(p) {
            play_sound_once(s);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct Snd;
#[cfg(not(target_arch = "wasm32"))]
impl Snd {
    async fn load(_weapons: &[Weapon]) -> Snd {
        Snd
    }
    fn play(&self, _p: &str) {}
}

struct Player {
    pos: Vec3, // feet position
    vel: Vec3,
    on_ground: bool,
    third: bool,
}

fn quad_verts(
    center: Vec3,
    right: Vec3,
    up: Vec3,
    color: Vec4,
    out: &mut Vec<gfx::Vtx>,
) {
    let r = right * 0.5;
    let u = up * 0.5;
    let c = [color.x, color.y, color.z, color.w];
    let n = [-right.x, -right.y, -right.z];
    for (sx, sy) in [(-1f32, -1f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let p = center + r * sx + u * sy;
        out.push(gfx::Vtx {
            pos: [p.x, p.y, p.z],
            nrm: n,
            uv: [(sx * 0.5 + 0.5), (sy * 0.5 + 0.5)],
            col: c,
        });
    }
}

#[macroquad::main(conf)]
async fn main() {
    let ctx = macroquad::get_quad_context();
    let gfx = Gfx::new(ctx);

    println!("loading scene...");
    let scene = match data::load_scene().await {
        Ok(s) => s,
        Err(e) => {
            panic!("scene load failed: {}", e);
        }
    };
    println!(
        "scene ok: mats {} colliders {} spawn {:?}",
        scene.mats.len(),
        scene.colliders.len(),
        scene.spawn
    );

    println!("loading chicken...");
    let (rig, weapons) = match data::load_chicken().await {
        Ok(x) => x,
        Err(e) => panic!("chicken load failed: {}", e),
    };
    println!("rig parts {} weapons {}", rig.parts.len(), weapons.len());

    let snd = Snd::load(&weapons).await;

    // ---- textures ----
    let mut tex_paths: Vec<String> = Vec::new();
    for m in &scene.mats {
        if !tex_paths.contains(&m.tex) {
            tex_paths.push(m.tex.clone());
        }
    }
    for p in &rig.parts {
        if !tex_paths.contains(&p.tex) {
            tex_paths.push(p.tex.clone());
        }
    }
    for w in &weapons {
        for p in &w.parts {
            if !tex_paths.contains(&p.tex) {
                tex_paths.push(p.tex.clone());
            }
        }
    }
    let mut textures: std::collections::HashMap<String, miniquad::TextureId> =
        std::collections::HashMap::new();
    for tp in &tex_paths {
        if tp.is_empty() {
            continue;
        }
        match fread(&format!("assets/{}", tp)).await {
            Ok(bytes) => match qoi::decode(&bytes) {
                Ok((w, h, rgba)) => {
                    let id = Gfx::tex_rgba(ctx, w as u16, h as u16, &rgba, true);
                    textures.insert(tp.clone(), id);
                }
                Err(e) => eprintln!("qoi {} failed: {}", tp, e),
            },
            Err(e) => eprintln!("tex read {} failed: {}", tp, e),
        }
    }
    let white = gfx.white;

    // ---- static scene buffers ----
    let mut statics = Vec::new();
    for (mi, (verts, idx)) in scene.geo.iter().enumerate() {
        let (vb, ib) = Gfx::mesh_buffers(ctx, verts, idx);
        statics.push((vb, ib, idx.len() as i32, mi));
    }
    println!(
        "scene gpu: {} draw groups, {} tris",
        statics.len(),
        scene.geo.iter().map(|g| g.1.len() / 3).sum::<usize>()
    );

    // ---- part gpu buffers ----
    let mut rig_gpu: Vec<(miniquad::BufferId, miniquad::BufferId, i32, String)> = Vec::new();
    for p in &rig.parts {
        let (vb, ib) = Gfx::mesh_buffers(ctx, &p.verts, &p.idx);
        rig_gpu.push((vb, ib, p.idx.len() as i32, p.tex.clone()));
    }
    let mut weap_gpu: Vec<Vec<(miniquad::BufferId, miniquad::BufferId, i32, String)>> =
        Vec::new();
    for w in &weapons {
        let mut v = Vec::new();
        for p in &w.parts {
            let (vb, ib) = Gfx::mesh_buffers(ctx, &p.verts, &p.idx);
            v.push((vb, ib, p.idx.len() as i32, p.tex.clone()));
        }
        weap_gpu.push(v);
    }

    // ---- player ----
    let eye_h = (rig.ymax - rig.ymin) * 0.85;
    let mut player = Player {
        pos: scene.spawn,
        vel: Vec3::ZERO,
        on_ground: false,
        third: false,
    };
    let mut cam = Camera {
        pos: scene.spawn + Vec3::Y * eye_h,
        yaw: 0.6,
        pitch: -0.05,
        fov: 75f32.to_radians(),
    };
    let mut cur_w = weapons.iter().position(|w| w.id == "ak47").unwrap_or(0);
    let mut ammos: Vec<i32> = weapons.iter().map(|w| w.stats.max_ammo).collect();
    let mut cooldown = 0f32;
    let mut reloading = 0f32;
    let mut effects: Vec<Effect> = Vec::new();
    let mut hitmark = 0f32;
    let mut mouse_prev: Option<(f32, f32)> = None;
    let mut grabbed = false;
    let mut wheel_acc = 0f32;
    let mut time = 0f32;

    loop {
        let dt = get_frame_time().min(0.05);
        time += dt;

        // ---------- input ----------
        if is_key_pressed(KeyCode::Escape) {
            grabbed = false;
            set_cursor_grab(false);
            show_mouse(true);
        }
        if is_mouse_button_pressed(MouseButton::Left) && !grabbed {
            grabbed = true;
            set_cursor_grab(true);
            show_mouse(false);
            mouse_prev = None;
        }
        if is_key_pressed(KeyCode::V) {
            player.third = !player.third;
        }
        if is_key_down(KeyCode::R) && reloading <= 0.0 && ammos[cur_w] < weapons[cur_w].stats.max_ammo {
            reloading = 1.0;
            snd.play(&weapons[cur_w].stats.reload_s);
        }
        for (i, key) in [
            KeyCode::Key1,
            KeyCode::Key2,
            KeyCode::Key3,
            KeyCode::Key4,
            KeyCode::Key5,
            KeyCode::Key6,
            KeyCode::Key7,
            KeyCode::Key8,
            KeyCode::Key9,
            KeyCode::Key0,
        ]
        .iter()
        .enumerate()
        {
            if is_key_pressed(*key) && i < weapons.len() {
                cur_w = i;
                ammos[cur_w] = ammos[cur_w].max(0);
                reloading = 0.0;
            }
        }
        wheel_acc += mouse_wheel().1;
        while wheel_acc.abs() >= 1.0 {
            let d = if wheel_acc > 0.0 { 1 } else { weapons.len() - 1 };
            cur_w = (cur_w + d) % weapons.len();
            wheel_acc -= wheel_acc.signum();
            reloading = 0.0;
        }

        if grabbed {
            let (mx, my) = mouse_position();
            if let Some((px, py)) = mouse_prev {
                let dx = mx - px;
                let dy = my - py;
                cam.yaw += dx * SENS;
                cam.pitch = (cam.pitch - dy * SENS).clamp(-1.5, 1.5);
            }
            mouse_prev = Some((mx, my));
        }

        // ---------- movement ----------
        let fwd = Vec3::new(cam.yaw.sin(), 0.0, -cam.yaw.cos());
        let right = Vec3::new(cam.yaw.cos(), 0.0, cam.yaw.sin());
        let mut mv = Vec3::ZERO;
        if is_key_down(KeyCode::W) {
            mv += fwd;
        }
        if is_key_down(KeyCode::S) {
            mv -= fwd;
        }
        if is_key_down(KeyCode::A) {
            mv -= right;
        }
        if is_key_down(KeyCode::D) {
            mv += right;
        }
        if mv.length_squared() > 0.0 {
            mv = mv.normalize() * RUN;
        }
        player.vel.x = mv.x;
        player.vel.z = mv.z;
        player.vel.y -= GRAV * dt;
        if player.on_ground && is_key_down(KeyCode::Space) {
            player.vel.y = JUMP_V;
            player.on_ground = false;
        }
        player.pos += player.vel * dt;

        // collide: two spheres
        let h = rig.ymax - rig.ymin;
        let r1 = 0.32f32;
        let spheres = [
            player.pos + Vec3::Y * (r1 * 0.9),
            player.pos + Vec3::Y * (h * 0.55).min(1.1),
        ];
        player.on_ground = false;
        for _ in 0..3 {
            let mut moved = false;
            for s in spheres.iter() {
                for c in scene.colliders.iter() {
                    if c.trig {
                        continue;
                    }
                    if let Some((corr, ground)) = c.push_sphere(*s, r1) {
                        player.pos += corr;
                        if ground && player.vel.y < 0.0 {
                            player.vel.y = 0.0;
                            player.on_ground = true;
                        }
                        moved = true;
                    }
                }
            }
            if !moved {
                break;
            }
        }

        cam.pos = player.pos + Vec3::Y * eye_h;
        if player.third {
            cam.pos -= cam.forward() * 3.2;
        }

        // ---------- shooting ----------
        cooldown -= dt;
        reloading -= dt;
        if reloading <= 0.0 && grabbed && is_mouse_button_down(MouseButton::Left) && cooldown <= 0.0
        {
            let w = &weapons[cur_w];
            if ammos[cur_w] > 0 {
                ammos[cur_w] -= 1;
                cooldown = w.stats.shoot_dur.max(0.05);
                snd.play(&w.stats.shoot_s);
                // muzzle flash
                effects.push(Effect {
                    pos: cam.pos + cam.right() * FLASH_POS.x + Vec3::Y * FLASH_POS.y
                        + cam.forward() * (-FLASH_POS.z),
                    normal: Vec3::Y,
                    kind: 0,
                    to: Vec3::ZERO,
                    t: 0.0,
                    life: 0.05,
                });
                // hitscan
                let acc = 100.0f32; // accuracy field optional
                let cone = (w.stats.spread[0] + (100.0 - acc) * 0.0006).max(0.002);
                let dir = (cam.forward()
                    + cam.right() * macroquad::rand::gen_range(-cone, cone)
                    + Vec3::Y * macroquad::rand::gen_range(-cone, cone))
                .normalize();
                let range = if data::is_melee(&w.id) { 2.3 } else { 250.0 };
                let mut best: Option<(f32, Vec3, Vec3)> = None;
                for c in scene.colliders.iter() {
                    if c.trig {
                        continue;
                    }
                    if let Some((t, n)) = c.ray(cam.pos, dir) {
                        if t < range && best.map_or(true, |(bt, _, _)| t < bt) {
                            best = Some((t, n, cam.pos + dir * t));
                        }
                    }
                }
                if let Some((t, n, hit)) = best {
                    effects.push(Effect {
                        pos: hit + n * 0.02,
                        normal: n,
                        kind: 2,
                        to: Vec3::ZERO,
                        t: 0.0,
                        life: 4.0,
                    });
                    let muzz = cam.pos + cam.right() * FLASH_POS.x + Vec3::Y * FLASH_POS.y
                        + cam.forward() * (-FLASH_POS.z);
                    effects.push(Effect {
                        pos: muzz,
                        to: hit,
                        normal: Vec3::Y,
                        kind: 1,
                        t: 0.0,
                        life: 0.06,
                    });
                    hitmark = 0.15;
                }
            } else {
                cooldown = 0.3;
                snd.play(&weapons[cur_w].stats.dry_s);
            }
        }

        for e in effects.iter_mut() {
            e.t += dt;
        }
        effects.retain(|e| e.t < e.life);
        hitmark -= dt;

        // ---------- render 3D ----------
        let (sw, sh) = (screen_width(), screen_height());
        let view = cam.view();
        let proj = cam.proj(sw / sh);
        let viewproj = proj * view;
        let fog = scene.fog_color;

        ctx.begin_default_pass(PassAction::Clear {
            color: Some((fog.x, fog.y, fog.z, 1.0)),
            depth: Some(1.0),
            stencil: None,
        });

        let mut u = U3d {
            model: Mat4::IDENTITY,
            viewproj,
            view,
            lightdir: [-0.4, -1.0, -0.3],
            ambient: [scene.ambient.x, scene.ambient.y, scene.ambient.z],
            fogcolor: [fog.x, fog.y, fog.z],
            colormul: [1.0, 1.0, 1.0, 1.0],
            fogend: [scene.fog_end],
        };

        // world (baked in world space)
        for (vb, ib, n, mi) in statics.iter() {
            let tex = textures
                .get(&scene.mats[*mi].tex)
                .copied()
                .unwrap_or(white);
            Gfx::draw(ctx, gfx.pipe_opaque, tex, *vb, *ib, *n, &u);
        }

        // third-person chicken
        if player.third {
            let base = Mat4::from_translation(player.pos) * Mat4::from_rotation_y(cam.yaw);
            for (i, (vb, ib, n, tex)) in rig_gpu.iter().enumerate() {
                let rel = rig.parts[i].rel.unwrap_or(Mat4::IDENTITY);
                u.model = base * rel;
                let tex = textures.get(tex).copied().unwrap_or(white);
                Gfx::draw(ctx, gfx.pipe_opaque, tex, *vb, *ib, *n, &u);
            }
            // weapon in hands
            for (vb, ib, n, tex) in weap_gpu[cur_w].iter() {
                u.model = base * rig.root_inv;
                let tex = textures.get(tex).copied().unwrap_or(white);
                Gfx::draw(ctx, gfx.pipe_opaque, tex, *vb, *ib, *n, &u);
            }
        }

        // effects (blended)
        {
            let mut quads: Vec<gfx::Vtx> = Vec::new();
            let cam_r = cam.right();
            let cam_u = Vec3::Y;
            for e in &effects {
                let a = (1.0 - e.t / e.life).max(0.0);
                match e.kind {
                    0 => {
                        // muzzle flash billboard
                        let s = 0.14 + 0.1 * a;
                        quad_verts(
                            e.pos,
                            cam_r * s,
                            cam_u * s,
                            Vec4::new(1.0, 0.85, 0.4, 0.9 * a),
                            &mut quads,
                        );
                    }
                    1 => {
                        // tracer
                        let dir = (e.to - e.pos).normalize_or_zero();
                        if dir.length_squared() > 0.0 {
                            let side = dir.cross(cam.forward()).normalize_or_zero() * 0.015;
                            let upv = dir * 1.0;
                            let mid = (e.pos + e.to) * 0.5;
                            quad_verts(
                                mid,
                                upv * ((e.to - e.pos).length() * 0.5),
                                side,
                                Vec4::new(1.0, 0.8, 0.45, 0.55 * a),
                                &mut quads,
                            );
                        }
                    }
                    2 => {
                        // impact decal
                        let t1 = if e.normal.y.abs() > 0.9 {
                            Vec3::X
                        } else {
                            Vec3::Y.cross(e.normal).normalize_or_zero()
                        };
                        let t2 = e.normal.cross(t1).normalize_or_zero();
                        let s = 0.14;
                        quad_verts(
                            e.pos,
                            t1 * s,
                            t2 * s,
                            Vec4::new(0.12, 0.1, 0.08, 0.85 * a),
                            &mut quads,
                        );
                    }
                    _ => {}
                }
            }
            if !quads.is_empty() {
                Gfx::draw_quads(ctx, &gfx, white, &quads, &u);
            }
        }

        ctx.end_render_pass();

        // ---------- viewmodel ----------
        if !player.third {
            ctx.begin_default_pass(PassAction::Clear {
                color: None,
                depth: Some(1.0),
                stencil: None,
            });
            let w = &weapons[cur_w];
            // align long axis to camera forward (-Z)
            let ex = w.extents;
            let align = if ex.x >= ex.y && ex.x >= ex.z {
                std::f32::consts::FRAC_PI_2
            } else if ex.z >= ex.y {
                std::f32::consts::PI
            } else {
                0.0
            };
            let bob_t = time * 9.0;
            let bob = if player.on_ground {
                Vec3::new(
                    bob_t.cos() * 0.008,
                    (bob_t * 2.0).sin().abs() * 0.01,
                    0.0,
                )
            } else {
                Vec3::ZERO
            };
            let vm = cam.cam_world()
                * Mat4::from_translation(VM_OFFSET + bob)
                * Mat4::from_rotation_y(align)
                * Mat4::from_translation(-w.center)
                * rig.root_inv;
            u.model = vm;
            for (vb, ib, n, tex) in weap_gpu[cur_w].iter() {
                let tex = textures.get(tex).copied().unwrap_or(white);
                Gfx::draw(ctx, gfx.pipe_opaque, tex, *vb, *ib, *n, &u);
            }
            // flash in viewmodel space too
            ctx.end_render_pass();
        }

        // ---------- HUD ----------
        let w = &weapons[cur_w];
        // crosshair
        let cx = sw / 2.0;
        let cy = sh / 2.0;
        if !player.third {
            draw_rectangle(cx - 9.0, cy - 1.0, 18.0, 2.0, Color::new(1.0, 1.0, 1.0, 0.7));
            draw_rectangle(cx - 1.0, cy - 9.0, 2.0, 18.0, Color::new(1.0, 1.0, 1.0, 0.7));
        }
        if hitmark > 0.0 {
            let c = Color::new(1.0, 0.3, 0.2, (hitmark / 0.15).min(1.0));
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                draw_rectangle(cx + dx * 10.0 - 1.0, cy + dy * 10.0 - 1.0, 3.0, 3.0, c);
            }
        }
        let ammo_s = if reloading > 0.0 {
            "RELOADING".to_string()
        } else {
            format!("{}/{}", ammos[cur_w].max(0), w.stats.max_ammo)
        };
        draw_text(&w.id, sw - 260.0, sh - 60.0, 44.0, WHITE);
        draw_text(&ammo_s, sw - 260.0, sh - 24.0, 44.0, YELLOW);
        draw_text(
            "WASD move · mouse look · LMB shoot · R reload · 1-0/wheel weapons · V third-person · Esc mouse",
            14.0,
            sh - 14.0,
            20.0,
            Color::new(1.0, 1.0, 1.0, 0.6),
        );
        draw_text(
            "Chicken Gun RS · SmallTown",
            14.0,
            26.0,
            26.0,
            Color::new(1.0, 1.0, 1.0, 0.8),
        );

        next_frame().await
    }
}

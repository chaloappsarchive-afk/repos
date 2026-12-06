// Chicken Gun (OpenCG) → Rust + macroquad/miniquad FPS demo
// UI/menus/HUD built from the game's own extracted textures & sounds.
mod cgm;
mod collider;
mod data;
mod gfx;
mod json;
mod qoi;

use data::{fread, Collider, Rig, SceneData, Weapon, WStats};
use data::{load_chicken, load_scene, is_melee};
use gfx::{Camera, Gfx, U3d};
use glam::{Mat4, Vec3, Vec4};
use macroquad::audio::{load_sound_from_bytes, play_sound, PlaySoundParams, Sound};
use macroquad::prelude::*;
use miniquad::PassAction;
use std::collections::HashMap;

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
    normal: Vec3,
    kind: u8, // 0 flash 1 tracer 2 impact
    to: Vec3,
    t: f32,
    life: f32,
}

// ---------- sounds ----------
struct Snd {
    map: HashMap<String, Sound>,
    music: Option<Sound>,
    jump: Option<Sound>,
    step: Option<Sound>,
    hit: Option<Sound>,
}
impl Snd {
    async fn new(weapons: &[Weapon]) -> (Snd, usize) {
        let mut map = HashMap::new();
        let mut total = 0usize;
        let mut done = 0usize;
        for w in weapons {
            for p in [&w.stats.shoot_s, &w.stats.reload_s, &w.stats.dry_s] {
                if !p.is_empty() && !map.contains_key(p) {
                    total += 1;
                }
            }
        }
        for w in weapons {
            for p in [&w.stats.shoot_s, &w.stats.reload_s, &w.stats.dry_s] {
                if p.is_empty() || map.contains_key(p) {
                    continue;
                }
                if let Ok(bytes) = fread(&format!("assets/{}", p)).await {
                    if let Ok(s) = load_sound_from_bytes(&bytes).await {
                        map.insert(p.clone(), s);
                    }
                }
                done += 1;
            }
        }
        let music = load_opt("sounds/ChickenSong.ogg").await;
        let jump = load_opt("sounds/Jump.wav").await;
        let step = load_opt("sounds/Footstep1.ogg").await;
        let hit = load_opt("sounds/hit07.ogg").await;
        (
            Snd {
                map,
                music,
                jump,
                step,
                hit,
            },
            total + 4,
        )
    }
    fn play(&self, p: &str) {
        if let Some(s) = self.map.get(p) {
            play_sound(
                s,
                PlaySoundParams {
                    looped: false,
                    volume: 0.8,
                },
            );
        }
    }
    fn start_music(&self) {
        if let Some(m) = &self.music {
            play_sound(
                m,
                PlaySoundParams {
                    looped: true,
                    volume: 0.35,
                },
            );
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
async fn load_opt(p: &str) -> Option<Sound> {
    if let Ok(bytes) = fread(&format!("assets/{}", p)).await {
        load_sound_from_bytes(&bytes).await.ok()
    } else {
        None
    }
}
#[cfg(target_arch = "wasm32")]
async fn load_opt(p: &str) -> Option<Sound> {
    if let Ok(bytes) = fread(&format!("assets/{}", p)).await {
        load_sound_from_bytes(&bytes).await.ok()
    } else {
        None
    }
}

// ---------- player ----------
struct Player {
    pos: Vec3,
    vel: Vec3,
    on_ground: bool,
    third: bool,
    hp: f32,
    hurt_flash: f32,
    step_t: f32,
    dead_t: f32,
}

// ---------- weapon meta (icons + display names from the original) ----------
fn wmeta(id: &str) -> (Option<&'static str>, &'static str) {
    match id {
        "g35" => (None, "G35 RIFLE"),
        "ak47" => (Some("AK47"), "AK-47"),
        "sniper_ssg3000" => (Some("SSG3000"), "SSG-3000 SNIPER"),
        "3s_shotgun" => (Some("3S"), "3S SHOTGUN"),
        "deserteagle" => (None, "DESERT EAGLE"),
        "rocketlauncher" => (Some("RPG7"), "ROCKET LAUNCHER"),
        "knife" => (Some("Knife"), "KNIFE"),
        "bow1" => (Some("Bow1"), "BOW"),
        "crossbow" => (Some("Crossbow"), "CROSSBOW"),
        "cop_shotgun" => (Some("CopSG"), "COP SHOTGUN"),
        "pirateminigun" => (Some("PirMiniG"), "PIRATE MINIGUN"),
        "blastert" => (Some("BlasterT"), "BLASTER T"),
        "duobledeserteagle" => (Some("DDEagle"), "DOUBLE DESERT"),
        "grenadegun" => (Some("GrenadeLauncher01"), "GRENADE GUN"),
        "bigrevolver" => (Some("BigRevolver"), "BIG REVOLVER"),
        "knife2" => (Some("Knife2"), "KNIFE 2"),
        "mac10" => (Some("Mac10"), "MAC-10"),
        "lightmachinegun" => (Some("LMchGun"), "LIGHT MG"),
        "axe" => (Some("Axe"), "AXE"),
        "aug" => (Some("AUG"), "AUG"),
        _ => (None, "WEAPON"),
    }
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

// ---------- ui helpers ----------
fn panel(x: f32, y: f32, w: f32, h: f32) {
    draw_rectangle(x, y, w, h, Color::new(0.06, 0.07, 0.09, 0.92));
    draw_rectangle_lines(x, y, w, h, 2.0, Color::new(1.0, 0.85, 0.3, 0.9));
}

fn button(x: f32, y: f32, w: f32, h: f32, label: &str) -> bool {
    let (mx, my) = mouse_position();
    let hov = mx >= x && mx <= x + w && my >= y && my <= y + h;
    let c = if hov {
        Color::new(0.95, 0.75, 0.2, 0.95)
    } else {
        Color::new(0.25, 0.28, 0.32, 0.95)
    };
    draw_rectangle(x, y, w, h, c);
    draw_rectangle_lines(x, y, w, h, 3.0, Color::new(0.0, 0.0, 0.0, 0.6));
    let dim = measure_text(label, None, 40, 2.0);
    draw_text(
        label,
        x + w / 2.0 - dim.width / 2.0,
        y + h / 2.0 + dim.height / 2.5,
        40.0,
        if hov { BLACK } else { WHITE },
    );
    hov && is_mouse_button_released(MouseButton::Left)
}

// draw ui texture keeping aspect, centered in rect, return rect used
fn draw_icon(tex: &Texture2D, cx: f32, cy: f32, box_w: f32, box_h: f32) -> Rect {
    let iw = tex.width();
    let ih = tex.height();
    let s = (box_w / iw).min(box_h / ih);
    let w = iw * s;
    let h = ih * s;
    let r = Rect::new(cx - w / 2.0, cy - h / 2.0, w, h);
    draw_texture_ex(
        tex,
        r.x,
        r.y,
        WHITE,
        DrawTextureParams {
            dest_size: Some(vec2(r.w, r.h)),
            ..Default::default()
        },
    );
    r
}

#[macroquad::main(conf)]
async fn main() {
    let ctx = macroquad::get_quad_context();
    let gfx = Gfx::new(ctx);

    let mut font_hint = 0u32; // frame counter

    // ---------- app state ----------
    #[derive(PartialEq)]
    enum Mode {
        LoadScene,
        LoadChicken,
        LoadTex(usize),
        LoadSnd(usize),
        Menu(MenuTab),
        Game,
    }
    enum MenuTab {
        Main,
        Weapons,
    }
    impl PartialEq for MenuTab {
        fn eq(&self, o: &MenuTab) -> bool {
            matches!(
                (self, o),
                (MenuTab::Main, MenuTab::Main) | (MenuTab::Weapons, MenuTab::Weapons)
            )
        }
    }

    let mut mode = Mode::LoadScene;
    let mut error_msg: Option<String> = None;
    let mut load_pct = 0f32;

    let mut scene: Option<SceneData> = None;
    let mut rig: Option<Rig> = None;
    let mut weapons: Vec<Weapon> = Vec::new();
    let mut snd: Option<Snd> = None;

    // gpu buffers
    let mut statics: Vec<(miniquad::BufferId, miniquad::BufferId, i32, usize)> = Vec::new();
    let mut rig_gpu: Vec<(miniquad::BufferId, miniquad::BufferId, i32, String)> = Vec::new();
    let mut weap_gpu: Vec<Vec<(miniquad::BufferId, miniquad::BufferId, i32, String)>> = Vec::new();
    let mut textures: HashMap<String, miniquad::TextureId> = HashMap::new();
    let mut ui_tex: HashMap<String, Texture2D> = HashMap::new();

    // ui texture paths (extracted from the original game)
    let ui_paths = [
        "RedDamage_1",
        "ShootIcon2",
        "circle-2thin",
        "circle-1",
        "scope_PNG13047",
        "GunFlash",
        "sniper_mode",
        "sniper_mode2",
        "settings_icon",
        "plus",
        "Golden_Coin",
        "ChatIcon2",
        "1SN",
        "3S",
        "AK47",
        "AUG",
        "Axe",
        "BigRevolver",
        "BlasterT",
        "Bow1",
        "CopSG",
        "Crossbow",
        "DDEagle",
        "GrenadeLauncher01",
        "Knife",
        "Knife2",
        "LMchGun",
        "Mac10",
        "PIRATE_BOSS_WEAPON",
        "PirMiniG",
        "RPG7",
        "SSG3000",
    ];
    let mut ui_queue: Vec<String> = ui_paths.iter().map(|s| s.to_string()).collect();
    let mut tex_queue: Vec<String> = Vec::new();

    // gameplay state (filled on entering Game)
    let mut player = Player {
        pos: Vec3::ZERO,
        vel: Vec3::ZERO,
        on_ground: false,
        third: false,
        hp: 100.0,
        hurt_flash: 0.0,
        step_t: 0.0,
        dead_t: 0.0,
    };
    let mut cam = Camera {
        pos: Vec3::ZERO,
        yaw: 0.6,
        pitch: -0.05,
        fov: 75f32.to_radians(),
    };
    let mut eye_h = 1.5f32;
    let mut cur_w = 0usize;
    let mut ammos: Vec<i32> = Vec::new();
    let mut cooldown = 0f32;
    let mut reloading = 0f32;
    let mut effects: Vec<Effect> = Vec::new();
    let mut hitmark = 0f32;
    let mut mouse_prev: Option<(f32, f32)> = None;
    let mut grabbed = false;
    let mut just_grabbed = false;
    let mut wheel_acc = 0f32;
    let mut time = 0f32;
    let mut menu_time = 0f32;
    let mut wmenu_open = false;
    let mut aiming = false;
    let mut music_started = false;
    let mut fps_smooth = 0f32;

    fn draw_world(
        ctx: &mut dyn miniquad::RenderingBackend,
        gfx: &Gfx,
        u: &U3d,
        statics: &[(miniquad::BufferId, miniquad::BufferId, i32, usize)],
        mats: &[data::Material],
        white: miniquad::TextureId,
        textures: &HashMap<String, miniquad::TextureId>,
    ) {
        for (vb, ib, n, mi) in statics.iter() {
            let tex = textures
                .get(&mats[*mi].tex)
                .copied()
                .unwrap_or(white);
            Gfx::draw(ctx, gfx.pipe_opaque, tex, *vb, *ib, *n, u);
        }
    }

    fn draw_chicken(
        ctx: &mut dyn miniquad::RenderingBackend,
        gfx: &Gfx,
        u: &mut U3d,
        base: Mat4,
        rig: &Rig,
        rig_gpu: &[(miniquad::BufferId, miniquad::BufferId, i32, String)],
        weapons: &[Weapon],
        cur_w: usize,
        weap_gpu: &[Vec<(miniquad::BufferId, miniquad::BufferId, i32, String)>],
        white: miniquad::TextureId,
        textures: &HashMap<String, miniquad::TextureId>,
        with_weapon: bool,
    ) {
        for (i, (vb, ib, n, tex)) in rig_gpu.iter().enumerate() {
            let rel = rig.parts[i].rel.unwrap_or(Mat4::IDENTITY);
            u.model = base * rel;
            let tex = textures.get(tex).copied().unwrap_or(white);
            Gfx::draw(ctx, gfx.pipe_opaque, tex, *vb, *ib, *n, u);
        }
        if with_weapon {
            for (vb, ib, n, tex) in weap_gpu[cur_w.min(weap_gpu.len() - 1)].iter() {
                u.model = base * rig.root_inv;
                let tex = textures.get(tex).copied().unwrap_or(white);
                Gfx::draw(ctx, gfx.pipe_opaque, tex, *vb, *ib, *n, u);
            }
        }
    }

    loop {
        just_grabbed = false;
        let dt = get_frame_time().min(0.05);
        time += dt;
        fps_smooth = fps_smooth * 0.95 + get_fps() as f32 * 0.05;
        let (sw, sh) = (screen_width(), screen_height());

        // universal error screen
        if let Some(e) = &error_msg {
            clear_background(Color::new(0.08, 0.02, 0.02, 1.0));
            draw_text("LOAD ERROR", 60.0, 90.0, 60.0, RED);
            draw_text(&e, 60.0, 160.0, 26.0, WHITE);
            draw_text(
                "Press ESC to quit",
                60.0,
                sh - 40.0,
                26.0,
                GRAY,
            );
            if is_key_pressed(KeyCode::Escape) {
                miniquad::window::order_quit();
            }
            next_frame().await;
            continue;
        }

        // ================= LOADING =================
        match mode {
            Mode::LoadScene => {
                clear_background(SKYBLUE);
                draw_text("CHICKEN GUN RS", 60.0, sh / 2.0 - 60.0, 60.0, WHITE);
                draw_text("loading SmallTown scene ...", 60.0, sh / 2.0, 30.0, YELLOW);
                draw_rectangle(60.0, sh / 2.0 + 30.0, (sw - 120.0) * load_pct, 16.0, ORANGE);
                draw_rectangle_lines(60.0, sh / 2.0 + 30.0, sw - 120.0, 16.0, 2.0, WHITE);
                next_frame().await;
                match data::load_scene().await {
                    Ok(s) => {
                        // queue all needed texture paths
                        let mut q: Vec<String> = Vec::new();
                        for m in &s.mats {
                            if !m.tex.is_empty() && !q.contains(&m.tex) {
                                q.push(m.tex.clone());
                            }
                        }
                        tex_queue = q;
                        load_pct = 0.15;
                        // upload scene geometry to gpu right away
                        let ctx2 = macroquad::get_quad_context();
                        for (mi, (verts, idx)) in s.geo.iter().enumerate() {
                            let (vb, ib) = Gfx::mesh_buffers(ctx2, verts, idx);
                            statics.push((vb, ib, idx.len() as i32, mi));
                        }
                        scene = Some(s);
                        mode = Mode::LoadChicken;
                    }
                    Err(e) => error_msg = Some(format!("scene: {}", e)),
                }
            }
            Mode::LoadChicken => {
                clear_background(SKYBLUE);
                draw_text("CHICKEN GUN RS", 60.0, sh / 2.0 - 60.0, 60.0, WHITE);
                draw_text("loading chicken + 20 weapons ...", 60.0, sh / 2.0, 30.0, YELLOW);
                draw_rectangle(60.0, sh / 2.0 + 30.0, (sw - 120.0) * load_pct, 16.0, ORANGE);
                draw_rectangle_lines(60.0, sh / 2.0 + 30.0, sw - 120.0, 16.0, 2.0, WHITE);
                next_frame().await;
                match data::load_chicken().await {
                    Ok((r, ws)) => {
                        let ctx2 = macroquad::get_quad_context();
                        for p in &r.parts {
                            let (vb, ib) = Gfx::mesh_buffers(ctx2, &p.verts, &p.idx);
                            rig_gpu.push((vb, ib, p.idx.len() as i32, p.tex.clone()));
                            if !p.tex.is_empty() && !tex_queue.contains(&p.tex) {
                                tex_queue.push(p.tex.clone());
                            }
                        }
                        for w in &ws {
                            let mut v = Vec::new();
                            for p in &w.parts {
                                let (vb, ib) = Gfx::mesh_buffers(ctx2, &p.verts, &p.idx);
                                v.push((vb, ib, p.idx.len() as i32, p.tex.clone()));
                                if !p.tex.is_empty() && !tex_queue.contains(&p.tex) {
                                    tex_queue.push(p.tex.clone());
                                }
                            }
                            weap_gpu.push(v);
                        }
                        rig = Some(r);
                        weapons = ws;
                        load_pct = 0.35;
                        cur_w = weapons.iter().position(|w| w.id == "ak47").unwrap_or(0);
                        ammos = weapons.iter().map(|w| w.stats.max_ammo).collect();
                        mode = Mode::LoadTex(0);
                    }
                    Err(e) => error_msg = Some(format!("chicken: {}", e)),
                }
            }
            Mode::LoadTex(i) => {
                load_pct = 0.35 + 0.45 * (i as f32 / (tex_queue.len() + ui_queue.len()).max(1) as f32);
                clear_background(SKYBLUE);
                draw_text("CHICKEN GUN RS", 60.0, sh / 2.0 - 60.0, 60.0, WHITE);
                draw_text(
                    &format!("loading textures {}/{} ...", i, tex_queue.len()),
                    60.0,
                    sh / 2.0,
                    30.0,
                    YELLOW,
                );
                draw_rectangle(60.0, sh / 2.0 + 30.0, (sw - 120.0) * load_pct, 16.0, ORANGE);
                draw_rectangle_lines(60.0, sh / 2.0 + 30.0, sw - 120.0, 16.0, 2.0, WHITE);
                next_frame().await;
                let mut k = i;
                for _ in 0..4 {
                    if k < tex_queue.len() {
                        let tp = &tex_queue[k];
                        if !tp.is_empty() && !textures.contains_key(tp) {
                            if let Ok(bytes) = fread(&format!("assets/{}", tp)).await {
                                if let Ok((w, h, rgba)) = qoi::decode(&bytes) {
                                    let id =
                                        Gfx::tex_rgba(ctx, w as u16, h as u16, &rgba, true);
                                    textures.insert(tp.clone(), id);
                                }
                            }
                        }
                        k += 1;
                    } else if !ui_queue.is_empty() {
                        let name = ui_queue.remove(0);
                        let p = format!("assets/textures/{}.qoi", name);
                        if let Ok(bytes) = fread(&p).await {
                            if let Ok((w, h, rgba)) = qoi::decode(&bytes) {
                                let img = macroquad::texture::Image {
                                    bytes: rgba,
                                    width: w as u16,
                                    height: h as u16,
                                };
                                ui_tex.insert(name, Texture2D::from_image(&img));
                            }
                        }
                    } else {
                        break;
                    }
                }
                if k >= tex_queue.len() && ui_queue.is_empty() {
                    load_pct = 0.85;
                    mode = Mode::LoadSnd(0);
                } else {
                    mode = Mode::LoadTex(k);
                }
            }
            Mode::LoadSnd(i) => {
                load_pct = 0.85 + 0.15 * (i as f32 / (weapons.len() + 2) as f32);
                clear_background(SKYBLUE);
                draw_text("CHICKEN GUN RS", 60.0, sh / 2.0 - 60.0, 60.0, WHITE);
                draw_text("loading sounds ...", 60.0, sh / 2.0, 30.0, YELLOW);
                draw_rectangle(60.0, sh / 2.0 + 30.0, (sw - 120.0) * load_pct, 16.0, ORANGE);
                draw_rectangle_lines(60.0, sh / 2.0 + 30.0, sw - 120.0, 16.0, 2.0, WHITE);
                next_frame().await;
                let (s, _) = Snd::new(&weapons).await;
                snd = Some(s);
                mode = Mode::Menu(MenuTab::Main);
                println!("loading complete, entering menu");
            }

            // ================= MAIN MENU =================
            Mode::Menu(ref tab) => {
                if !music_started {
                    music_started = true;
                    if let Some(s) = &snd {
                        s.start_music();
                    }
                }
                menu_time += dt;
                let sc = scene.as_ref().unwrap();
                let rg = rig.as_ref().unwrap();

                // orbit camera around spawn, world visible behind menu
                let target = sc.spawn + Vec3::new(0.0, 1.2, 0.0);
                cam.yaw = menu_time * 0.25;
                cam.pitch = -0.18;
                cam.fov = 60f32.to_radians();
                let fwd = cam.forward();
                cam.pos = target - fwd * 5.5;
                let view = cam.view();
                let proj = cam.proj(sw / sh);
                let viewproj = proj * view;
                let mut u = U3d {
                    model: Mat4::IDENTITY,
                    viewproj,
                    view,
                    lightdir: [-0.4, -1.0, -0.3],
                    ambient: [sc.ambient.x, sc.ambient.y, sc.ambient.z],
                    fogcolor: [sc.fog_color.x, sc.fog_color.y, sc.fog_color.z],
                    colormul: [1.0, 1.0, 1.0, 1.0],
                    fogend: [sc.fog_end],
                };
                ctx.begin_default_pass(PassAction::Clear {
                    color: Some((sc.fog_color.x, sc.fog_color.y, sc.fog_color.z, 1.0)),
                    depth: Some(1.0),
                    stencil: None,
                });
                draw_world(ctx, &gfx, &u, &statics, &sc.mats[..], gfx.white, &textures);
                let base = Mat4::from_translation(sc.spawn) * Mat4::from_rotation_y(menu_time * 0.8);
                draw_chicken(
                    ctx, &gfx, &mut u, base, rg, &rig_gpu, &weapons, cur_w, &weap_gpu,
                    gfx.white, &textures, true,
                );
                ctx.end_render_pass();

                // 2d overlay
                match tab {
                    MenuTab::Main => {
                        let mx = sw / 2.0;
                        draw_text("CHICKEN GUN", mx - 340.0, 110.0, 96.0, Color::new(1.0, 0.85, 0.25, 1.0));
                        draw_text("RS  -  OpenCG PORT TO RUST", mx - 250.0, 150.0, 36.0, WHITE);
                        let bw = 340.0;
                        if button(mx - bw / 2.0, sh - 300.0, bw, 64.0, "PLAY") {
                            // reset player into the world
                            player.pos = sc.spawn;
                            player.vel = Vec3::ZERO;
                            player.hp = 100.0;
                            player.dead_t = 0.0;
                            eye_h = (rg.ymax - rg.ymin) * 0.85;
                            cam.pos = player.pos + Vec3::Y * eye_h;
                            cam.yaw = 0.6;
                            cam.pitch = -0.05;
                            cam.fov = 75f32.to_radians();
                            grabbed = true;
                            set_cursor_grab(true);
                            show_mouse(false);
                            mouse_prev = None;
                            mode = Mode::Game;
                        }
                        if button(mx - bw / 2.0, sh - 220.0, bw, 64.0, "WEAPONS") {
                            mode = Mode::Menu(MenuTab::Weapons);
                        }
                        if !cfg!(target_arch = "wasm32")
                            && button(mx - bw / 2.0, sh - 140.0, bw, 64.0, "QUIT")
                        {
                            miniquad::window::order_quit();
                        }
                        draw_text(
                            "assets extracted from the open OpenCG dump - smalltown map - 20 real weapons",
                            20.0,
                            sh - 20.0,
                            22.0,
                            Color::new(1.0, 1.0, 1.0, 0.7),
                        );
                    }
                    MenuTab::Weapons => {
                        draw_weapon_menu(&weapons, cur_w, &ui_tex, &mut |idx| {
                            cur_w = idx;
                            ammos[idx] = ammos[idx].max(0);
                        });
                        if is_key_pressed(KeyCode::Escape) || is_key_pressed(KeyCode::Tab) {
                            mode = Mode::Menu(MenuTab::Main);
                        }
                        if button(sw - 260.0, sh - 90.0, 220.0, 56.0, "BACK") {
                            mode = Mode::Menu(MenuTab::Main);
                        }
                    }
                }
                next_frame().await;
            }

            // ================= GAME =================
            Mode::Game => {
                let sc = scene.as_ref().unwrap();
                let rg = rig.as_ref().unwrap();
                let wmeta_cur = wmeta(&weapons[cur_w].id);

                // ---------- input ----------
                if is_key_pressed(KeyCode::Escape) {
                    if wmenu_open {
                        wmenu_open = false;
                        grabbed = true;
                        set_cursor_grab(true);
                        show_mouse(false);
                    } else {
                        grabbed = false;
                        set_cursor_grab(false);
                        show_mouse(true);
                        wmenu_open = false;
                    }
                }
                if is_mouse_button_pressed(MouseButton::Left) && !grabbed && !wmenu_open {
                    grabbed = true;
                    just_grabbed = true;
                    set_cursor_grab(true);
                    show_mouse(false);
                    mouse_prev = None;
                }
                if is_key_pressed(KeyCode::Tab) {
                    wmenu_open = !wmenu_open;
                    if wmenu_open {
                        grabbed = false;
                        set_cursor_grab(false);
                        show_mouse(true);
                    } else {
                        grabbed = true;
                        set_cursor_grab(true);
                        show_mouse(false);
                    }
                }
                if is_key_pressed(KeyCode::V) {
                    player.third = !player.third;
                }
                if !wmenu_open {
                    if is_key_down(KeyCode::R)
                        && reloading <= 0.0
                        && ammos[cur_w] < weapons[cur_w].stats.max_ammo
                    {
                        reloading = 1.0;
                        if let Some(s) = &snd {
                            s.play(&weapons[cur_w].stats.reload_s);
                        }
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
                }

                if grabbed && !wmenu_open {
                    let (mx, my) = mouse_position();
                    if let Some((px, py)) = mouse_prev {
                        let dx = mx - px;
                        let dy = my - py;
                        let sens = if aiming { SENS * 0.35 } else { SENS };
                        cam.yaw += dx * sens;
                        cam.pitch = (cam.pitch - dy * sens).clamp(-1.5, 1.5);
                    }
                    mouse_prev = Some((mx, my));
                }

                // ---------- movement ----------
                let move_ok = grabbed && !wmenu_open && player.dead_t <= 0.0;
                let fwd = Vec3::new(cam.yaw.sin(), 0.0, -cam.yaw.cos());
                let right = Vec3::new(cam.yaw.cos(), 0.0, cam.yaw.sin());
                let mut mv = Vec3::ZERO;
                if move_ok {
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
                }
                let moving = mv.length_squared() > 0.01;
                if moving {
                    mv = mv.normalize() * RUN;
                }
                player.vel.x = mv.x;
                player.vel.z = mv.z;
                let fall_speed = player.vel.y;
                player.vel.y -= GRAV * dt;
                if player.on_ground && move_ok && is_key_down(KeyCode::Space) {
                    player.vel.y = JUMP_V;
                    player.on_ground = false;
                    if let Some(s) = &snd {
                        if let Some(j) = &s.jump {
                            play_sound(
                                j,
                                PlaySoundParams {
                                    looped: false,
                                    volume: 0.6,
                                },
                            );
                        }
                    }
                }
                player.pos += player.vel * dt;

                // collide: two spheres
                let h = rg.ymax - rg.ymin;
                let r1 = 0.32f32;
                let spheres = [
                    player.pos + Vec3::Y * (r1 * 0.9),
                    player.pos + Vec3::Y * (h * 0.55).min(1.1),
                ];
                let was_ground = player.on_ground;
                player.on_ground = false;
                for _ in 0..3 {
                    let mut moved = false;
                    for s in spheres.iter() {
                        for c in sc.colliders.iter() {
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
                if player.on_ground && !was_ground && fall_speed < -14.0 {
                    let dmg = (-fall_speed - 14.0) * 5.0;
                    player.hp -= dmg;
                    player.hurt_flash = 1.0;
                    if let Some(s) = &snd {
                        if let Some(hs) = &s.hit {
                            play_sound(
                                hs,
                                PlaySoundParams {
                                    looped: false,
                                    volume: 0.9,
                                },
                            );
                        }
                    }
                }
                // footsteps
                if player.on_ground && moving {
                    player.step_t += dt;
                    if player.step_t > 0.38 {
                        player.step_t = 0.0;
                        if let Some(s) = &snd {
                            if let Some(st) = &s.step {
                                play_sound(
                                    st,
                                    PlaySoundParams {
                                        looped: false,
                                        volume: 0.4,
                                    },
                                );
                            }
                        }
                    }
                }
                // death + respawn
                if player.hp <= 0.0 {
                    player.dead_t += dt;
                    if player.dead_t > 1.2 {
                        player.pos = sc.spawn;
                        player.vel = Vec3::ZERO;
                        player.hp = 100.0;
                        player.dead_t = 0.0;
                        player.hurt_flash = 0.4;
                    }
                }
                player.hurt_flash -= dt;

                // camera
                eye_h = (rg.ymax - rg.ymin) * 0.85;
                cam.pos = player.pos + Vec3::Y * eye_h;
                if player.third {
                    cam.pos -= cam.forward() * 3.2;
                }

                // sniper aim
                aiming = grabbed
                    && !wmenu_open
                    && !player.third
                    && is_mouse_button_down(MouseButton::Right)
                    && weapons[cur_w].id == "sniper_ssg3000";
                let want_fov = if aiming { 16f32 } else { 75f32 };
                cam.fov += (want_fov.to_radians() - cam.fov) * 10.0 * dt;
                cam.fov = cam.fov.clamp(16f32.to_radians(), 75f32.to_radians());

                // ---------- shooting ----------
                cooldown -= dt;
                reloading -= dt;
                if reloading <= 0.0 && grabbed && !wmenu_open && !just_grabbed
                    && player.dead_t <= 0.0
                    && is_mouse_button_down(MouseButton::Left)
                    && cooldown <= 0.0
                {
                    let w = &weapons[cur_w];
                    if ammos[cur_w] > 0 {
                        ammos[cur_w] -= 1;
                        cooldown = w.stats.shoot_dur.max(0.05);
                        if let Some(s) = &snd {
                            s.play(&w.stats.shoot_s);
                        }
                        let flash_tex = ui_tex.get("GunFlash");
                        let _ = flash_tex;
                        let muzz = cam.pos + cam.right() * FLASH_POS.x + Vec3::Y * FLASH_POS.y
                            + cam.forward() * (-FLASH_POS.z);
                        effects.push(Effect {
                            pos: muzz,
                            normal: Vec3::Y,
                            kind: 0,
                            to: Vec3::ZERO,
                            t: 0.0,
                            life: 0.06,
                        });
                        // hitscan
                        let cone = (w.stats.spread[0] + 0.004).max(0.002) * if aiming { 0.25 } else { 1.0 };
                        let dir = (cam.forward()
                            + cam.right() * macroquad::rand::gen_range(-cone, cone)
                            + Vec3::Y * macroquad::rand::gen_range(-cone, cone))
                        .normalize();
                        let range = if data::is_melee(&w.id) { 2.3 } else { 250.0 };
                        let mut best: Option<(f32, Vec3, Vec3)> = None;
                        for c in sc.colliders.iter() {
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
                        if let Some(s) = &snd {
                            s.play(&weapons[cur_w].stats.dry_s);
                        }
                    }
                }

                for e in effects.iter_mut() {
                    e.t += dt;
                }
                effects.retain(|e| e.t < e.life);
                hitmark -= dt;

                // ---------- render 3D ----------
                let view = cam.view();
                let proj = cam.proj(sw / sh);
                let viewproj = proj * view;
                let fog = sc.fog_color;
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
                    ambient: [sc.ambient.x, sc.ambient.y, sc.ambient.z],
                    fogcolor: [fog.x, fog.y, fog.z],
                    colormul: [1.0, 1.0, 1.0, 1.0],
                    fogend: [sc.fog_end],
                };
                draw_world(ctx, &gfx, &u, &statics, &sc.mats[..], gfx.white, &textures);
                if player.third {
                    let base = Mat4::from_translation(player.pos) * Mat4::from_rotation_y(cam.yaw);
                    draw_chicken(
                        ctx, &gfx, &mut u, base, rg, &rig_gpu, &weapons, cur_w, &weap_gpu,
                        gfx.white, &textures, true,
                    );
                }

                // effects (blended, world space)
                {
                    let mut quads: Vec<gfx::Vtx> = Vec::new();
                    let cam_r = cam.right();
                    let cam_u = Vec3::Y;
                    for e in &effects {
                        let a = (1.0 - e.t / e.life).max(0.0);
                        match e.kind {
                            0 => {
                                let s = 0.22 + 0.12 * a;
                                quad_verts(
                                    e.pos,
                                    cam_r * s,
                                    cam_u * s,
                                    Vec4::new(1.0, 0.85, 0.4, 0.9 * a),
                                    &mut quads,
                                );
                            }
                            1 => {
                                let dir = (e.to - e.pos).normalize_or_zero();
                                if dir.length_squared() > 0.0 {
                                    let side =
                                        dir.cross(cam.forward()).normalize_or_zero() * 0.015;
                                    let mid = (e.pos + e.to) * 0.5;
                                    quad_verts(
                                        mid,
                                        dir * ((e.to - e.pos).length() * 0.5),
                                        side,
                                        Vec4::new(1.0, 0.8, 0.45, 0.55 * a),
                                        &mut quads,
                                    );
                                }
                            }
                            2 => {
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
                        Gfx::draw_quads(ctx, &gfx, gfx.white, &quads, &u);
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
                    let ex = w.extents;
                    let align = if ex.x >= ex.y && ex.x >= ex.z {
                        std::f32::consts::FRAC_PI_2
                    } else if ex.z >= ex.y {
                        std::f32::consts::PI
                    } else {
                        0.0
                    };
                    let bob_t = time * 9.0;
                    let bob = if player.on_ground && moving {
                        Vec3::new(bob_t.cos() * 0.008, (bob_t * 2.0).sin().abs() * 0.01, 0.0)
                    } else {
                        Vec3::ZERO
                    };
                    let vm = cam.cam_world()
                        * Mat4::from_translation(VM_OFFSET + bob)
                        * Mat4::from_rotation_y(align)
                        * Mat4::from_translation(-w.center)
                        * rg.root_inv;
                    u.model = vm;
                    for (vb, ib, n, tex) in weap_gpu[cur_w].iter() {
                        let tex = textures.get(tex).copied().unwrap_or(gfx.white);
                        Gfx::draw(ctx, gfx.pipe_opaque, tex, *vb, *ib, *n, &u);
                    }
                    // muzzle flash sprite (GunFlash from the original) in viewmodel space
                    if effects.iter().any(|e| e.kind == 0) {
                        let flash_pos = VM_OFFSET
                            + Vec3::new(0.0, 0.06, -(w.extents.z.max(w.extents.x) * 0.5 + 0.25));
                        let center = cam
                            .cam_world()
                            .transform_point3(flash_pos);
                        let mut fq: Vec<gfx::Vtx> = Vec::new();
                        quad_verts(
                            center,
                            cam.right() * 0.25,
                            Vec3::Y * 0.25,
                            Vec4::new(1.0, 1.0, 0.85, 0.95),
                            &mut fq,
                        );
                        let ftex = ui_tex.get("GunFlash");
                        Gfx::draw_quads(
                            ctx,
                            &gfx,
                            ftex.map_or(gfx.white, macroquad::texture::Texture2D::raw_miniquad_id),
                            &fq,
                            &u,
                        );
                    }
                    ctx.end_render_pass();
                }

                // ---------- HUD ----------
                let w = &weapons[cur_w];
                let cx = sw / 2.0;
                let cy = sh / 2.0;
                if let Some(ch) = ui_tex.get("circle-2thin") {
                    if !aiming && !player.third {
                        draw_icon(ch, cx, cy, 42.0, 42.0);
                    }
                } else if !aiming && !player.third {
                    draw_rectangle(cx - 9.0, cy - 1.0, 18.0, 2.0, Color::new(1.0, 1.0, 1.0, 0.7));
                    draw_rectangle(cx - 1.0, cy - 9.0, 2.0, 18.0, Color::new(1.0, 1.0, 1.0, 0.7));
                }
                if aiming {
                    if let Some(scope) = ui_tex.get("sniper_mode") {
                        draw_texture_ex(
                            scope,
                            0.0,
                            0.0,
                            WHITE,
                            DrawTextureParams {
                                dest_size: Some(vec2(sw, sh)),
                                ..Default::default()
                            },
                        );
                    }
                }
                if hitmark > 0.0 {
                    let c = Color::new(1.0, 0.3, 0.2, (hitmark / 0.15).min(1.0));
                    for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                        draw_rectangle(cx + dx * 12.0 - 1.5, cy + dy * 12.0 - 1.5, 4.0, 4.0, c);
                    }
                }

                // damage vignette
                let vig = player.hurt_flash.max(if player.hp < 30.0 {
                    0.25 + 0.15 * (time * 4.0).sin()
                } else {
                    0.0
                });
                if vig > 0.0 {
                    if let Some(rd) = ui_tex.get("RedDamage_1") {
                        draw_texture_ex(
                            rd,
                            0.0,
                            0.0,
                            Color::new(1.0, 1.0, 1.0, vig.min(0.85)),
                            DrawTextureParams {
                                dest_size: Some(vec2(sw, sh)),
                                ..Default::default()
                            },
                        );
                    } else {
                        draw_rectangle(
                            0.0,
                            0.0,
                            sw,
                            sh,
                            Color::new(0.8, 0.0, 0.0, vig * 0.5),
                        );
                    }
                }
                if player.dead_t > 0.0 {
                    draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.5, 0.0, 0.0, 0.5));
                    let t = "YOU DIED - RESPAWNING";
                    let dim = measure_text(t, None, 60, 2.0);
                    draw_text(t, cx - dim.width / 2.0, cy, 60.0, WHITE);
                }

                // hp bar (bottom left) with plus icon
                {
                    let bx = 24.0;
                    let by = sh - 92.0;
                    if let Some(p) = ui_tex.get("plus") {
                        draw_icon(p, bx + 26.0, by + 26.0, 44.0, 44.0);
                    }
                    draw_rectangle(bx + 56.0, by + 12.0, 260.0, 28.0, Color::new(0.0, 0.0, 0.0, 0.6));
                    let hpc = if player.hp > 60.0 {
                        Color::new(0.25, 0.8, 0.25, 0.95)
                    } else if player.hp > 30.0 {
                        Color::new(0.9, 0.75, 0.1, 0.95)
                    } else {
                        Color::new(0.9, 0.15, 0.1, 0.95)
                    };
                    draw_rectangle(
                        bx + 58.0,
                        by + 14.0,
                        256.0 * (player.hp / 100.0).max(0.0),
                        24.0,
                        hpc,
                    );
                    draw_text(
                        &format!("{} HP", player.hp.max(0.0) as i32),
                        bx + 58.0,
                        by + 8.0,
                        24.0,
                        WHITE,
                    );
                }

                // ammo + weapon icon (bottom right)
                {
                    let ammo_s = if reloading > 0.0 {
                        "RELOADING".to_string()
                    } else {
                        format!("{}/{}", ammos[cur_w].max(0), w.stats.max_ammo)
                    };
                    draw_text(&ammo_s, sw - 300.0, sh - 76.0, 56.0, YELLOW);
                    let (_, wname) = wmeta_cur;
                    draw_text(wname, sw - 300.0, sh - 30.0, 30.0, WHITE);
                    if let Some(icon) = wmeta_cur.0.and_then(|n| ui_tex.get(n)) {
                        draw_icon(icon, sw - 110.0, sh - 70.0, 140.0, 110.0);
                    }
                    if let Some(si) = ui_tex.get("ShootIcon2") {
                        draw_icon(si, sw - 240.0, sh - 62.0, 70.0, 70.0);
                    }
                }

                // weapon menu overlay
                if wmenu_open {
                    draw_weapon_menu(&weapons, cur_w, &ui_tex, &mut |idx| {
                        cur_w = idx;
                        reloading = 0.0;
                    });
                }

                // debug overlay
                if is_key_down(KeyCode::F3) {
                    font_hint += 1;
                    let lines = [
                        format!("fps {:.0}", fps_smooth),
                        format!("pos {:.1} {:.1} {:.1}", player.pos.x, player.pos.y, player.pos.z),
                        format!("hp {} vel {:.1}", player.hp as i32, player.vel.y),
                        format!(
                            "w {} ammo {} tex {} coll {}",
                            weapons[cur_w].id,
                            ammos[cur_w],
                            textures.len(),
                            sc.colliders.len()
                        ),
                    ];
                    for (i, l) in lines.iter().enumerate() {
                        draw_text(l, 16.0, 40.0 + 30.0 * i as f32, 26.0, GREEN);
                    }
                }
                draw_text(
                    "WASD move - LMB shoot - RMB aim (sniper) - R reload - TAB weapons - V third person - ESC mouse",
                    14.0,
                    sh - 14.0,
                    20.0,
                    Color::new(1.0, 1.0, 1.0, 0.55),
                );

                next_frame().await;
            }
        }
    }
}

// weapon selection grid built from the original icons + stats
fn draw_weapon_menu(
    weapons: &[Weapon],
    cur_w: usize,
    ui_tex: &HashMap<String, Texture2D>,
    select: &mut dyn FnMut(usize),
) {
    let (sw, sh) = (screen_width(), screen_height());
    let (mx, my) = mouse_position();
    // dim world behind
    draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.0, 0.02, 0.05, 0.72));
    draw_text("SELECT WEAPON", sw / 2.0 - 190.0, 64.0, 54.0, Color::new(1.0, 0.85, 0.25, 1.0));

    let cols = 2.0f32;
    let rows = (weapons.len() as f32 / cols).ceil();
    let cell_w = 330.0f32;
    let cell_h = 64.0f32;
    let gx = sw / 2.0 - cell_w * cols / 2.0 - 10.0;
    let gy = 100.0f32;

    for (i, w) in weapons.iter().enumerate() {
        let cx = gx + (i as f32 % cols) * (cell_w + 20.0);
        let cy = gy + (i as f32 / cols).floor() * (cell_h + 8.0);
        if cy + cell_h > sh - 70.0 {
            // too many rows for the screen: still draw but compress
        }
        let (icon, name) = wmeta(&w.id);
        let hov = mx >= cx && mx <= cx + cell_w && my >= cy && my <= cy + cell_h;
        let sel = i == cur_w;
        let bg = if sel {
            Color::new(0.55, 0.42, 0.08, 0.95)
        } else if hov {
            Color::new(0.22, 0.26, 0.3, 0.95)
        } else {
            Color::new(0.1, 0.12, 0.15, 0.92)
        };
        draw_rectangle(cx, cy, cell_w, cell_h, bg);
        let line_c = if sel { YELLOW } else { Color::new(0.4, 0.45, 0.5, 0.8) };
        draw_rectangle_lines(cx, cy, cell_w, cell_h, 2.0, line_c);
        // icon
        if let Some(icon) = icon.and_then(|n| ui_tex.get(n)) {
            draw_icon(icon, cx + 56.0, cy + cell_h / 2.0, 96.0, cell_h - 12.0);
        } else {
            draw_text("?", cx + 48.0, cy + cell_h / 2.0 + 10.0, 40.0, GRAY);
        }
        // name + stats
        draw_text(name, cx + 112.0, cy + 26.0, 26.0, WHITE);
        draw_text(
            &format!(
                "dmg {}   ammo {}",
                w.stats.damage as i32,
                w.stats.max_ammo
            ),
            cx + 112.0,
            cy + 52.0,
            24.0,
            Color::new(1.0, 0.8, 0.3, 0.95),
        );
        // number key hint
        draw_text(
            &format!("{}", (i + 1) % 10),
            cx + cell_w - 22.0,
            cy + 24.0,
            22.0,
            Color::new(1.0, 1.0, 1.0, 0.5),
        );
        if hov && is_mouse_button_released(MouseButton::Left) {
            select(i);
        }
    }
    let _ = rows;
}

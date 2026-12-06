// Chicken Gun (OpenCG) → Rust + macroquad/miniquad FPS demo
// UI/menus/HUD built from the game's own extracted textures & sounds.
mod cgm;
mod collider;
mod data;
mod gfx;
mod json;
mod qoi;

use data::{fread, Collider, Extras, Rig, SceneData, Weapon, WStats};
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
    kind: u8, // 0 flash 1 tracer 2 impact 3 explosion
    to: Vec3,
    t: f32,
    life: f32,
}

struct Bot {
    pos: Vec3,
    vel: Vec3,
    yaw: f32,
    hp: f32,
    alive: bool,
    respawn: f32,
    name: String,
    kills: i32,
    deaths: i32,
    widx: usize,
    target: Vec3,
    think: f32,
    fire_t: f32,
}

struct Projectile {
    pos: Vec3,
    vel: Vec3,
    fuse: f32,
}

struct Pickup {
    pos: Vec3,
    kind: u8, // 0 heart 1 ammo
    active: bool,
    respawn: f32,
}

struct KillFeed {
    from: String,
    to: String,
    t: f32,
}

// mobile-style controls (like the original): left joystick, right look-drag, buttons
struct TouchCtl {
    seen: bool,
    move_id: Option<u64>,
    move_anchor: Vec2,
    move_vec: Vec2, // -1..1
    look_id: Option<u64>,
    look_last: Vec2,
    fire: bool,
    jump_req: bool,
    grenade_req: bool,
    aim_req: bool,
}
impl TouchCtl {
    fn new() -> TouchCtl {
        TouchCtl {
            seen: false,
            move_id: None,
            move_anchor: Vec2::ZERO,
            move_vec: Vec2::ZERO,
            look_id: None,
            look_last: Vec2::ZERO,
            fire: false,
            jump_req: false,
            grenade_req: false,
            aim_req: false,
        }
    }
}

// ---------- sounds ----------
struct Snd {
    map: HashMap<String, Sound>,
    music: Option<Sound>,
    jump: Option<Sound>,
    step: Option<Sound>,
    hit: Option<Sound>,
    pickup: Option<Sound>,
    boom: Option<Sound>,
    scream: Option<Sound>,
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
        let pickup = load_opt("sounds/AmmoSound.ogg").await;
        let boom = load_opt("sounds/bomb_explosion2.ogg").await;
        let scream = load_opt("sounds/scream7.ogg").await;
        (
            Snd {
                map,
                music,
                jump,
                step,
                hit,
                pickup,
                boom,
                scream,
            },
            total + 7,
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
    last_hit_by: String,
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

fn draw_icon_ex(tex: &Texture2D, c: Vec2, box_w: f32, box_h: f32, tint: Color) {
    let s = (box_w / tex.width()).min(box_h / tex.height());
    let w = tex.width() * s;
    let h = tex.height() * s;
    draw_texture_ex(
        tex,
        c.x - w / 2.0,
        c.y - h / 2.0,
        tint,
        DrawTextureParams {
            dest_size: Some(vec2(w, h)),
            ..Default::default()
        },
    );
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
    for tch in macroquad::input::touches() {
        let p = tch.position;
        if p.x >= x && p.x <= x + w && p.y >= y && p.y <= y + h {
            if tch.phase == macroquad::input::TouchPhase::Ended {
                return true;
            }
        }
    }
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

fn ray_sphere(ro: Vec3, rd: Vec3, c: Vec3, r: f32) -> Option<f32> {
    let oc = ro - c;
    let b = oc.dot(rd);
    let cc = oc.length_squared() - r * r;
    let disc = b * b - cc;
    if disc < 0.0 {
        return None;
    }
    let t = -b - disc.sqrt();
    if t > 0.01 {
        Some(t)
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn explosion(
    pos: Vec3,
    radius: f32,
    max_dmg: f32,
    killer: &str,
    effects: &mut Vec<Effect>,
    bots: &mut [Bot],
    player: &mut Player,
    snd: Option<&Snd>,
    killfeed: &mut Vec<KillFeed>,
    player_kills: &mut i32,
) {
    effects.push(Effect {
        pos,
        normal: Vec3::Y,
        kind: 3,
        to: Vec3::ZERO,
        t: 0.0,
        life: 0.5,
    });
    if let Some(s) = snd {
        if let Some(b) = &s.boom {
            play_sound(
                b,
                PlaySoundParams {
                    looped: false,
                    volume: 1.0,
                },
            );
        }
    }
    for b in bots.iter_mut() {
        if !b.alive {
            continue;
        }
        let d = (b.pos + Vec3::Y * 0.8 - pos).length();
        if d < radius {
            b.hp -= max_dmg * (1.0 - d / radius);
            if b.hp <= 0.0 {
                b.alive = false;
                b.deaths += 1;
                b.respawn = 4.0;
                if killer == "You" {
                    *player_kills += 1;
                    killfeed.push(KillFeed {
                        from: "You".to_string(),
                        to: b.name.clone(),
                        t: 0.0,
                    });
                }
                if let Some(s) = snd {
                    if let Some(sc) = &s.scream {
                        play_sound(
                            sc,
                            PlaySoundParams {
                                looped: false,
                                volume: 0.8,
                            },
                        );
                    }
                }
            }
        }
    }
    let d = (player.pos + Vec3::Y * 0.9 - pos).length();
    if d < radius && player.dead_t <= 0.0 {
        player.hp -= max_dmg * (1.0 - d / radius);
        player.hurt_flash = 1.0;
        player.last_hit_by = killer.to_string();
    }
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
        "TouchpadSprite",
        "ButtonSpacebarSprite",
        "the_button",
        "CarrerButtonUp",
        "chicken_egg.png",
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
        last_hit_by: "world".to_string(),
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
    let mut extras: Option<Extras> = None;
    let mut bots: Vec<Bot> = Vec::new();
    let mut projectiles: Vec<Projectile> = Vec::new();
    let mut pickups: Vec<Pickup> = Vec::new();
    let mut killfeed: Vec<KillFeed> = Vec::new();
    let mut player_kills = 0i32;
    let mut player_deaths = 0i32;
    let mut grenade_count = 3i32;
    let mut paused = false;
    let mut tc = TouchCtl::new();
    let mut extra_gpu: HashMap<String, (miniquad::BufferId, miniquad::BufferId, i32, Vec3)> =
        HashMap::new();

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
                        match data::load_extras().await {
                            Ok(x) => {
                                let mesh_center = |verts: &Vec<gfx::Vtx>| -> Vec3 {
                                    let mut mn = Vec3::splat(f32::MAX);
                                    let mut mx = Vec3::splat(f32::MIN);
                                    for v in verts {
                                        let p = Vec3::new(v.pos[0], v.pos[1], v.pos[2]);
                                        mn = mn.min(p);
                                        mx = mx.max(p);
                                    }
                                    (mn + mx) * 0.5
                                };
                                let ctx3 = macroquad::get_quad_context();
                                for (name, geo) in [
                                    ("heart", &x.heart),
                                    ("ammo", &x.ammo),
                                    ("egg", &x.egg_grenade),
                                ] {
                                    let (vb, ib) =
                                        Gfx::mesh_buffers(ctx3, &geo.0, &geo.1);
                                    let c = mesh_center(&geo.0);
                                    extra_gpu
                                        .insert(name.to_string(), (vb, ib, geo.1.len() as i32, c));
                                }
                                extras = Some(x);
                            }
                            Err(e) => eprintln!("extras: {}", e),
                        }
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
                        for p in [
                            format!("assets/textures/{}.qoi", name),
                            format!("assets/textures/{}.png.qoi", name),
                        ] {
                            if let Ok(bytes) = fread(&p).await {
                                if let Ok((w, h, rgba)) = qoi::decode(&bytes) {
                                    let img = macroquad::texture::Image {
                                        bytes: rgba,
                                        width: w as u16,
                                        height: h as u16,
                                    };
                                    ui_tex.insert(name, Texture2D::from_image(&img));
                                }
                                break;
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
                            grenade_count = 3;
                            player_kills = 0;
                            player_deaths = 0;
                            killfeed.clear();
                            projectiles.clear();
                            // bots
                            bots.clear();
                            if let Some(x) = &extras {
                                let mut used: Vec<String> = Vec::new();
                                for bi in 0..8usize {
                                    let name = x.names.get(bi * 3 % x.names.len().max(1)).cloned().unwrap_or_else(|| format!("Bot{}", bi + 1));
                                    let _ = used.get(0);
                                    bots.push(Bot {
                                        pos: sc.spawn + Vec3::new(
                                            macroquad::rand::gen_range(-25.0, 25.0),
                                            0.0,
                                            macroquad::rand::gen_range(-25.0, 25.0),
                                        ),
                                        vel: Vec3::ZERO,
                                        yaw: 0.0,
                                        hp: 100.0,
                                        alive: true,
                                        respawn: 0.0,
                                        name,
                                        kills: 0,
                                        deaths: 0,
                                        widx: (bi * 5) % weapons.len(),
                                        target: sc.spawn,
                                        think: 0.0,
                                        fire_t: 2.0,
                                    });
                                }
                                // snap bots onto ground
                                for b in bots.iter_mut() {
                                    let ro = Vec3::new(b.pos.x, 60.0, b.pos.z);
                                    let rd = Vec3::new(0.0, -1.0, 0.0);
                                    let mut best: Option<f32> = None;
                                    for c in sc.colliders.iter() {
                                        if c.trig { continue; }
                                        if let Some((t, n)) = c.ray(ro, rd) {
                                            if n.y > 0.6 && best.map_or(true, |bt| t < bt) {
                                                best = Some(t);
                                            }
                                        }
                                    }
                                    if let Some(t) = best {
                                        b.pos.y = 60.0 - t;
                                    }
                                }
                            }
                            // pickups
                            pickups.clear();
                            for (kind, dx, dz) in [
                                (0u8, 8.0f32, 8.0f32),
                                (0u8, -14.0, 18.0),
                                (0u8, 28.0, -6.0),
                                (1u8, 2.0, -18.0),
                                (1u8, 24.0, 14.0),
                                (1u8, -22.0, -8.0),
                            ]
                            .iter()
                            {
                                let x = sc.spawn.x + *dx;
                                let z = sc.spawn.z + *dz;
                                let ro = Vec3::new(x, 60.0, z);
                                let rd = Vec3::new(0.0, -1.0, 0.0);
                                let mut y = sc.spawn.y + 1.0;
                                for c in sc.colliders.iter() {
                                    if c.trig { continue; }
                                    if let Some((t, n)) = c.ray(ro, rd) {
                                        if n.y > 0.6 && 60.0 - t < y {
                                            y = 60.0 - t;
                                        }
                                    }
                                }
                                pickups.push(Pickup {
                                    pos: Vec3::new(x, y + 0.9, z),
                                    kind: *kind,
                                    active: true,
                                    respawn: 0.0,
                                });
                            }
                            paused = false;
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

                // touch control rects (mobile layout, like the original)
                let fire_r = Rect::new(sw - 150.0, sh - 150.0, 120.0, 120.0);
                let jump_r = Rect::new(sw - 270.0, sh - 130.0, 92.0, 92.0);
                let nade_r = Rect::new(sw - 270.0, sh - 260.0, 92.0, 92.0);
                let wep_r = Rect::new(sw - 150.0, sh - 290.0, 110.0, 110.0);
                let pause_r = Rect::new(sw - 84.0, 14.0, 70.0, 70.0);

                // ---------- input ----------
                if is_key_pressed(KeyCode::Escape) {
                    if wmenu_open {
                        wmenu_open = false;
                        grabbed = true;
                        set_cursor_grab(true);
                        show_mouse(false);
                    } else {
                        paused = !paused;
                        if paused {
                            grabbed = false;
                            set_cursor_grab(false);
                            show_mouse(true);
                        } else {
                            grabbed = true;
                            set_cursor_grab(true);
                            show_mouse(false);
                        }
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

                // ---------- touch input (mobile-style, like the original) ----------
                let touches = macroquad::input::touches();
                if !touches.is_empty() {
                    tc.seen = true;
                }
                if !paused {
                    let mut fire = false;
                    for tch in touches.iter() {
                        let p = tch.position;
                        let in_rect = |r: Rect| p.x >= r.x && p.x <= r.x + r.w && p.y >= r.y && p.y <= r.y + r.h;
                        match tch.phase {
                            macroquad::input::TouchPhase::Started => {
                                if in_rect(fire_r) {
                                    fire = true;
                                } else if in_rect(jump_r) {
                                    tc.jump_req = true;
                                } else if in_rect(nade_r) {
                                    tc.grenade_req = true;
                                } else if in_rect(wep_r) {
                                    wmenu_open = !wmenu_open;
                                } else if in_rect(pause_r) {
                                    paused = true;
                                    grabbed = false;
                                    set_cursor_grab(false);
                                    show_mouse(true);
                                } else if p.x < sw * 0.42 && p.y > sh * 0.35 && tc.move_id.is_none()
                                {
                                    tc.move_id = Some(tch.id);
                                    tc.move_anchor = p;
                                    tc.move_vec = Vec2::ZERO;
                                } else if tc.look_id.is_none() {
                                    tc.look_id = Some(tch.id);
                                    tc.look_last = p;
                                }
                            }
                            macroquad::input::TouchPhase::Moved
                            | macroquad::input::TouchPhase::Stationary => {
                                if tc.move_id == Some(tch.id) {
                                    let d = p - tc.move_anchor;
                                    let r = 76.0f32;
                                    tc.move_vec = (d / r).clamp_length_max(1.0);
                                } else if tc.look_id == Some(tch.id) {
                                    let d = p - tc.look_last;
                                    cam.yaw += d.x * 0.0045;
                                    cam.pitch = (cam.pitch - d.y * 0.0045).clamp(-1.5, 1.5);
                                    tc.look_last = p;
                                }
                                if in_rect(fire_r) {
                                    fire = true;
                                }
                            }
                            macroquad::input::TouchPhase::Ended
                            | macroquad::input::TouchPhase::Cancelled => {
                                if tc.move_id == Some(tch.id) {
                                    tc.move_id = None;
                                    tc.move_vec = Vec2::ZERO;
                                }
                                if tc.look_id == Some(tch.id) {
                                    tc.look_id = None;
                                }
                            }
                        }
                    }
                    tc.fire = fire;
                } else {
                    tc.fire = false;
                    tc.move_vec = Vec2::ZERO;
                }

                // grenade quick throw
                if !paused
                    && (is_key_pressed(KeyCode::G) || tc.grenade_req)
                    && grenade_count > 0
                    && (grabbed || tc.seen)
                    && !wmenu_open
                    && player.dead_t <= 0.0
                {
                    tc.grenade_req = false;
                    grenade_count -= 1;
                    let dir = cam.forward();
                    projectiles.push(Projectile {
                        pos: cam.pos + dir * 0.6,
                        vel: dir * 13.0 + Vec3::Y * 3.5,
                        fuse: 2.5,
                    });
                    if let Some(s) = &snd {
                        if let Some(p) = &s.pickup {
                            play_sound(
                                p,
                                PlaySoundParams {
                                    looped: false,
                                    volume: 0.6,
                                },
                            );
                        }
                    }
                }

                // ---------- movement ----------
                let move_ok = ((grabbed && !wmenu_open) || tc.seen)
                    && !wmenu_open
                    && !paused
                    && player.dead_t <= 0.0;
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
                let mut moving = mv.length_squared() > 0.01;
                if moving {
                    mv = mv.normalize() * RUN;
                }
                // touch joystick (mobile-style): full analog velocity
                if tc.move_vec.length_squared() > 0.01 {
                    let jm = (fwd * -tc.move_vec.y + right * tc.move_vec.x)
                        .clamp_length_max(1.0)
                        * RUN;
                    if !moving {
                        mv = jm;
                    }
                    moving = true;
                }
                player.vel.x = mv.x;
                player.vel.z = mv.z;
                let fall_speed = player.vel.y;
                player.vel.y -= GRAV * dt;
                let jump_now = (is_key_down(KeyCode::Space) || tc.jump_req) && !wmenu_open;
                tc.jump_req = false;
                if player.on_ground && move_ok && jump_now {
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
                    if player.dead_t <= 0.0 {
                        killfeed.push(KillFeed {
                            from: player.last_hit_by.clone(),
                            to: "You".to_string(),
                            t: 0.0,
                        });
                        player_deaths += 1;
                    }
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

                // ---------- bots ----------
                if !paused {
                    for b in bots.iter_mut() {
                        if !b.alive {
                            b.respawn -= dt;
                            if b.respawn <= 0.0 {
                                let ang: f32 = macroquad::rand::gen_range(0.0, 6.2831);
                                let r: f32 = macroquad::rand::gen_range(18.0, 42.0);
                                b.pos = Vec3::new(
                                    player.pos.x + ang.cos() * r,
                                    player.pos.y + 10.0,
                                    player.pos.z + ang.sin() * r,
                                );
                                let ro = Vec3::new(b.pos.x, b.pos.y + 40.0, b.pos.z);
                                let rd = Vec3::new(0.0, -1.0, 0.0);
                                let mut best: Option<(f32, Vec3)> = None;
                                for c in sc.colliders.iter() {
                                    if c.trig {
                                        continue;
                                    }
                                    if let Some((tt, n)) = c.ray(ro, rd) {
                                        if n.y > 0.6 && best.map_or(true, |(bt, _)| tt < bt) {
                                            best = Some((tt, n));
                                        }
                                    }
                                }
                                if let Some((tt, _)) = best {
                                    b.pos.y = ro.y - tt;
                                }
                                b.hp = 100.0;
                                b.alive = true;
                                b.vel = Vec3::ZERO;
                            }
                            continue;
                        }
                        // think
                        b.think -= dt;
                        let d_to_p = (player.pos - b.pos).length();
                        if b.think <= 0.0 {
                            b.think = macroquad::rand::gen_range(3.0, 8.0);
                            b.target = Vec3::new(
                                macroquad::rand::gen_range(-40.0, 60.0),
                                b.pos.y,
                                macroquad::rand::gen_range(-90.0, 70.0),
                            );
                        }
                        let aggro = d_to_p < 32.0;
                        if aggro {
                            b.target = player.pos;
                        }
                        let dir = Vec3::new(b.target.x - b.pos.x, 0.0, b.target.z - b.pos.z);
                        if dir.length_squared() > 1.0 {
                            let d2 = dir.normalize_or_zero() * 4.2;
                            b.vel.x = d2.x;
                            b.vel.z = d2.z;
                            let look = if aggro { player.pos - b.pos } else { dir };
                            b.yaw = look.x.atan2(-look.z);
                        } else {
                            b.vel.x = 0.0;
                            b.vel.z = 0.0;
                        }
                        b.vel.y -= GRAV * dt;
                        b.pos += b.vel * dt;
                        let hh = rg.ymax - rg.ymin;
                        let bsph = [
                            b.pos + Vec3::Y * 0.29,
                            b.pos + Vec3::Y * (hh * 0.55).min(1.1),
                        ];
                        let mut ground = false;
                        for _ in 0..2 {
                            let mut moved = false;
                            for s in bsph.iter() {
                                for c in sc.colliders.iter() {
                                    if c.trig {
                                        continue;
                                    }
                                    if let Some((corr, g)) = c.push_sphere(*s, 0.32) {
                                        b.pos += corr;
                                        if g {
                                            ground = true;
                                        }
                                        moved = true;
                                    }
                                }
                            }
                            if !moved {
                                break;
                            }
                        }
                        if ground && b.vel.y < 0.0 {
                            b.vel.y = 0.0;
                        }
                        // fire
                        b.fire_t -= dt;
                        if aggro && b.fire_t <= 0.0 && player.dead_t <= 0.0 {
                            b.fire_t = macroquad::rand::gen_range(0.7, 1.6);
                            let from = b.pos + Vec3::Y * 1.1;
                            let to = player.pos + Vec3::Y * eye_h;
                            let dirv = to - from;
                            let dist = dirv.length();
                            let dirn = dirv / dist;
                            let blocked = sc.colliders.iter().any(|c| {
                                !c.trig
                                    && c.ray(from, dirn).map_or(false, |(tt, _)| tt < dist - 0.4)
                            });
                            if !blocked {
                                let hit = macroquad::rand::gen_range(0.0, 1.0)
                                    < (0.45 - dist * 0.008).max(0.08);
                                let aim = if hit {
                                    to
                                } else {
                                    to + Vec3::new(
                                        macroquad::rand::gen_range(-2.0, 2.0),
                                        macroquad::rand::gen_range(-1.5, 1.5),
                                        macroquad::rand::gen_range(-2.0, 2.0),
                                    )
                                };
                                effects.push(Effect {
                                    pos: from,
                                    to: aim,
                                    normal: Vec3::Y,
                                    kind: 1,
                                    t: 0.0,
                                    life: 0.07,
                                });
                                if hit {
                                    player.hp -= macroquad::rand::gen_range(3.0, 9.0);
                                    player.hurt_flash = 0.8;
                                    player.last_hit_by = b.name.clone();
                                    if let Some(s) = &snd {
                                        if let Some(h) = &s.hit {
                                            play_sound(
                                                h,
                                                PlaySoundParams {
                                                    looped: false,
                                                    volume: 0.7,
                                                },
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // ---------- projectiles ----------
                if !paused {
                    for p in projectiles.iter_mut() {
                        p.vel.y -= 18.0 * dt;
                        p.pos += p.vel * dt;
                        p.fuse -= dt;
                        for c in sc.colliders.iter() {
                            if c.trig {
                                continue;
                            }
                            if let Some((corr, _)) = c.push_sphere(p.pos, 0.12) {
                                p.pos += corr;
                                let n = corr.normalize_or_zero();
                                p.vel = (p.vel - n * 2.0 * p.vel.dot(n)) * 0.45;
                            }
                        }
                    }
                    let mut done = Vec::new();
                    for (i, p) in projectiles.iter().enumerate() {
                        if p.fuse <= 0.0 {
                            done.push(i);
                        }
                    }
                    for i in done.into_iter().rev() {
                        let p = projectiles.remove(i);
                        explosion(
                            p.pos,
                            7.0,
                            85.0,
                            "You",
                            &mut effects,
                            &mut bots,
                            &mut player,
                            snd.as_ref(),
                            &mut killfeed,
                            &mut player_kills,
                        );
                    }
                }

                // ---------- pickups ----------
                if !paused {
                    for p in pickups.iter_mut() {
                        if !p.active {
                            p.respawn -= dt;
                            if p.respawn <= 0.0 {
                                p.active = true;
                            }
                            continue;
                        }
                        let d = (player.pos + Vec3::Y * 0.9 - p.pos).length();
                        if d < 1.6 {
                            if p.kind == 0 {
                                if player.hp < 100.0 && player.dead_t <= 0.0 {
                                    player.hp = (player.hp + 30.0).min(100.0);
                                    p.active = false;
                                    p.respawn = 30.0;
                                    if let Some(s) = &snd {
                                        if let Some(pk) = &s.pickup {
                                            play_sound(
                                                pk,
                                                PlaySoundParams {
                                                    looped: false,
                                                    volume: 0.8,
                                                },
                                            );
                                        }
                                    }
                                }
                            } else {
                                for (i, w) in weapons.iter().enumerate() {
                                    ammos[i] = (ammos[i]
                                        + (w.stats.max_ammo as f32 * 0.4) as i32)
                                        .min(w.stats.max_ammo);
                                }
                                grenade_count = (grenade_count + 1).min(3);
                                p.active = false;
                                p.respawn = 30.0;
                                if let Some(s) = &snd {
                                    if let Some(pk) = &s.pickup {
                                        play_sound(
                                            pk,
                                            PlaySoundParams {
                                                looped: false,
                                                volume: 0.8,
                                            },
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
                for kf in killfeed.iter_mut() {
                    kf.t += dt;
                }
                killfeed.retain(|k| k.t < 5.0);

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
                let touch_shoot = tc.fire && !wmenu_open && !paused && player.dead_t <= 0.0;
                if reloading <= 0.0
                    && ((grabbed && !wmenu_open && !just_grabbed
                        && is_mouse_button_down(MouseButton::Left))
                        || touch_shoot)
                    && player.dead_t <= 0.0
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
                        let mut best_bot: Option<(f32, usize)> = None;
                        for (i, b) in bots.iter().enumerate() {
                            if !b.alive {
                                continue;
                            }
                            for (off, r) in [(0.35f32, 0.36f32), ((h * 0.55).min(1.1), 0.42f32)] {
                                let c = b.pos + Vec3::Y * off;
                                if let Some(t) = ray_sphere(cam.pos, dir, c, r) {
                                    if t < range
                                        && best_bot.map_or(true, |(bt, _)| t < bt)
                                        && best.map_or(true, |(bt, _, _)| t < bt)
                                    {
                                        best_bot = Some((t, i));
                                    }
                                }
                            }
                        }
                        if w.id == "grenadegun" {
                            projectiles.push(Projectile {
                                pos: cam.pos + dir * 0.6,
                                vel: dir * 14.0 + Vec3::Y * 3.0,
                                fuse: 3.0,
                            });
                        } else if let Some((t, i)) = best_bot {
                            let hit = cam.pos + dir * t;
                            let b = &mut bots[i];
                            b.hp -= w.stats.damage;
                            effects.push(Effect {
                                pos: hit,
                                normal: Vec3::Y,
                                kind: 2,
                                to: Vec3::ZERO,
                                t: 0.0,
                                life: 1.2,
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
                            if let Some(s) = &snd {
                                if let Some(hs) = &s.hit {
                                    play_sound(
                                        hs,
                                        PlaySoundParams {
                                            looped: false,
                                            volume: 0.7,
                                        },
                                    );
                                }
                            }
                            if b.hp <= 0.0 {
                                b.alive = false;
                                b.deaths += 1;
                                b.respawn = 4.0;
                                player_kills += 1;
                                killfeed.push(KillFeed {
                                    from: "You".to_string(),
                                    to: b.name.clone(),
                                    t: 0.0,
                                });
                                if let Some(s) = &snd {
                                    if let Some(sc) = &s.scream {
                                        play_sound(
                                            sc,
                                            PlaySoundParams {
                                                looped: false,
                                                volume: 0.8,
                                            },
                                        );
                                    }
                                }
                            }
                        } else if let Some((t, n, hit)) = best {
                            if w.id == "rocketlauncher" || w.id == "grenadegun" {
                                explosion(
                                    hit,
                                    6.0,
                                    100.0,
                                    "You",
                                    &mut effects,
                                    &mut bots,
                                    &mut player,
                                    snd.as_ref(),
                                    &mut killfeed,
                                    &mut player_kills,
                                );
                            }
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
                // bots (always visible)
                for b in bots.iter() {
                    if !b.alive {
                        continue;
                    }
                    let base =
                        Mat4::from_translation(b.pos) * Mat4::from_rotation_y(b.yaw);
                    draw_chicken(
                        ctx, &gfx, &mut u, base, rg, &rig_gpu, &weapons, b.widx, &weap_gpu,
                        gfx.white, &textures, true,
                    );
                }
                // pickups + projectiles (extra meshes, world-baked -> recentered)
                for p in pickups.iter() {
                    if !p.active {
                        continue;
                    }
                    let key = if p.kind == 0 { "heart" } else { "ammo" };
                    if let Some((vb, ib, n, c)) = extra_gpu.get(key) {
                        u.model = Mat4::from_translation(
                            p.pos + Vec3::Y * 0.15 * (time * 2.5).sin(),
                        ) * Mat4::from_rotation_y(time * 2.0)
                            * Mat4::from_translation(-*c);
                        Gfx::draw(ctx, gfx.pipe_opaque, gfx.white, *vb, *ib, *n, &u);
                    }
                }
                for p in projectiles.iter() {
                    if let Some((vb, ib, n, c)) = extra_gpu.get("egg") {
                        u.model = Mat4::from_translation(p.pos)
                            * Mat4::from_rotation_y(time * 6.0)
                            * Mat4::from_translation(-*c);
                        Gfx::draw(ctx, gfx.pipe_opaque, gfx.white, *vb, *ib, *n, &u);
                    }
                }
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
                            3 => {
                                let s = 1.2 + 5.5 * (e.t / e.life);
                                quad_verts(
                                    e.pos,
                                    cam_r * s,
                                    cam_u * s,
                                    Vec4::new(1.0, 0.55, 0.15, 0.8 * a),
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

                // killfeed (top right)
                for (i, kf) in killfeed.iter().enumerate() {
                    let a = (1.0 - kf.t / 5.0).max(0.0).min(0.95);
                    let cc = if kf.from == "You" {
                        Color::new(1.0, 0.85, 0.4, a)
                    } else {
                        Color::new(1.0, 0.5, 0.45, a)
                    };
                    draw_text(
                        &format!("{}  x  {}", kf.from, kf.to),
                        sw - 330.0,
                        40.0 + 26.0 * i as f32,
                        26.0,
                        cc,
                    );
                }
                // score (top left)
                draw_text(
                    &format!("Frags {}   Deaths {}", player_kills, player_deaths),
                    20.0,
                    34.0,
                    30.0,
                    Color::new(1.0, 0.95, 0.85, 0.9),
                );
                // grenades count
                draw_text(
                    &format!("G x{}", grenade_count),
                    20.0,
                    sh - 120.0,
                    30.0,
                    Color::new(1.0, 0.9, 0.6, 0.9),
                );

                // touch HUD (mobile layout like the original)
                if tc.seen {
                    // joystick base + knob (TouchpadSprite from the game)
                    let jc = if let Some(_) = tc.move_id {
                        tc.move_anchor
                    } else {
                        vec2(sw * 0.16, sh * 0.72)
                    };
                    if let Some(tp) = ui_tex.get("TouchpadSprite") {
                        draw_icon(tp, jc.x, jc.y, 168.0, 168.0);
                    } else {
                        draw_circle(jc.x, jc.y, 84.0, Color::new(1.0, 1.0, 1.0, 0.18));
                        draw_circle_lines(jc.x, jc.y, 84.0, 3.0, Color::new(1.0, 1.0, 1.0, 0.5));
                    }
                    let knob = jc + tc.move_vec * 60.0;
                    if let Some(c1) = ui_tex.get("circle-1") {
                        draw_icon(c1, knob.x, knob.y, 76.0, 76.0);
                    } else {
                        draw_circle(knob.x, knob.y, 36.0, Color::new(1.0, 1.0, 1.0, 0.55));
                    }
                    // fire button (ShootIcon2 from the game)
                    let fc = Color::new(1.0, 1.0, 1.0, if tc.fire { 1.0 } else { 0.85 });
                    draw_rectangle(fire_r.x, fire_r.y, fire_r.w, fire_r.h,
                        Color::new(0.1, 0.1, 0.12, 0.5));
                    if let Some(si) = ui_tex.get("ShootIcon2") {
                        draw_icon_ex(si, fire_r.center(), 108.0, 108.0, fc);
                    }
                    draw_rectangle_lines(fire_r.x, fire_r.y, fire_r.w, fire_r.h, 2.0,
                        Color::new(1.0, 1.0, 1.0, 0.35));
                    // jump button
                    draw_rectangle(jump_r.x, jump_r.y, jump_r.w, jump_r.h,
                        Color::new(0.1, 0.1, 0.12, 0.5));
                    if let Some(bs) = ui_tex.get("ButtonSpacebarSprite") {
                        draw_icon(bs, jump_r.center().x, jump_r.center().y, 80.0, 80.0);
                    }
                    draw_text("JUMP", jump_r.x + 14.0, jump_r.y + 24.0, 24.0,
                        Color::new(1.0, 1.0, 1.0, 0.8));
                    // grenade button (egg from the game)
                    draw_rectangle(nade_r.x, nade_r.y, nade_r.w, nade_r.h,
                        Color::new(0.1, 0.1, 0.12, 0.5));
                    if let Some(eg) = ui_tex.get("chicken_egg.png") {
                        draw_icon(eg, nade_r.center().x, nade_r.center().y, 76.0, 76.0);
                    }
                    draw_text(&format!("x{}", grenade_count), nade_r.x + 30.0, nade_r.y + 24.0, 24.0,
                        Color::new(1.0, 1.0, 1.0, 0.8));
                    // weapon button (current weapon icon)
                    draw_rectangle(wep_r.x, wep_r.y, wep_r.w, wep_r.h,
                        Color::new(0.1, 0.1, 0.12, 0.5));
                    if let Some(icon) = wmeta_cur.0.and_then(|n| ui_tex.get(n)) {
                        draw_icon(icon, wep_r.center().x, wep_r.center().y, 96.0, 96.0);
                    }
                    draw_rectangle_lines(wep_r.x, wep_r.y, wep_r.w, wep_r.h, 2.0,
                        Color::new(1.0, 0.85, 0.3, 0.6));
                    // pause button (settings icon)
                    if let Some(st) = ui_tex.get("settings_icon") {
                        draw_icon(st, pause_r.center().x, pause_r.center().y, 56.0, 56.0);
                    }
                }

                // pause panel
                if paused {
                    draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.0, 0.0, 0.02, 0.65));
                    let mx = sw / 2.0;
                    draw_text("PAUSED", mx - 100.0, sh / 2.0 - 160.0, 64.0, YELLOW);
                    if button(mx - 170.0, sh / 2.0 - 100.0, 340.0, 60.0, "RESUME") {
                        paused = false;
                        grabbed = true;
                        set_cursor_grab(true);
                        show_mouse(false);
                    }
                    if button(mx - 170.0, sh / 2.0 - 20.0, 340.0, 60.0, "WEAPONS") {
                        paused = false;
                        wmenu_open = true;
                    }
                    // scoreboard (bots + you, sorted by frags)
                    {
                        let mut rows: Vec<(String, i32, i32)> = bots
                            .iter()
                            .map(|b| (b.name.clone(), b.kills, b.deaths))
                            .collect();
                        rows.push(("You".to_string(), player_kills, player_deaths));
                        rows.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)));
                        let tx = mx + 220.0;
                        draw_text("SCORE", tx, sh / 2.0 - 140.0, 34.0, YELLOW);
                        for (i, (n, k, d)) in rows.iter().enumerate() {
                            let yy = sh / 2.0 - 100.0 + 30.0 * i as f32;
                            let col = if n == "You" {
                                Color::new(1.0, 0.85, 0.4, 1.0)
                            } else {
                                Color::new(1.0, 1.0, 1.0, 0.85)
                            };
                            draw_text(
                                &format!("{}. {}   {} / {}", i + 1, n, k, d),
                                tx,
                                yy,
                                30.0,
                                col,
                            );
                        }
                    }
                    if button(mx - 170.0, sh / 2.0 + 60.0, 340.0, 60.0, "MAIN MENU") {
                        paused = false;
                        grabbed = false;
                        set_cursor_grab(false);
                        show_mouse(true);
                        mode = Mode::Menu(MenuTab::Main);
                    }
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
        let mut touched = false;
        for tch in macroquad::input::touches() {
            let p = tch.position;
            if matches!(
                tch.phase,
                macroquad::input::TouchPhase::Started | macroquad::input::TouchPhase::Ended
            ) && p.x >= cx
                && p.x <= cx + cell_w
                && p.y >= cy
                && p.y <= cy + cell_h
            {
                touched = true;
            }
        }
        if (hov && is_mouse_button_released(MouseButton::Left)) || touched {
            select(i);
        }
    }
    let _ = rows;
}

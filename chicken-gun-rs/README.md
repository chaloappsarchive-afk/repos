# Chicken Gun RS — OpenCG ported to Rust

Playable Rust FPS demo built from the open-source Chicken Gun (OpenCG) Unity dump
that lives in this repository (root `Assets/`).

* Renderer: **macroquad/miniquad** (vendored in `../vendor`, patched for offline build)
* Geometry: **CGM1** binary mesh format produced by `tools/extract_assets.py`
* Textures: **QOI** (custom 32-bit BE header, decoded in `src/qoi.rs`)
* Scene: SmallTown — 520 static-batch buckets merged into 6 material groups, 1407 OBB colliders
* Player: Rudy chicken rig (15 parts) + 20 weapons with real damage/ammo/sound data

## Run in browser (recommended — has sound)

```bash
cd chicken-gun-rs
python3 -m http.server 8000 --bind 0.0.0.0
# open http://localhost:8000/
```

Serves `index.html` + `game.wasm` (built for wasm32-unknown-unknown).
Click the canvas to lock the mouse.

## Controls

| key | action |
|---|---|
| WASD | move |
| mouse | look |
| LMB | shoot (auto for loop-fire weapons) |
| R | reload |
| 1–0 / wheel | weapon select |
| V | third-person (shows the chicken model) |
| Esc | release mouse |

## Native build

```bash
export PATH=~/rust/bin:$PATH   # rust toolchain (sandbox)
cd chicken-gun-rs
cargo build --offline --release
```

Native build has no audio (no ALSA in this environment); the web build
routes `quad-snd`'s web backend for `.ogg/.wav` playback.

## Windows .exe

Prebuilt: `ChickenGunRS-Windows.zip` — unzip, run `run.bat`. Includes the
exe, all assets and sound (WASAPI). Built by cross-compiling from Linux:

```bash
export PATH=~/rust/bin:$PATH
# rust-std + rust-mingw for x86_64-pc-windows-gnu installed into ~/rust/lib/rustlib/
cargo build --offline --release --target x86_64-pc-windows-gnu --bin chicken-gun-rs
# linker: rust-lld (symlink ~/rust/bin/ld.lld) via .cargo/config.toml
#   [target.x86_64-pc-windows-gnu]
#   linker = "<path>/ld.lld"
#   rustflags = ["-C", "linker-flavor=ld.lld", "-C", "link-self-contained=yes"]
```

Repackage the zip: copy `target/x86_64-pc-windows-gnu/release/chicken-gun-rs.exe`
+ `assets/` + `run.bat`.

## Asset pipeline

```bash
# source dump = repository root (Assets/...) — a Unity AssetRipper dump of OpenCG
cd chicken-gun-rs
python3 tools/extract_assets.py .. assets SmallTown   # ~7 s
```

Outputs into `assets/`:
* `models/scene_XX.cgm` — 520 world-baked static buckets (CGM1: 36-byte verts)
* `models/parts/*.cgm` — rig + weapon part meshes (world-baked relative to rig root)
* `textures/*.qoi` — RGBA8 textures
* `sounds/*.ogg|wav` — weapon/UI/gameplay sounds
* `scene/SmallTown.json` — buckets, materials, 1407 OBB colliders, fog
* `chicken.json` — 15-part rig + 20 weapons (damage, ammo, muzzle, sounds)

Headless sanity check: `cargo run --offline --bin assettest` (decoders,
collider math, spawn probe).

## Web server note

`index.html` expects `game.wasm` + `macroquad.js` in the same directory.
Rebuild wasm with:

```bash
export PATH=~/rust/bin:$PATH
cargo build --offline --release --target wasm32-unknown-unknown --bin chicken-gun-rs
cp target/wasm32-unknown-unknown/release/chicken-gun-rs.wasm game.wasm
```

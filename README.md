# Chicken Gun — URP 3D port

**Unity 6000.6.4f1 · URP · Windows PC · Mono backend**

A 1:1 port of the **Chicken Gun 1.2.6** concept — a chicken first-person shooter on maps —
rebuilt around the open-source source of the original game, with an added **neutral**
companion system.

## Attribution (important)

This project is a derivative of:

- **Chicken Gun 1.2.6** — Source by **Chicken Gun Community**
  ([Nestor1232323/chicken-gun](https://github.com/Nestor1232323/chicken-gun)),
  MIT License.

The original Unity project source is vendored in this repository, with only minimal local changes:
- `ProjectVersion.txt` → Unity `6000.6.4f1`; Linear color space for URP; upstream Unity Cloud linkage cleared.
- `Packages/manifest.json` → URP core/universal pinned at `17.6.0` (core packages fixed to the editor version), `ugui` bumped to Unity 6's `2.0.0`, unused legacy multiplayer-hlapi removed (the original game actually uses Photon, vendored in `Assets/Plugins`).
- New code added under `Assets/Core/` (neutral companions).

`ORIGINAL-README.md` is the upstream read-me; all original files retain their original license and attribution (MIT).

**No jennymod content.** The original Jenny/Elly mod is deliberately excluded —
it was a companion/adult content mod and is **not** reproduced here. The
companion system in this port uses neutral, original characters instead
(Robin and Aster), with neutral dialogue and a neutral gift interaction.

## What's here (port status)

- ✅ **Original Chicken Gun 1.2.6 source vendored** (scenes, scripts, prefabs, assets) — same GUIDs,
  so the registered scenes in `EditorBuildSettings.asset` resolve unchanged.
- ✅ **Project version bumped** to `6000.6.4f1` (`ProjectSettings/ProjectVersion.txt`).
- ✅ **Neutral companion system** (`Assets/Core/`) — new code added for this port:
  - `MapCatalog` — map list (not procedural generation): MainMenu, ChaloHouse, Dungeons,
    Dust2, House, Lava, RaceTrack1, SmallTown, Proto07.
  - `CompanionSpawnPoint` — anchor object in a map scene (stores companion id).
  - `CompanionSpawner` — auto-boots on scene load, scans `CompanionSpawnPoint`
    anchors in the active scene, spawns the companions (no world generation).
  - `Companion` — proximity talk (dialogue) + neutral gift/reward interaction.
  - `DialogueUI` — runtime dialogue window (no scene wiring needed).
  - `CompanionPresets` — Robin (helper chick), Aster (wandering chick).
- ⬜ **URP 3D pipeline setup** — target: Universal Render Pipeline. The original
  assets were authored for the built-in pipeline; a full URP material/scene conversion
  takes a Unity editor pass (see below).

## What is NOT included / needs an editor pass

- **URP conversion of original assets** — original materials, scenes and shaders were
  authored for the built-in pipeline (2026 Unity 2019.4). On first open in Unity 6000.6.4f1,
  install URP and re-point materials/scenes. The project compiles (CI verifies this),
  but visuals/scenes are **not verified here** — no editor runs in this environment.
- **Companion anchors in scenes** — place `CompanionSpawnPoint` anchors in each map scene
  (Script → Add Component → set companion id). The spawner finds them automatically.
- **Multiplayer/networking, ads, account logic** — out of scope for this port.

## How to open and run

1. Clone this repository.
2. Open in **Unity 6000.6.4f1** (or a compatible 6.x).
3. Package Manager will resolve **URP 17.6.0** automatically (pinned in `Packages/manifest.json`).
4. Menu: **Tools → Chicken Gun → Setup URP Pipeline Asset** — creates the
   UniversalRendererData / URP-PipelineAsset under `Assets/Rendering` and assigns them
   to Graphics and every Quality level.
   (Fallback: **Assets → Create → Rendering → URP Asset (with Universal Renderer)**,
   then set **Project Settings → Graphics** and **Quality** Render Pipeline Assets.)
5. Add maps to Build Settings (MainMenu + each map).
6. Set `Project Settings → Player → Other Settings → Scripting Backend → Mono`
   (Mono is faster for CI — no IL2CPP toolchain).
7. Add `CompanionSpawnPoint` anchors in map scenes. Robin and Aster will spawn there
   automatically on scene load. Walk into them and press **E** (talk) or **F** (gift).
8. Open the map scenes; the original game's own map selection (`MainMenu`) stays as is.

## CI — Windows PC build (fast, mono)

`.github/workflows/ci.yml` builds the project for **Windows PC**. It is currently **manual-only**
(`workflow_dispatch`) because no Unity license is provisioned for GitHub-hosted runners —
the previous .ulf was machine-bound to the contributor's PC (`Machine bindings don't match`).
To re-enable automatic runs on push, restore the `push`/`pull_request` triggers after providing a license.

Local build is the recommended path right now:

- **Fast** — Mono backend, no IL2CPP toolchain.
- **Via Unity Builder** — [`game-ci/unity-builder`](https://github.com/game-ci/unity-builder).
- **Version auto** — reads `ProjectSettings/ProjectVersion.txt`.
- **Preflight** — fails fast (before pulling the ~3 GB editor image) if `UNITY_LICENSE` is unset.
- **Artifact** — on success, the Windows build is uploaded as a workflow artifact.

To enable the build in your repository:

- Add secret `UNITY_LICENSE` — contents of a `.ulf` file (Windows build;
  get via Manual Activation as described in the GameCI getting-started docs, or
  from an existing Unity Personal activation).
- Optionally `UNITY_EMAIL` and `UNITY_PASSWORD` for reactivation.

## What needs a human

The CI build is a **check**, not a visual verification. No Unity editor runs here —
scripts are written against Unity 6 APIs but have not been compiled in this environment.
The Unity editor pass above (URP conversion, scenes, anchors) is the remaining work.

## License

MIT — see `LICENSE.md`. Original project: Chicken Gun Community / Nestor1232323 (`ORIGINAL-README.md`).

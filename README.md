# Vice Meridian

**R1.17 · Windows x64 · Local source snapshot**

Vice Meridian is a personal fork of VODKA 0.9.2. It pairs a Rust renderer and runtime with a Tauri launcher. This repository starts with a single snapshot of the tested branch. Earlier development history is outside this export.

## What changed in R1.17

- Adaptive VRAM headroom for optional resource promotion in the classic renderer.
- FSR warm-up on supported AMD and Intel configurations.
- Ray reconstruction handling for infinite values and extra device removal diagnostics.

The city drive still showed sustained slowdowns under heavy draw loads. This revision carries no guaranteed FPS gain.

**Hurricane mission warning** — Turn off Dynamic Weather Fix under Settings → Game → Fixes before starting that mission and restart the game. Re-enable it afterwards. Rain Fix is separate.

## Repository guide

| Path | Purpose |
| --- | --- |
| [ViceMeridian/crates](ViceMeridian/crates) | Shared Rust libraries and renderer |
| [ViceMeridian/apps](ViceMeridian/apps) | Runtime entry points |
| [ViceMeridian/launcher](ViceMeridian/launcher) | Launcher UI, compiled frontend and Tauri backend |
| [Meridian-Performance.ini](Meridian-Performance.ini) | R1.17 tuning defaults |
| [BUILD.md](BUILD.md) | Offline build requirements and verification |
| [PROVENANCE.md](PROVENANCE.md) | Source history, packaging changes and exclusions |

Use a separate working directory for tests. Keep personal profiles, optional downloads and game data outside Git. The root instructions cover this snapshot. Documentation inside the Rust workspace includes historical upstream instructions.

The workspace declares GPL-3.0-or-later. See [LICENSE](LICENSE) and the [component notices](licenses).

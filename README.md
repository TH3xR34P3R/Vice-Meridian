# Vice Meridian

**R1.58 Sunset · Windows x64 (x86-64-v3) · VODKA 0.9.2 lineage · Classic D3D12 renderer**

Vice Meridian is a personal Windows fork built around long gameplay sessions and high-speed driving into Vice City. The main goals are consistent frame delivery, timely road texture loading and compatibility with existing saves, ReShade and frame generation.

> [!CAUTION]
> **Beware of a fake download sites.** Download the builds only from the [Releases page of this repository]([https://github.com/isaac-btw/AmericasLauncher/releases](https://github.com/TH3xR34P3R/Vice-Meridian/releases)). Compare the SHA-256 of the zip you downloaded to the builds here.

[Screenshots](#screenshots) · [Release history](#release-history) · [Upstream credits](#upstream-credits) · [R1.58 settings](#r158-settings) · [Performance testing](#performance-testing) · [Build instructions](BUILD.md)

> [!WARNING]
> **Hurricane mission** — Before starting this mission, turn off **Settings → Game → Fixes → Dynamic Weather Fix** and restart the game. Leaving it enabled can block progression. You can turn it back on afterwards. Rain Fix is independent and can stay on.

Select the untouched **Natural Realism - Quality MFG** preset to apply GPU-specific settings. On Radeon and Intel GPUs, Auto upscaling uses FSR when available and falls back to the game upscaler otherwise. The preset requests FSR 2× frame generation and disables Ray Reconstruction, Reflex and the MFG Unlocker. Install AMD FidelityFX under **System → Runtimes** for FSR. NVIDIA and unidentified GPUs retain the existing preset. Active profiles, edited presets, display selection and graphics quality settings are preserved during the update.

## R1.58 downloads

> [!IMPORTANT]
> This project is intended **only for games you legally own**, unpacked on your own PC. 
Vice Meridian does **not** and will **never** include, download, or distribute games, keys, or console SDK files.

**Sunset** is the default for fresh installations and the F9 and F10 overlays. Existing themes and custom colours are preserved. To switch an existing installation, open **Settings → Launcher → Theme**, choose **Sunset** and restart the game.

[Full ZIP](https://github.com/TH3xR34P3R/Vice-Meridian/releases/download/R1.58/Vice-Meridian-R1.58-full.zip) · [Update ZIP](https://github.com/TH3xR34P3R/Vice-Meridian/releases/download/R1.58/Vice-Meridian-R1.58-update.zip) · [Source and SHA-256 checksums](https://github.com/TH3xR34P3R/Vice-Meridian/releases/tag/R1.58)

**New in R1.58** · Press **Shift+F9** to hide or show shader preparation progress and its ETA. **F9** still cycles performance views. You can also change **F10 → Display → Overlays → Shader progress bar**. Hiding the bar leaves preparation running.

### Changes since R1.48

- **City driving.** The renderer adjusts worker scheduling using base frame times and GPU activity. Independent texture uploads can proceed while another address is waiting. Confirmed requests get priority over speculative texture creation.
- **Slowdown recovery.** After slow frames, the script clock spreads small corrections across subsequent frames. It limits catch-up without increasing the simulation cap or lowering traffic, pedestrian density, or graphics quality.
- **Rendering and compatibility.** This release includes RDNA3 cable rendering changes and targeted fixes for wheel contact, missing parts, road junctions and shop lighting. The AMD and Intel issue trials remain disabled by default.
- **Shader preparation.** The initial ETA uses completed pipelines. A tilde indicates an early estimate. The launcher and F10 share the visibility setting.
- **Diagnostics.** Route tracing distinguishes storage reads, decompression, pending GPU readbacks, and pipeline queue and creation times. These measurements help investigate stalls. Road texture delays, slowdowns and uneven video playback can still occur.

Windows **Properties → Details** shows **File version 1.58.0.0** and **Product version 1.58.0** for both executables. The launcher description is **Vice Meridian** and the core description is **Vice Meridian Core**.

After installing, open **System → Health** and look for **Build · R1.58**. The launcher checks the selected core against its embedded SHA-256. If the badge says **Previous** or **Unknown**, check **System → Runtimes → Core folder** and restore both executables from the same ZIP.

## Optional neural rendering

Follow the [ReShade and RenoDX installation guide](RESHADE.md) for the required DLSS-Nexus files, folder layout, MFG shared runtime warning and repair steps.

## Screenshots

[![R1.58 launcher settings, saves, mods, system tools and in-game overlays](docs/screenshots/vice-meridian-r158-sunset.jpg)](docs/screenshots/vice-meridian-r158-sunset.jpg)

Open the image at full size to read each panel. The gallery includes the launcher, the expanded F9 view and all eight F10 tabs. The overlay previews use sample data. They are not gameplay benchmarks.

## Using this build

- **First installation** — Download [R1.58 Full](https://github.com/TH3xR34P3R/Vice-Meridian/releases/download/R1.58/Vice-Meridian-R1.58-full.zip) and extract the entire ZIP into an empty folder. Keep `shader-replace` beside `ViceMeridianCore.exe`. Select your game folder, then install or verify Agility and SDL3 under **System → Runtimes**.
- **Updating an existing installation** — Close the game and launcher, back up your folder and any customised `Meridian-Performance.ini`, then extract [R1.58 Update](https://github.com/TH3xR34P3R/Vice-Meridian/releases/download/R1.58/Vice-Meridian-R1.58-update.zip) over it. Replace both executables together. Full and Update include the matching shader pack. Back up custom shaders before extraction. If you have an incompatible pack, move the old folder aside first. Clear any stale shader folder override under **Settings → Advanced → Overrides** to use the included pack. Check the core verification badge before playing.
- **Building from Git** — Start with [BUILD.md](BUILD.md). This is a filtered source snapshot. The offline toolchain, VIrage build archive, runtime DLLs and game files must be supplied separately. For a local build, use the shader pack from the matching compiled ZIP. The update ZIP alone cannot provision a fresh installation.
- **Managing updates** — The launcher and core use manual ZIP updates. Optional components have separate installation and repair controls.
- **Save migration** — The launcher can import older save trees, including compatible VODKA saves. The [importer](ViceMeridian/launcher/src-tauri/src/save_import.rs) stages the incoming tree on the destination volume and rolls back if the final rename fails. Keep a separate backup.

## Release history

The first Git commit here captures the R1.17 source. This history reconstructs the work from the R1 fork report, local release notes, test presets and surviving source comments. Some upstream work arrived through VODKA before the fork. A trial listed below describes what was tested at that point. The current preset determines which options ship enabled.

| Revision | Changes and decisions |
| --- | --- |
| **VODKA 0.9.2 → R1** | Retained the graphics translation path, shader preparation, streaming, saves and hardware ray tracing. Established the Vice Meridian launcher and overlay identity, local build verification, portable ZIP workflow and offline benchmark integration. Early work focused on repeated frame-generation hitches and road textures falling behind at speed. |
| **R1.1** | Limited eligible optional depth-tested geometry waits to 1 ms per request within a shared 2 ms frame budget. Kept critical work and startup paths intact. Reduced preload concurrency under pressure, left 384 MiB extra room for optional copy promotion during recovery and reclaimed idle copy heaps sooner under low RAM. |
| **R1.2** | Moved streaming yield, idle Super Resolution release and alias sharing into the Windows launcher. Added trials for vertex bindings, reusing streaming chunk lists, indexing ray tracing batches and logging 16-frame samples. |
| **R1.3** | Promoted the binding, chunk and ray tracing changes to launch defaults. Added adaptive DLSS frame-generation history timing with resets for major discontinuities. Left the multiplier user-selectable. |
| **R1.4** | Tested compact vertex layout preparation, reuse of pending residency fences and retaining a slow cadence estimate through an isolated stall while resetting image history. All three now appear in the launcher defaults. |
| **R1.5** | Revised streaming budget growth, idle resource cleanup and pipeline warm-up. The optional NVIDIA profile action requested 3 GiB of shader address space. Applying that shared driver profile was a separate user action. |
| **R1.6** | Introduced the performance INI. Added parallel barrier preparation, range packing, joined submissions, queue coalescing, descriptor and mirror batching, incremental lookups, bounded table spinning and adaptive streaming. Kept shorter optional waits and extra VRAM reserve configurable. |
| **R1.7** | Tested reuse of validated bindings, parallel resolution of distinct descriptor slots, and scanning eligible copy lists before taking the submission lock. Added batched frame intervals and submission timing. |
| **R1.7.1** | Checked padded and sparse constants and the live memory base before binding reuse. Tested dynamic work distribution and added timings for selection, joining, publication and refresh. R1.17 keeps the fixed split and disables the fast binding shortcut. |
| **R1.8** | Compared control, incremental index, overlapping descriptor work, read-only resource replay, direct upload and combined configurations. Retained the combined path with queued copies as fallback. Expanded F9 with base timing, waits, draws, transfers and reuse counters. |
| **R1.9 / R1.9b** | Grouped compatible indirect and mesh work, cached spans, shared snapshots, deferred eligible barriers, retried slots, adapted worker use and reserved room for Ray Reconstruction. The follow-up added the title graphics heap residency request. |
| **R1.10** | Added adaptive geometry heap sizing, worker budgets based on available processors, streaming pool accounting fixes, more texture records, safer slot allocation and cleanup of invalid upscaler inputs. |
| **R1.11 / UW** | Began consuming descriptor chunks in order before every worker finished. Disabled the fast binding shortcut in the preset. Added adaptive Player and loading artwork, local core checks and runtime repair work for ReShade and MFG. |
| **R1.12** | Delivered ordered results earlier, lowered the work distribution threshold on systems with at least 12 logical processors and reduced reindexing when views move within the same buffer. |
| **R1.13** | Let the recording thread help finish pending descriptor work. Tested limiting NVIDIA shader workers to four logical processors and requesting periodic driver measurement commits with DLSS FG. The worker limit is now off. Added the prominent weather warning. |
| **R1.14 → R1.14e** | Tested wider submission and mesh batches. Prioritised required textures while letting background requests progress, freed idle read buffers more cheaply, reused pipeline decisions and published large descriptor passes earlier. Retained normal upload ordering and standard batch limits. Added route workload counters. |
| **R1.15** | Added queue activity estimates for general mission drives. Switched emphasis from one repeatable highway route to longer sessions with changing traffic and workloads. |
| **R1.16** | Added reuse when indexed indirect work returns to a compatible source and guarded frame-generation history recovery in slower city scenes. Separated runtime prerequisites from the filtered update and source packages. |
| **R1.17** | Added adaptive memory headroom, AMD/Intel FSR presenter warm-up, a positive-infinity clamp for raw reflections and cached memory context in device-loss reports. Retained the R1.16 pacing and quality configuration. |
| **R1.18–R1.19** | Added pipeline cache recovery and separate diagnostics for driver and adapter mismatches. Transient memory or device errors retain cache entries for retry. Introduced switches for upload buffer reuse, texture heap scan pacing, pipeline prefetch, Reflex pacing and command recording limits. |
| **R1.20** | Enabled those five switches. Reflex uses the confirmed generation multiplier. Automatic recording is capped at six workers on systems with up to 16 logical processors. Added a bounded history of descriptor changes and parallel table fingerprinting to reduce repeated CPU work. |
| **R1.21** | Improved descriptor lookup for strided keys and batched large ordered passes. Reused retired upload slabs, kept texture conversion scratch buffers longer when VRAM allows and made stall diagnostics sample consistent wait states. |
| **R1.22** | Corrected the Ultra GI mirror atlas on supported builds while keeping 8-pixel probe spacing. Unknown and truncated tables are left alone. |
| **R1.23** | Added background preparation of empty GPU buffers. The drawing thread still validates the resource and performs the first upload. Preparation pauses under memory pressure and falls back to normal allocation on a miss. |
| **R1.24** | Paced texture upgrades, coalesced changed 4 KiB ranges, reused frame generation inputs across picture sizes and adjusted read-buffer retention to available memory. Health now shows the selected core build. Runtimes puts the core folder first. Fixed stale verification and diagnostics labels. |
| **R1.25** | Added priority recovery for returning textures and a time budget for background texture relocation. Verified secondary mip bias handling. Added opt-in AMD lighting and Intel compiler trials for issue reports. |
| **R1.26–R1.29** | Improved texture streaming and added per-stream timing diagnostics for in-game movies. |
| **R1.30–R1.34** | Added shader cleanup and preparation estimates, moved neural rendering controls to ReShade and RenoDX, and introduced background video decoding. |
| **R1.35–R1.38** | Added script timing repairs, deferred pipeline preparation, extended hardware reporting and a bundled Natural Realism - Quality MFG profile that follows the display resolution by default. |
| **R1.39–R1.47** | Improved frame handoff and thread priority restoration. Overlapping 30 FPS clips can prepare frames sooner and avoid automatic catch-up seeks during their first 30 frames. Some in-world TV clips may still pause. |
| **R1.48** | Limited queue scans once every idle recorder has work, removed redundant resource queries during upload retirement and added gradual trimming of unused ray-tracing buffers near the VRAM reserve. |
| **R1.49** | Reduced repeated descriptor work and added a cooldown for unused speculative buffer allocations. Improved reporting of long frames. |
| **R1.50** | Added RDNA3 cable fixes and game-version checks for wheel contact, object, junction and lighting corrections. |
| **R1.51** | Prioritised lighting jobs whose results are needed by other work in the same batch. |
| **R1.52** | Revised recording worker limits, cache budgets and video worker placement options. Added Streamline wait diagnostics. |
| **R1.53–R1.54** | Adjusted scheduling for CPU-limited frames, bounded script recovery, and refined the initial pipeline ETA and handling of unknown memory budgets. |
| **R1.55** | Preserved upload order per address while allowing unrelated uploads to proceed. Added protection for delayed storage requests and a live shader progress setting. |
| **R1.56** | Adjusted translation retries, descriptor reader locks, mesh dispatch batching and script recovery. Added slow-read correlation for texture lookups. |
| **R1.57** | Reserved room for confirmed textures, reused blocks decoded by other workers and tracked readbacks through CPU copy completion. |
| **R1.58** | Added Shift+F9 for shader preparation progress, with the same saved preference as F10. |

## Launcher and in-game features

| Area | What is available |
| --- | --- |
| Interface | Synthwave launcher, icon, startup artwork and matching native overlays. Release identity is checked locally. Dead community links and the discontinued launcher update flow were removed. |
| Runtime management | [Runtime inventory](ViceMeridian/launcher/src-tauri/src/runtimes.rs), integrity checks, repair controls and local configuration. Historical packages targeted ReShade 6.9.1.2251 and Universal MFG-Unlocker 1.8.1.72. The filtered R1.58 update leaves installed DLLs in place. |
| Neural rendering | [RenoDX integration](ViceMeridian/launcher/src-tauri/src/reno.rs) manages ReShade-side settings such as chained history, pass count, intensity, colour and structure. The setup separates neural rendering from the MFG unlock controls. Availability depends on installed components. |
| Widescreen | [VM-Title.fx](ViceMeridian/portable/reshade-shaders/Shaders/VM-Title.fx) handles the Player screen and recognised loading artwork. With ReShade, its headers and ultrawide enabled, use `loading_art = fit` in `ultrawide/uw-options.ini`. It preserves the centre and stretches the outer edges. New scenes can use the same detection logic. |
| Performance | **F9** cycles performance views. **Shift+F9** toggles shader preparation progress. The expanded view reports base frame timings, waits, draws and resource activity. **System → Benchmark** uses [VIrage 0.7.3](ViceMeridian/launcher/src-tauri/src/benchmark.rs) in a provisioned build. |
| Exit | **Save first.** On the pause screen, when the exit prompt appears, hold both stick buttons or **End** for two seconds. Alternatively use **F10** or **View + Menu**, choose **Exit → Exit game** and confirm within six seconds. Exiting finishes pending writes without creating a save. Use F10 if Xbox Game Bar takes focus. |

## Upstream credits

This table distinguishes source-level ports, adaptations and existing equivalents. Revision IDs identify the reference cited in the code or release notes. They do not imply that the entire upstream revision was merged. [Source references](SOURCE-REFERENCES.md) links individual attribution comments to the implementation.

| Project or contributor | Work present in the source or credited in the release records |
| --- | --- |
| **VODKA / skuza and LarpCity contributors** | Base launcher, runtime, graphics translation, shader and pipeline infrastructure, mod support, input and compatibility work. The [upstream changelog](ViceMeridian/CHANGELOG.md) retains the earlier history. |
| **larp-more-better / Beer by Foxhound** | [DLSS FG timing and recovery](ViceMeridian/crates/larp-gpu/src/dlssfg.rs) including references to `b72e757d06` and `77bdeabf`, [raw RR reflections](ViceMeridian/crates/larp-gpu/src/rrraw) via v0.8.1, streaming and memory work. Revision `8e9044a0` informed the optional wider queue limit. |
| **Tequila / recompdev and Whiskey / frizzynero** | [Late-frame pacing](ViceMeridian/crates/larp-gpu/src/frame.rs), RR startup and sampler handling, allocation lifetime, [barrier handling](ViceMeridian/crates/larp-gpu/src/barriers.rs) and staging. References include Tequila `cbae3edd`, `94e3ef8`, `49973e7` and Whiskey v0.1.1–0.1.2. |
| **Clancy / ka1qux and contributors** | Scene-colour allocation protection, graphics heap setup, [shader cache manifests](ViceMeridian/crates/larp-gpu/src/shader_cache.rs), initial descriptor fills and ray tracing compaction. |
| **DarlingLucia / Praisser** | Warm-up memory reclamation, allocator measurements and inspiration for the [parallel descriptor pass](ViceMeridian/crates/larp-gpu/src/heap_parallel.rs) and optional redundant binding skip. |
| **ByBogdy, mynzjerko and VIctory variants** | Deferred work retains resources until use completes, including the [list lifetime change](ViceMeridian/crates/larp-gpu/src/list.rs) from `f93a07e9` via ByBogdy. R1.6 also credits VIctory-NVIDIA-Hybrid, VIctory16r16vr and Build-Z3R0 for renderer ideas and existing equivalents. The notes do not identify a separate commit for each switch. |
| **PengVIn / joshdude** | Windows adaptation of optional pipeline wait budgeting from `789ee140`, plus prompt and diagnostic work. The [Linux PCIe diagnostics](ViceMeridian/launcher/src-tauri/src/platform/linux/bus.rs) are platform-specific. |
| **Hyperport** | Pressure-aware promotion reserve and idle slab reclamation from v0.4.2 `112e3167`, adapted to the [local memory policy](ViceMeridian/crates/larp-gpu/src/meridian.rs). |
| **LarpCity / Kelvaroq** | Optional host RAM reserve for graphics mirrors and shared shader work. |
| **Mandy** | `3926478e` informed [worker budgets](ViceMeridian/crates/larp-core/src/processors.rs), geometry heaps, [pool accounting](ViceMeridian/apps/larp/src/mips/pool_count.rs), [texture capacity](ViceMeridian/apps/larp/src/texture_room.rs), [slot allocation](ViceMeridian/apps/larp/src/slot_pools.rs) and [upscaler input cleanup](ViceMeridian/crates/larp-gpu/src/upscaler_clean.rs). `ab8e5258` informed the driver measurement option. `9315f579` informed the [R1.17 budget policy](ViceMeridian/crates/larp-gpu/src/cardmem.rs), FSR start and reflection changes. |
| **Darner, VIda, VI-Patch and contributors** | Existing HDR, post-processing, prompts, compatibility fixes, BCPack tests and [mouse aiming](ViceMeridian/crates/larp-hle/src/mouselook.rs). Source comments preserve the individual port chains. |
| **sov87 and LarpCity** | [Weather progression and seasonal schedule](ViceMeridian/apps/larp/src/weather.rs), based on `4a675df`. |
| **kGierek, Enlil and KetcappDev** | Separate [free-roam rain fix](ViceMeridian/apps/larp/src/rain.rs). |
| **VIrage, ReShade, RenoDX and Universal MFG-Unlocker** | Benchmark and optional graphics integrations. These projects have their own runtime requirements and terms. See [component notices](licenses) and [build prerequisites](BUILD.md). |

### Contributions since R1.17

| Upstream | Archived revisions | Contribution and Meridian implementation |
| --- | --- | --- |
| [MoreLarp AMD / MrcVnz](https://github.com/MrcVnz/morelarpvnz-amd) | [cfcd952b](https://github.com/MrcVnz/morelarpvnz-amd/commit/cfcd952beac9c7fc72a618487efe90cb9f4d0a84) | Adaptive staging buffer retention, pipeline prefetch, cache retries and rejection diagnostics. [staging.rs](ViceMeridian/crates/larp-gpu/src/staging.rs) · [make.rs](ViceMeridian/crates/larp-gpu/src/pipeline/make.rs) · [blobs.rs](ViceMeridian/crates/larp-gpu/src/pipeline/blobs.rs) |
| [Tequila / recompdev](https://github.com/recompdev/tequila) | [dc9231d5](https://github.com/recompdev/tequila/commit/dc9231d5cbbde13a357e1c938f038ff3d7272c9a) | Background texture heap scan pacing. Meridian keeps its allocator page size. [scan.rs](ViceMeridian/crates/larp-gpu/src/mips/scan.rs) |
| [Suspect / DKSus17](https://github.com/DKSus17/Suspect) | [ba759788](https://github.com/DKSus17/Suspect/commit/ba7597887d70d3b3f4165119ef4e36ba1ed0909f), [25ca103d](https://github.com/DKSus17/Suspect/commit/25ca103d50972ad54d207c3a1b63c377ba34d807) | Confirmed frame generation multiplier for Reflex. The later RAM cache work informed read-buffer reuse, without retaining texture content. [dlssfg.rs](ViceMeridian/crates/larp-gpu/src/dlssfg.rs) · [reflex.rs](ViceMeridian/crates/larp-gpu/src/reflex.rs) · [mips.rs](ViceMeridian/crates/larp-gpu/src/mips.rs) |
| [Polka / polka-port](https://github.com/polka-port/polka) | [18f2cd5c](https://github.com/polka-port/polka/commit/18f2cd5cf53263dee754288621d993ffb432e33b), [b5e9aef1](https://github.com/polka-port/polka/commit/b5e9aef102347388d8ec53ba70f3ae266d94debe) | Recording worker limits and the memory-dependent grace period for conversion scratch buffers. [subrender.rs](ViceMeridian/apps/larp/src/subrender.rs) · [detile_gpu.rs](ViceMeridian/crates/larp-gpu/src/detile_gpu.rs) |
| [Mandy / MandyFR (Leonida)](https://github.com/MandyFR/mandy) | [61d1db96](https://github.com/MandyFR/mandy/commit/61d1db9638d9ca1f2a49880dbb28321208d3737a), [385d5caf](https://github.com/MandyFR/mandy/commit/385d5caf7c019a0f91e3df61a41a77ec70a1849f), [24960c01](https://github.com/MandyFR/mandy/commit/24960c01012159e6ee9244e559afc89dbad79ba5) | Recent descriptor history, stable wait sampling, grouped texture upload pacing and the two opt-in GPU trials. [recent.rs](ViceMeridian/crates/larp-gpu/src/descriptor/stage/recent.rs) · [stall.rs](ViceMeridian/crates/larp-gpu/src/stall.rs) · [pace.rs](ViceMeridian/crates/larp-gpu/src/mips/pace.rs) · [vendor.rs](ViceMeridian/crates/larp-gpu/src/vendor.rs) |
| [Clancy / ka1qux](https://github.com/ka1qux/clancy-larp) | [be58bbea](https://github.com/ka1qux/clancy-larp/commit/be58bbea25867892a8cbd88a30b77c8f3fa04c09), [a36e68db](https://github.com/ka1qux/clancy-larp/commit/a36e68dba2e2ed7c0cba3faa6d1ad01c003a9582), [9fd189ba](https://github.com/ka1qux/clancy-larp/commit/9fd189ba96c2d2d8a6c3b97c42e5a95c6597e95f) | Strided descriptor indexing, 4 KiB change tracking and residency priorities. Meridian coalesces existing page masks and avoids forced eviction. [draw.rs](ViceMeridian/crates/larp-gpu/src/draw.rs) · [shadow.rs](ViceMeridian/crates/larp-gpu/src/shadow.rs) · [idle.rs](ViceMeridian/crates/larp-gpu/src/resource/idle.rs) |
| [LarpMoreBetter / larp-more-better](https://github.com/larp-more-better/larp-more-better) | [eb5ba056](https://github.com/larp-more-better/larp-more-better/commit/eb5ba05611369b495a6cdffde0dd7fe9fd794485) | Ultra GI mirror atlas correction and background buffer preparation. [gi_ultra.rs](ViceMeridian/apps/larp/src/gi_ultra.rs) · [ahead.rs](ViceMeridian/crates/larp-gpu/src/shadow/ahead.rs) |
| [Darner / TrustNo1](https://git.gtahub.st/TrustNo1/Darner) | [87efae05](https://git.gtahub.st/TrustNo1/Darner/commit/87efae05ddd92f58d4bc775ec840533999052207) | Separate picture sizes informed reuse of depth and motion inputs in the classic renderer. [dlssfg.rs](ViceMeridian/crates/larp-gpu/src/dlssfg.rs) |
| [Tequila UMA / neon-agi](https://github.com/neon-agi/tequila) | [ee00e8c3](https://github.com/neon-agi/tequila/commit/ee00e8c3c2040f96e2a3ad79d526cfda35aeb5ca) | Soft background relocation budget and secondary mip bias comparison. Meridian already handled finite secondary bias. [maintenance.rs](ViceMeridian/crates/larp-gpu/src/mips/maintenance.rs) · [sampler.rs](ViceMeridian/crates/larp-gpu/src/sampler.rs) |

Mandy’s [native notice](https://github.com/MandyFR/mandy/blob/24960c01012159e6ee9244e559afc89dbad79ba5/native/NOTICE.md) credits Clancy / ka1qux `751ec939` for the AMD lamp prepass workaround. Its [compiler credits](https://github.com/MandyFR/mandy/blob/24960c01012159e6ee9244e559afc89dbad79ba5/docs/credits.md) trace the Intel limits to [Arc VI](https://git.gtahub.st/ArcVI/larp-on-arc) through [LarpCity](https://github.com/larpcity/larp/commit/daa8e617b). Both trials ship disabled.

See the [revision notes](PROVENANCE.md) for the scope and limits of each adaptation.

### Contributions since R1.25

- [MandyFR and contributors](https://github.com/MandyFR/mandy/commit/4ce372829aa0c30bbee93fba983f797cb9696f5e) and [EngineHook](https://git.gtahub.st/system/EngineHook-archive) for script repairs and frame timing. Mandy also contributed the GPU resource descriptor and copy fence corrections.
- [Sinkleberg and Vodka-Continued contributors](https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/c978c8851fe659db5a63454476f54d959ac47920) for deferred pipeline preparation.
- [VODKA Continued 1.1.6 beta 1](https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/6b3bc01a1df8499f81d22b33fbb3b3b10b7bb34c) informed the R1.48 work on recording queues and submission overhead (lixonik) and earlier retirement of ray-tracing resources (Ibn_razzi). Vice Meridian implements these ideas in its classic renderer. Upload buffer ownership follows LarpCity #5399.
### Contributions since R1.48

- [Clancy](https://github.com/ka1qux/clancy-larp/commit/11a2ac6820dce430ab13f991fa780f16774047f1) supplied rendering and compatibility changes, with upstream contributions from Mandy, Tequila and WingVIn. [Mandy](https://github.com/MandyFR/mandy/commit/3fe2ed717daf31537237287cea1312a82e804186) informed the ETA and memory budget checks.
- [PPDzero-QA’s Tequila proposal](https://github.com/recompdev/tequila/pull/577) and [shelvooo’s VODKA Continued proposal](https://git.gtahub.st/ClemEsBot1/vodka-continued/pulls/1184) informed lighting job scheduling.
- Tequila-UMA, Clancy and Mandy informed the review of recording, ray regeneration and mesh dispatch overhead.
- See [provenance and contributor details](PROVENANCE.md) for revision links, attribution and implementation boundaries.

### CNF credits

Thanks to the CNF developer for build `ee424ca0e9`. Its settings guide and diagnostic messages informed the following improvements, implemented independently in Vice Meridian and included in R1.58.

- **Worker scheduling** — Recording workers use physical core counts. Video worker placement is optional.
- **Texture streaming and storage** — Cache budgets and limits on speculative texture creation leave room for confirmed requests without reducing their mip quality. Storage workers can reuse blocks another worker has already decoded.
- **GPU readback and diagnostics** — Pending readbacks stay marked until the CPU copy finishes. Diagnostics distinguish pipeline queue delays from compilation time and report Streamline waits, texture demand, deferred copies and slow storage operations.

Vice Meridian includes no CNF source code, binaries, shaders or caches. Once CNF is open source, we plan to review its implementation and integrate further compatible improvements under its license, with credit to the contributors.

### Renderer scope

R1.58 uses the classic D3D12 renderer. Native bindless rendering, a replacement asynchronous compute path and path tracing are outside this release.

## R1.58 settings

The [launcher defaults](ViceMeridian/launcher/src-tauri/src/process/environment.rs) apply to child processes on Windows. Launching the core directly bypasses them. Nonempty inherited overrides take priority over defaults. Explicit profile settings can also affect the final command.

```ini
MIMALLOC_PURGE_DELAY=1000
LARP_SUBMIT_AHEAD=0
LARP_THIN_STREAM_YIELD=1
LARP_DLSS_KEEP_SR=0
LARP_ALIAS_SHARE=1
LARP_MERIDIAN_VERTEX_SLOTS=1
LARP_VM_BORROW_CHUNKS=1
LARP_RT_BATCH_INDEX=1
LARP_VM_FG_GAP=1
LARP_VM_COMPACT_IA=1
LARP_VM_RECYCLE_FENCES=1
LARP_VM_FG_RECOVERY=1
LARP_HITCH_MS=100
```

The [performance preset](Meridian-Performance.ini) is read through a [restricted setting map](ViceMeridian/launcher/src-tauri/src/process/meridian_performance.rs). Close the game and launcher before editing. Rename the preset to `Meridian-Performance.off` to compare without it. This leaves the launch defaults above in place.

**Streaming and frame pacing.** With `mips_paced=1`, a soft 48 MiB upload allowance can defer finer detail for one frame when a complete texture is already visible. First loads stay immediate. With `mips_work_budget=1`, background relocation checks a 3 ms deadline between operations, extended to 6 ms under pressure. These are soft limits. With `idle_low=1`, eligible textures idle for 60 seconds receive lower priority. Returning textures receive high priority when there is at least 128 MiB of headroom below the reserved target and no pressure signal. This does not force GPU queue drains.

**GPU issue trials.** Leave both switches at zero during normal play. On AMD, try `amd_lamp_fix=1` only for sparkling vehicle lamps. On Intel, try `intel_compiler_limit=1` for excessive compiler memory use. Explicit worker counts take precedence. Test one switch at a time and restore it to zero afterwards. [Report an issue](https://github.com/TH3xR34P3R/Vice-Meridian/issues) with the build, GPU, driver, reproduction steps and comparison. Remove personal paths and identifiers before sharing excerpts.

**Memory policy.** After the first valid DXGI budget sample, R1.17 limits optional promotion and extra streaming growth for 12 seconds. A budget drop of at least 128 MiB pauses those optional paths for three seconds. Demand uploads remain available. The texture record pool change raises capacity from 40,000 to 60,000 records. These are record counts, not MiB.

**Image stability.** The AMD and Intel FSR presenter waits eight valid camera frames at startup. This setting has no effect on NVIDIA DLSS FG. Raw RR reflection handling caps positive infinity at the maximum representable RGB9E5 value. Device-loss reports include the last cached memory sample when available.

**Trials left off.** The preset uses standard batch widths, fixed descriptor splitting, normal texture recovery and Windows scheduling for driver workers. It adds no fixed extra VRAM reserve or optional wait override. The original 10,239 MB cap, forced kept-mip size and background compilation override are outside the portable defaults.

<details>
<summary>All 61 preset values and their process variables</summary>

| Preset key | Value | Process variable |
| --- | --- | --- |
| `recent_changes` | `1` | `MERIDIAN_RECENT_CHANGES` |
| `buffer_ahead` | `1` | `LARP_BUFFER_AHEAD` |
| `mips_paced` | `1` | `LARP_MIPS_PACED` |
| `idle_low` | `1` | `LARP_RESIDENCY_IDLE_LOW` |
| `mips_work_budget` | `1` | `LARP_MIPS_WORK_BUDGET` |
| `amd_lamp_fix` | `0` | `LARP_AMD_LAMP_FIX` |
| `intel_compiler_limit` | `0` | `LARP_INTEL_COMPILER_LIMIT` |
| `table_lanes` | `1` | `MERIDIAN_TABLE_LANES` |
| `adaptive_staging` | `1` | `LARP_ADAPTIVE_STAGING` |
| `paced_heap_scans` | `1` | `LARP_PACED_HEAP_SCANS` |
| `draw_prefetch` | `1` | `LARP_DRAW_PREFETCH` |
| `confirmed_reflex` | `1` | `LARP_CONFIRMED_REFLEX` |
| `recording_cap` | `1` | `LARP_RECORDING_CAP` |
| `parallel_preludes` | `1` | `LARP_PARALLEL_PRELUDES` |
| `mt_pack` | `1` | `LARP_MT_PACK` |
| `lean_submit` | `1` | `LARP_LEAN_SUBMIT` |
| `join_parts` | `1` | `LARP_JOIN_PARTS` |
| `queue_coalesce` | `1` | `LARP_QUEUE_COALESCE` |
| `heap_batch` | `1` | `LARP_HEAP_TLS_BATCH` |
| `incremental_picks` | `1` | `LARP_PICKS_INCREMENTAL` |
| `mirror_batch` | `1` | `LARP_MIRROR_BATCH` |
| `table_spins` | `32` | `LARP_GLOBAL_TABLE_SPIN` |
| `texture_recovery` | `0` | `LARP_TEXTURE_RECOVERY` |
| `speed_rule` | `adaptive` | `LARP_STREAM_SPEED_RULE` |
| `pipeline_wait_ms` | `0` | `LARP_PIPELINE_FREEZE_MS` |
| `vram_reserve_mb` | `0` | `LARP_VM_VRAM_RESERVE_MB` |
| `bind_fast_skip` | `0` | `LARP_BIND_FAST_SKIP` |
| `parallel_heap_pass` | `1` | `LARP_PARALLEL_HEAP_PASS` |
| `offlock_prep` | `1` | `LARP_HOST_OFFLOCK_PREP` |
| `frame_trace` | `1` | `VM_I404_TRACE` |
| `heap_balance` | `0` | `LARP_VM_HEAP_BALANCE` |
| `granular_picks` | `1` | `LARP_VM_GRANULAR_PICKS` |
| `heap_overlap` | `1` | `LARP_VM_HEAP_OVERLAP` |
| `resource_replay` | `1` | `LARP_PROMOTED_CONTENT_REPLAY` |
| `direct_upload` | `1` | `LARP_HEAP_DIRECT` |
| `direct_sharded` | `1` | `LARP_HEAP_DIRECT_SHARDED` |
| `indirect_batch` | `1` | `LARP_VM_INDIRECT_BATCH` |
| `mesh_batch` | `1` | `LARP_VM_MESH_BATCH` |
| `span_cache` | `1` | `LARP_VM_SPAN_CACHE` |
| `shared_snapshot` | `1` | `LARP_VM_SHARED_SNAPSHOT` |
| `defer_barriers` | `1` | `LARP_VM_DEFER_BARRIERS` |
| `slot_retry` | `1` | `LARP_VM_SLOT_RETRY` |
| `adaptive_workers` | `1` | `LARP_VM_ADAPTIVE_WORKERS` |
| `rr_reserve` | `1` | `LARP_VM_RR_RESERVE` |
| `title_heap` | `1` | `LARP_RESIDENCY_TITLE_HEAP` |
| `geometry_heaps_past` | `1` | `LARP_GEOMETRY_HEAPS_PAST` |
| `affinity_workers` | `1` | `LARP_VM_AFFINITY_WORKERS` |
| `pool_count` | `1` | `LARP_POOL_COUNT` |
| `texture_room` | `1` | `LARP_TEXTURE_ROOM` |
| `slot_pools` | `1` | `LARP_SLOT_POOLS` |
| `upscaler_clean` | `1` | `LARP_UPSCALER_CLEAN` |
| `ordered_chunks` | `1` | `LARP_VM_ORDERED_CHUNKS` |
| `tail_assist` | `1` | `LARP_VM_TAIL_ASSIST` |
| `driver_cores` | `0` | `LARP_DRIVER_CORES` |
| `driver_commit` | `1` | `LARP_VM_DRIVER_COMMIT` |
| `wide_batches` | `0` | `LARP_VM_WIDE_BATCHES` |
| `queue_trace` | `1` | `LARP_CARD_CLOCK` |
| `multi_source` | `1` | `LARP_VM_MULTI_SOURCE` |
| `city_history` | `1` | `LARP_VM_CITY_HISTORY` |
| `adaptive_room` | `1` | `LARP_VM_ADAPTIVE_ROOM` |
| `fsr_warm` | `8` | `LARP_VM_FSR_WARM` |

</details>

## Performance testing

Frame generation can raise displayed FPS while base frames and game scripts still run slowly. Use the expanded F9 panel to compare base frame times and the slowest frames.

For comparisons, warm the pipelines, use the same save, route, vehicle, camera, graphics and frame-generation settings, and record traffic, weather and focus changes. Compare sustained slow sections and frame-time percentiles. Check road detail, lighting, loading artwork and wheel ghosting separately. CPU timings can overlap.

## Source and licensing

[Build guide](BUILD.md) · [Export notes](PROVENANCE.md) · [Source references](SOURCE-REFERENCES.md) · [License](LICENSE) · [Component notices](licenses)

> [!WARNING]
> Vice Meridian is an independent open-source project and has **no affiliation, association, authorization, endorsement, or connection whatsoever with Grand Theft Auto (GTA), Rockstar Games, or Take-Two Interactive**. It is also not affiliated with the developers of VIctory, ReVIctory or Portwatch VI or other fork. Those projects are developed separately under their own licenses. Use of pirated or leaked content is not supported.

The Rust workspace declares GPL-3.0-or-later. Individual components retain their own terms and attribution. Review the [export notes](PROVENANCE.md) and external dependency requirements before redistribution.

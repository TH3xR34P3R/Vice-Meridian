# Snapshot provenance

The base is VODKA 0.9.2 with local Vice Meridian changes through R1.48. Upstream authors retain their credits. The snapshot commit records the export only.

The R1.17 engineering notes identify Mandy revision 9315f579 as the reference for the memory policy and ray reconstruction work. Vice Meridian retains the classic renderer. The [Mandy notice at 9315f579](https://github.com/MandyFR/mandy/blob/9315f5793fa1cd5321381f8a4b71ca47beb09cf3/native/NOTICE.md) credits VODKA Continued revision `5f4b424` following Bionov’s larp-more-better work for the reflection infinity handling. It also credits Yotikz for memory accounting and Tequila for copy policy work in the reference renderer.

The export uses the release source allowlist. The launcher build script reads release-names.txt to reconstruct its inventory without embedding replacement shader programs in the Git snapshot. The R1.25 Full and Update packages carry the matching 184-file shader pack. Its expected fingerprint is `2368ea39ed70fb2c6f4e12965f16099215d3f209ba8ff9193e3a84f54ccba535`. The 16 text binding tables remain build inputs. The rebuild script checks the private VIrage input before invoking Cargo.

Game content, installed runtime DLLs, personal settings, logs, saves, upstream funding and automation files, and the embedded VIrage ZIP are excluded. The prebuilt frontend, local title artwork and third-party notices remain. Review asset permissions and corresponding source requirements before publishing.

## Upstream revisions since R1.17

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

## R1.18–R1.20

MoreLarp AMD cfcd952b informed pipeline prefetch, cache refusal handling and adaptive staging. Tequila dc9231d5 informed heap scan pacing. Suspect ba759788 informed confirmed multiplier handling for Reflex. The R1.20 preset enables these paths alongside the recording cap, recent descriptor changes and table lanes.

## R1.21 test build

- [Mandy 61d1db96](https://github.com/MandyFR/mandy/blob/61d1db9638d9ca1f2a49880dbb28321208d3737a/crates/leonida-gpu/src/stall.rs) provided the reference for consistent wait snapshots. The sampler skips updates in progress. This improves diagnostic accuracy.
- [Clancy be58bbea](https://github.com/ka1qux/clancy-larp/blob/be58bbea25867892a8cbd88a30b77c8f3fa04c09/native/crates/clancy-native-pc/src/engine/threads.rs) provided the high-bit indexing strategy for strided records. Meridian applies it to descriptor bundles and still verifies the full key and slot contents.
- [Polka b5e9aef1](https://github.com/polka-port/polka/blob/b5e9aef102347388d8ec53ba70f3ae266d94debe/native/crates/darner-pc/src/render/rays.rs) inspired bounded resource retention when memory is available. Meridian applies this to texture conversion scratch buffers. The grace period increases from 10 to 20 seconds when at least 2 GiB remains below the adjusted target. The arena cap and over-budget trim still apply.
- Meridian also batches large ordered descriptor passes after the first 64 slots and reuses a fully retired upload slab on an immediate allocation miss. Existing completion and zero-fill checks still apply.

The R1.20 performance preset values carry forward. No render resolution, texture detail, shadow, ray tracing or frame-generation quality settings change.

## R1.22 test build

[LarpMoreBetter eb5ba056](https://github.com/larp-more-better/larp-more-better/tree/eb5ba05611369b495a6cdffde0dd7fe9fd794485) provided the reference for the Ultra GI mirror correction in rtultra.rs. After the existing range repair, Meridian changes the Ultra radiance cache atlas from 32 to 16 in the prepared image. The fix requires the supported build and 8-pixel probe spacing. It leaves the selected quality tier and all R1.21 performance options intact.

## R1.23 test build

The reference for background buffer preparation is [LarpMoreBetter eb5ba056](https://github.com/larp-more-better/larp-more-better/blob/eb5ba05611369b495a6cdffde0dd7fe9fd794485/crates/larp-gpu/src/bufahead.rs). Meridian prepares empty allocations on a below-normal priority worker. Draws still perform their normal first upload and validate the registry before publishing a copy. The worker skips loose memory, GPU-owned ranges and fed heaps. A miss or busy cache falls back to normal creation.

The test preset enables buffer_ahead=1. Setting it to 0 before launching provides a comparison with the worker disabled. The worker admits up to 32 distinct address hints per frame, charges up to 16 MiB per frame and limits estimated idle backing to 64 MiB. Unused candidates expire after 750 ms. A low-memory or GPU pressure signal suspends new preparation. These limits apply to estimated buffer backing and exclude driver overhead. No graphics settings change.

## R1.24 city streaming

- MandyFR/mandy 385d5caf provides the texture upload grouping algorithm in mips/pace.rs. The launcher preset enables mips_paced=1 with a soft 48 MiB allowance per frame. Only pending upgrades with a complete prior texture can wait. The next frame drains the backlog. GPU detiling, first loads and standalone uploads stay immediate. Set mips_paced=0 before launch for comparison.
- ka1qux/clancy-larp a36e68db informed the 4 KiB dirty range work. Meridian already uses write tracking. Both shadow copy paths now enumerate contiguous set bits in the existing mask.
- TrustNo1/Darner 87efae05 informed reuse across picture sizes. Meridian retains different frame generation input shapes where possible and replaces idle duplicates first. This applies to depth and motion inputs in the classic renderer.
- DKSus17/Suspect 25ca103d informed adaptive memory reuse and private session comparison. Meridian varies the read buffer return limit from 32 to 256 MiB with physical and commit headroom. It caches empty storage only. The local parser compares frame intervals and hitch rates by draw load. No glass removal or frame generation replacement is included.

## R1.25 streaming and adapter trials

- Clancy 9fd189ba informed the use of residency priority for returning textures. Meridian lowers idle committed read-only copies after 60 seconds. Returning copies receive high priority only with a fresh sample, zero pressure and at least 128 MiB free below the reserved target. Other returns use normal priority. The existing active heap priorities stay in place. No forced queue drain, eviction or residency guarantee.
- Tequila-UMA ee00e8c3 informed a soft time budget for optional texture relocation. The worker checks a deadline between operations, 3 ms normally and 6 ms under pressure. Mandatory uploads and the synchronous limits are unchanged. Existing secondary bias handling retains user sharpness settings. Tests cover negative, positive and nonfinite values.
- MandyFR/mandy 24960c01 informed two opt-in trials. Keep both disabled pending matching hardware reports. On AMD only, amd_lamp_fix=1 skips the vehicle lens alpha prepass for shader 3f1c61d954b46f31. On Intel only, intel_compiler_limit=1 caps automatic compiler concurrency at two below 1 GiB of dedicated memory, otherwise three through 16 GiB of system RAM, four through 24 GiB and six above. Explicit worker counts take precedence.

For issue comparisons, record the build, adapter, driver, symptom and whether changing only the matching switch resolves it. Restart the launcher and game between trials. Restore the switch to zero after testing. Keep identifying paths and raw logs private.

## R1.26–R1.48

- [MandyFR and contributors](https://github.com/MandyFR/mandy/commit/4ce372829aa0c30bbee93fba983f797cb9696f5e) and [EngineHook](https://git.gtahub.st/system/EngineHook-archive) for script repairs and frame timing. Mandy also contributed the GPU resource descriptor and copy fence corrections.
- [Sinkleberg and Vodka-Continued contributors](https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/c978c8851fe659db5a63454476f54d959ac47920) for deferred pipeline preparation.
- [VODKA Continued 1.1.6 beta 1](https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/6b3bc01a1df8499f81d22b33fbb3b3b10b7bb34c) informed the R1.48 work on recording queues and submission overhead (lixonik) and earlier retirement of ray-tracing resources (Ibn_razzi). Vice Meridian implements these ideas in its classic renderer. Upload buffer ownership follows LarpCity #5399.

The movie timing changes use the installed runtime. No movie, game installation, user profile export, save or recorded session is included. The bundled graphics preset uses the display default.

## R1.48 Sunset correction

The launcher, startup screen and in-game panels use the same Sunset palette on new installations. Named and customised palettes saved by existing users remain in place. The gallery uses example overlay readings.

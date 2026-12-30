// Local settings apply to child processes only. Never accept arbitrary environment keys.
use std::process::Command;

fn setting(line: &str) -> Option<(&'static str, String)> {
    let (key, raw) = line.trim_start_matches('\u{feff}').split_once('=')?;
    let value = raw.trim();
    let (key, maximum) = match key.trim() {
        "idle_low" => ("LARP_RESIDENCY_IDLE_LOW", 1),
        "mips_work_budget" => ("LARP_MIPS_WORK_BUDGET", 1),
        "amd_lamp_fix" => ("LARP_AMD_LAMP_FIX", 1),
        "intel_compiler_limit" => ("LARP_INTEL_COMPILER_LIMIT", 1),
        "mips_paced" => ("LARP_MIPS_PACED", 1),
        "buffer_ahead" => ("LARP_BUFFER_AHEAD", 1),
        "recent_changes" => ("MERIDIAN_RECENT_CHANGES", 1),
        "table_lanes" => ("MERIDIAN_TABLE_LANES", 1),
        "adaptive_staging" => ("LARP_ADAPTIVE_STAGING", 1),
        "paced_heap_scans" => ("LARP_PACED_HEAP_SCANS", 1),
        "draw_prefetch" => ("LARP_DRAW_PREFETCH", 1),
        "confirmed_reflex" => ("LARP_CONFIRMED_REFLEX", 1),
        "recording_cap" => ("LARP_RECORDING_CAP", 1),
        "adaptive_room" => ("LARP_VM_ADAPTIVE_ROOM", 1),
        "fsr_warm" => ("LARP_VM_FSR_WARM", 120),
        "multi_source" => ("LARP_VM_MULTI_SOURCE", 1),
        "city_history" => ("LARP_VM_CITY_HISTORY", 1),
        "indirect_batch" => ("LARP_VM_INDIRECT_BATCH", 1),
        "wide_batches" => ("LARP_VM_WIDE_BATCHES", 1),
        "mesh_batch" => ("LARP_VM_MESH_BATCH", 1),
        "span_cache" => ("LARP_VM_SPAN_CACHE", 1),
        "shared_snapshot" => ("LARP_VM_SHARED_SNAPSHOT", 1),
        "defer_barriers" => ("LARP_VM_DEFER_BARRIERS", 1),
        "slot_retry" => ("LARP_VM_SLOT_RETRY", 1),
        "adaptive_workers" => ("LARP_VM_ADAPTIVE_WORKERS", 1),
        "geometry_heaps_past" => ("LARP_GEOMETRY_HEAPS_PAST", 1),
        "affinity_workers" => ("LARP_VM_AFFINITY_WORKERS", 1),
        "pool_count" => ("LARP_POOL_COUNT", 1),
        "texture_room" => ("LARP_TEXTURE_ROOM", 1),
        "slot_pools" => ("LARP_SLOT_POOLS", 1),
        "upscaler_clean" => ("LARP_UPSCALER_CLEAN", 1),
        "title_heap" => ("LARP_RESIDENCY_TITLE_HEAP", 1),
        "rr_reserve" => ("LARP_VM_RR_RESERVE", 1),
        "granular_picks" => ("LARP_VM_GRANULAR_PICKS", 1),
        "tail_assist" => ("LARP_VM_TAIL_ASSIST", 1),
        "driver_cores" => ("LARP_DRIVER_CORES", 63),
        "driver_commit" => ("LARP_VM_DRIVER_COMMIT", 1),
        "ordered_chunks" => ("LARP_VM_ORDERED_CHUNKS", 1),
        "heap_overlap" => ("LARP_VM_HEAP_OVERLAP", 1),
        "resource_replay" => ("LARP_PROMOTED_CONTENT_REPLAY", 1),
        "direct_upload" => ("LARP_HEAP_DIRECT", 1),
        "direct_sharded" => ("LARP_HEAP_DIRECT_SHARDED", 1),
        "heap_balance" => ("LARP_VM_HEAP_BALANCE", 1),
        "bind_fast_skip" => ("LARP_BIND_FAST_SKIP", 1),
        "parallel_heap_pass" => ("LARP_PARALLEL_HEAP_PASS", 1),
        "offlock_prep" => ("LARP_HOST_OFFLOCK_PREP", 1),
        "queue_trace" => ("LARP_CARD_CLOCK", 1),
        "frame_trace" => ("VM_I404_TRACE", 1),
        "parallel_preludes" => ("LARP_PARALLEL_PRELUDES", 1),
        "mt_pack" => ("LARP_MT_PACK", 1),
        "lean_submit" => ("LARP_LEAN_SUBMIT", 1),
        "queue_coalesce" => ("LARP_QUEUE_COALESCE", 1),
        "join_parts" => ("LARP_JOIN_PARTS", 1),
        "heap_batch" => ("LARP_HEAP_TLS_BATCH", 1),
        "incremental_picks" => ("LARP_PICKS_INCREMENTAL", 1),
        "mirror_batch" => ("LARP_MIRROR_BATCH", 1),
        "table_spins" => ("LARP_GLOBAL_TABLE_SPIN", 512),
        "texture_recovery" => ("LARP_TEXTURE_RECOVERY", 1),
        "speed_rule" if matches!(value, "title" | "adaptive" | "soft" | "off") => {
            return Some(("LARP_STREAM_SPEED_RULE", value.to_owned()));
        }
        "pipeline_wait_ms" => ("LARP_PIPELINE_FREEZE_MS", 500),
        "vram_reserve_mb" => ("LARP_VM_VRAM_RESERVE_MB", 2048),
        "allocator_resets" => ("LARP_ALLOCATOR_RESETS", 10000),
        _ => return None,
    };
    let n = value.parse::<u32>().ok()?;
    (n <= maximum).then(|| (key, n.to_string()))
}

fn apply(child: &mut Command, contents: &str, inherited: impl Fn(&str) -> bool) {
    for line in contents.lines() {
        if let Some((key, value)) = setting(line) {
            if !inherited(key) {
                child.env(key, value);
            }
        }
    }
}

// Trial links override only the experimental group for this launch.
// Inherited settings always take priority over the preset and trials.
fn trial(name: &str) -> Option<String> {
    let (picks, overlap, replay, upload) = match name {
        "--city-control" => (0, 0, 0, 0),
        "--city-index" => (1, 0, 0, 0),
        "--city-descriptors" => (1, 1, 0, 0),
        "--city-replay" => (0, 0, 1, 0),
        "--city-upload" => (0, 0, 0, 1),
        "--city-combined" => (1, 1, 1, 1),
        _ => return None,
    };
    Some(format!(
        "heap_balance=0\nparallel_heap_pass=1\ngranular_picks={picks}\nheap_overlap={overlap}\nresource_replay={replay}\ndirect_upload={upload}\ndirect_sharded=1\nindirect_batch=0\nmesh_batch=0\nspan_cache=0\nshared_snapshot=0\ndefer_barriers=0\nslot_retry=0\nadaptive_workers=0\nrr_reserve=0"
    ))
}

pub(super) fn load(child: &mut Command) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let path = exe.with_file_name("Meridian-Performance.ini");
    if !path
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= 16_384)
    {
        return;
    }
    if let Ok(text) = std::fs::read_to_string(path) {
        let inherited = |key: &str| std::env::var_os(key).is_some_and(|v| !v.is_empty());
        apply(child, &text, inherited);
        if let Some(settings) = std::env::args_os()
            .nth(1)
            .and_then(|arg| trial(arg.to_str()?))
        {
            apply(child, &settings, inherited);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_city_modes_are_process_local() {
        for (name, expected) in [
            ("control", "0000"),
            ("index", "1000"),
            ("descriptors", "1100"),
            ("replay", "0010"),
            ("upload", "0001"),
            ("combined", "1111"),
        ] {
            let mut c = Command::new("fixture");
            apply(
                &mut c,
                "heap_balance=1\ngranular_picks=1\ndirect_upload=1",
                |_| false,
            );
            apply(&mut c, &trial(&format!("--city-{name}")).unwrap(), |_| {
                false
            });
            let vars: std::collections::HashMap<_, _> = c
                .get_envs()
                .map(|(k, v)| (k.to_str().unwrap(), v.unwrap().to_str().unwrap()))
                .collect();
            assert_eq!(vars["LARP_VM_HEAP_BALANCE"], "0");
            assert_eq!(vars["LARP_PARALLEL_HEAP_PASS"], "1");
            assert_eq!(vars["LARP_HEAP_DIRECT_SHARDED"], "1");
            let flags = [
                "LARP_VM_GRANULAR_PICKS",
                "LARP_VM_HEAP_OVERLAP",
                "LARP_PROMOTED_CONTENT_REPLAY",
                "LARP_HEAP_DIRECT",
            ];
            assert_eq!(flags.map(|k| vars[k]).concat(), expected);
        }
        assert!(trial("--city-unknown").is_none());
    }

    #[test]
    fn tuning_is_allowlisted_and_bounded() {
        for line in [
            "PATH=x",
            "LARP_MODS_DIR=x",
            "vram_reserve_mb=2049",
            "pipeline_wait_ms=-1",
            "speed_rule=force",
            "join_parts=2",
            "table_spins=513",
            "#lean_submit=1",
            "heap_batch=0 1",
        ] {
            assert_eq!(setting(line), None, "{line}");
        }
        assert_eq!(
            setting("speed_rule=adaptive").unwrap().0,
            "LARP_STREAM_SPEED_RULE"
        );
        assert_eq!(setting(" table_spins = 32 ").unwrap().1, "32");
        assert_eq!(setting("vram_reserve_mb=2048").unwrap().1, "2048");
        assert_eq!(setting("pipeline_wait_ms=100").unwrap().1, "100");
    }
    #[test]
    fn city_settings_accept_only_boolean_values() {
        for key in ["idle_low", "mips_work_budget", "amd_lamp_fix", "intel_compiler_limit", "mips_paced", "buffer_ahead", "recent_changes", "table_lanes", "adaptive_staging", "paced_heap_scans", "draw_prefetch", "confirmed_reflex", "recording_cap"] {
            assert_eq!(setting(&format!("{key}=1")).unwrap().1, "1");
            assert_eq!(setting(&format!("{key}=0")).unwrap().1, "0");
            assert!(setting(&format!("{key}=2")).is_none());
        }
    }

    #[test]
    fn tuning_respects_external_overrides() {
        let mut child = Command::new("fixture");
        apply(
            &mut child,
            "join_parts=1\nlean_submit=1\nunknown=10",
            |key| key == "LARP_JOIN_PARTS",
        );
        let entries: Vec<_> = child.get_envs().collect();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0, "LARP_LEAN_SUBMIT");
        assert_eq!(entries[0].1.unwrap(), "1");
    }
}

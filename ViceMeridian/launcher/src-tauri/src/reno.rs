use super::*;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};

const FILES: &[(&str, &str)] = include!("reno_files.in");
const SECTION: &str = "[RenoDX.DLSS5]";
const OPTIONS: &[&str] = &[
    "NeuralUplift",
    "NRChainedHistory",
    "NRAutoMask",
    "NRPasses",
    "NRIntensity",
    "NRColorStrength",
    "NRLocalStructure",
    "NRLocalTone",
    "NRSkinStructure",
    "NRFollowInputRes",
    "NRResolutionScale",
    "NRStyle",
    "NRPreset",
    "NRLookStrength",
];

fn valid(key: &str, value: &str) -> bool {
    match key {
        "NRPasses" => matches!(value, "1" | "2" | "3" | "4"),
        "NRStyle" | "NRPreset" => matches!(value, "0" | "1" | "2"),
        "NRResolutionScale" => matches!(value, "0.25" | "0.5" | "0.75" | "1"),
        "NeuralUplift" | "NRChainedHistory" | "NRAutoMask" | "NRFollowInputRes" => {
            matches!(value, "0" | "1")
        }
        "NRSkinStructure" if value == "-1" => true,
        _ => OPTIONS.contains(&key) && value.parse::<f32>().is_ok_and(|n| (0.0..=1.0).contains(&n)),
    }
}

fn parse(s: &str, edit: Option<(&str, &str)>) -> Result<(Values, String)> {
    let mut values = Values::new();
    let mut output = String::new();
    let mut active = false;
    for line in s.split_inclusive('\n') {
        let trimmed = line.trim().trim_start_matches('\u{feff}');
        if trimmed.starts_with('[') {
            active = trimmed == SECTION;
        }
        if active && let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            if OPTIONS.contains(&key) {
                ensure!(
                    values.insert(key.into(), v.trim().into()).is_none(),
                    "Duplicate RenoDX setting"
                );
                if let Some((name, value)) = edit
                    && key == name
                {
                    ensure!(valid(name, value), "Unsupported value");
                    output.push_str(key);
                    output.push('=');
                    output.push_str(value);
                    output.push_str(&line[line.trim_end_matches(['\r', '\n']).len()..]);
                    continue;
                }
            }
        }
        output.push_str(line);
    }
    if let Some((key, _)) = edit {
        ensure!(values.contains_key(key), "Missing RenoDX setting");
    }
    Ok((values, output))
}

const NR_NAME: &str = "nvngx_dlssnr.dll";

fn plain(path: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        !meta.is_symlink(),
        "Linked path preserved: {}",
        path.display()
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "Reparse point preserved: {}",
            path.display()
        );
    }
    Ok(())
}

fn shared_path(create: bool) -> Result<PathBuf> {
    let mut dir =
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Missing local app data")?);
    ensure!(
        dir.is_absolute() && dir.is_dir(),
        "Invalid local app data directory"
    );
    for name in ["DLSS5-NR", "runtime"] {
        dir.push(name);
        if create && !dir.try_exists()? {
            if let Err(e) = fs::create_dir(&dir)
                && e.kind() != std::io::ErrorKind::AlreadyExists
            {
                return Err(e.into());
            }
        }
        if dir.try_exists()? {
            plain(&dir)?;
            ensure!(dir.is_dir(), "Invalid shared runtime directory");
        }
    }
    let file = dir.join(NR_NAME);
    if file.try_exists()? {
        plain(&file)?;
        ensure!(file.is_file(), "Invalid shared runtime file");
    }
    Ok(file)
}

fn shared_nr() -> Option<PathBuf> {
    shared_path(false).ok().filter(|p| p.is_file())
}

fn verify(path: &Path, name: &str) -> Result<()> {
    plain(path)?;
    let pin = FILES
        .iter()
        .find(|(n, _)| *n == name)
        .context("Missing file pin")?
        .1;
    let mut input = fs::File::open(path)?;
    ensure!(
        input.metadata()?.len() < 300_000_000,
        "Unexpected size for {name}"
    );
    let mut hash = Sha256::new();
    std::io::copy(&mut input, &mut hash)?;
    ensure!(
        format!("{:x}", hash.finalize()) == pin,
        "Unexpected version at {}. File preserved.",
        path.display()
    );
    Ok(())
}

// Called with the installation lock held. A concurrent installation in another
// folder may publish the same user-wide file. Never overwrite that file.
pub(super) fn separate(root: &Path) -> Result<()> {
    let mfg = root.join("mfg");
    let addon = root.join("renodx-dlss5.addon64");
    let ini = root.join("ReShade.ini");
    if !mfg.join("MFGUnlocker.dll").is_file() || !addon.is_file() || !ini.is_file() {
        return Ok(());
    }
    plain(&mfg)?;
    plain(&ini)?;
    let unlocker = mfg.join("MFGUnlocker.dll");
    plain(&unlocker)?;
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(&unlocker)?, &mut hash)?;
    ensure!(
        Some(format!("{:x}", hash.finalize()).as_str()) == crate::runtimes::mfg_pin(),
        "Unrecognized MFG Unlocker. No DLLs moved."
    );
    let values = parse(&fs::read_to_string(&ini)?, None)?.0;
    if !values.contains_key("NeuralUplift") || !root.join("dxgi.dll").is_file() {
        return Ok(());
    }
    let copies = [root.join(NR_NAME), mfg.join(NR_NAME)];
    let local: Vec<_> = copies.iter().filter(|p| p.is_file()).collect();
    ensure!(
        FILES
            .iter()
            .all(|(name, _)| *name == NR_NAME || root.join(name).is_file()),
        "ReShade kit incomplete. Repair it before separating the runtime."
    );
    verify(&addon, "renodx-dlss5.addon64")?;
    verify(&root.join("dxgi.dll"), "dxgi.dll")?;
    if local.is_empty() {
        if let Some(shared) = shared_nr() {
            verify(&shared, NR_NAME)?;
            framegen_only(root)?;
        }
        return Ok(());
    }
    for p in &local {
        verify(p, NR_NAME)?;
    }
    let dest = shared_path(true)?;
    if !dest.try_exists()? {
        let mut staged =
            tempfile::NamedTempFile::new_in(dest.parent().context("No runtime folder")?)?;
        std::io::copy(&mut fs::File::open(local[0])?, &mut staged)?;
        staged.as_file().sync_all()?;
        verify(staged.path(), NR_NAME)?;
        if let Err(e) = staged.persist_noclobber(&dest)
            && e.error.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(e.error.into());
        }
    }
    verify(&dest, NR_NAME)?;
    framegen_only(root)?;
    for p in local {
        verify(p, NR_NAME)?;
        fs::remove_file(p).with_context(|| {
            format!(
                "Close the game and retry runtime separation for {}",
                p.display()
            )
        })?;
    }
    Ok(())
}

fn complete(root: &Path, values: &Values) -> bool {
    values.contains_key("NeuralUplift")
        && FILES.iter().all(|(name, _)| {
            root.join(name).is_file() || (*name == "nvngx_dlssnr.dll" && shared_nr().is_some())
        })
}

pub(super) fn local_provider(exe: &Path) -> bool {
    let Ok(current) = std::env::current_exe() else {
        return false;
    };
    let Some(root) = current.parent() else {
        return false;
    };
    if exe.is_symlink()
        || !root.join("renodx-dlss5.addon64").is_file()
        || !paired_core(exe, &root.join("ViceMeridianCore.exe"))
    {
        return false;
    }
    fs::read_to_string(root.join("ReShade.ini"))
        .ok()
        .and_then(|s| parse(&s, None).ok())
        .is_some_and(|(v, _)| {
            complete(root, &v)
                || (v.contains_key("NeuralUplift")
                    && root.join("mfg").join(NR_NAME).is_file()
                    && FILES
                        .iter()
                        .all(|(n, _)| *n == NR_NAME || root.join(n).is_file()))
        })
}

// ReShade rewrites this preset on save. Never import an unverified external
// preset into a fresh installation. Keep an existing user preset in place.
const PRESET: &str = "DLSS-Nexus.ini";
const BASE_PRESET: &[u8] = b"Techniques=\nTechniqueSorting=Lumenite_Kernel@lumenite_Kernel.fx,DLSS5_Feed@DLSS5_Feed.fx\n\n[DLSS5_Feed.fx]\nPreprocessorDefinitions=DLSS5_MV_PROVIDER=3\n";

fn preset_text(raw: &[u8]) -> bool {
    std::str::from_utf8(raw).is_ok_and(|text| {
        !text.contains('\0') && text.trim_start_matches('\u{feff}').lines().any(|line| {
            line.trim() == "[DLSS5_Feed.fx]" || line.split_once('=').is_some_and(|(key, _)|
                matches!(key.trim(), "Techniques" | "TechniqueSorting" | "PreprocessorDefinitions"))
        })
    })
}

fn with_reno_defaults(old: &str) -> Option<String> {
    if old.contains('\0') || old.trim_start_matches('\u{feff}').lines().any(|line|
        line.trim().eq_ignore_ascii_case(SECTION)) {
        return None;
    }
    let (_, defaults) = include_str!("reno-default.ini").split_once(SECTION)?;
    Some(format!("{old}\n{SECTION}{defaults}"))
}

fn install(root: &Path, source: &Path) -> Result<()> {
    let mut pending = Vec::new();
    for &(name, pin) in FILES {
        if name == "nvngx_dlssnr.dll"
            && !root.join(name).exists()
            && let Some(shared) = shared_nr()
        {
            let mut hash = Sha256::new();
            std::io::copy(&mut fs::File::open(shared)?, &mut hash)?;
            ensure!(
                format!("{:x}", hash.finalize()) == pin,
                "Different shared RenoDX runtime. Preserved."
            );
            continue;
        }
        let dest = root.join(name);
        let exists = dest.try_exists()?;
        if name == PRESET {
            if exists {
                plain(&dest)?;
                let meta = fs::metadata(&dest)?;
                ensure!(meta.is_file() && meta.len() <= 1024 * 1024 && preset_text(&fs::read(&dest)?),
                    "Unrecognised DLSS-Nexus.ini beside the launcher. Back it up and move it out of this folder before retrying.");
            } else {
                pending.push((settings::stage_write(&dest, BASE_PRESET)?, dest));
            }
            continue;
        }
        let input = if exists {
            dest.clone()
        } else {
            source.join(name)
        };
        let mut f =
            fs::File::open(&input).with_context(|| format!("Missing {name} in selected folder"))?;
        ensure!(
            f.metadata()?.len() < 300_000_000,
            "Unexpected file size for {name}"
        );
        let dir = dest.parent().context("Missing directory")?;
        let base = root.to_owned();
        let mut checked = base.clone();
        for part in dir.strip_prefix(&base)?.components() {
            checked.push(part);
            if !checked.try_exists()? {
                fs::create_dir(&checked)?;
            }
            ensure!(
                checked.canonicalize()?.starts_with(base.canonicalize()?),
                "Linked install directory"
            );
        }
        ensure!(!exists || !dest.is_symlink(), "Linked file");
        let mut temp = if exists {
            None
        } else {
            Some(tempfile::NamedTempFile::new_in(dir)?)
        };
        let mut hash = Sha256::new();
        let mut buf = [0u8; 32768];
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
            if let Some(t) = &mut temp {
                t.write_all(&buf[..n])?;
            }
        }
        ensure!(
            format!("{:x}", hash.finalize()) == pin,
            "Version mismatch for {name} in {}. Existing files kept.", if exists { "the launcher folder" } else { "the selected kit" }
        );
        if let Some(t) = temp {
            pending.push((t, dest));
        }
    }
    let ini = root.join("ReShade.ini");
    let mut merge = None;
    if !ini.try_exists()? {
        pending.push((
            settings::stage_write(&ini, include_bytes!("reno-default.ini"))?,
            ini.clone(),
        ));
    } else {
        plain(&ini)?;
        let old = fs::read_to_string(&ini)?;
        if !parse(&old, None)?.0.contains_key("NeuralUplift") {
            let next = with_reno_defaults(&old).context("Incomplete RenoDX section in ReShade.ini. Back it up and move it aside before retrying.")?;
            ensure!(parse(&next, None)?.0.contains_key("NeuralUplift"), "Invalid RenoDX defaults");
            merge = Some((old, settings::stage_write(&ini, next.as_bytes())?));
        }
    }
    // Save the named look once. A user-edited copy must survive repairs.
    let mut presets =
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Missing local app data")?);
    ensure!(
        presets.is_absolute() && presets.is_dir(),
        "Invalid local app data directory"
    );
    for part in ["RenoDX", "DLSS5", "Presets"] {
        presets.push(part);
        if !presets.try_exists()? {
            fs::create_dir(&presets)?;
        }
        plain(&presets)?;
    }
    let look = presets.join("Natural Realism - 2 Pass.ini");
    if !look.try_exists()? {
        pending.push((
            settings::stage_write(&look, include_bytes!("reno-look.ini"))?,
            look,
        ));
    }
    let mut added = Vec::new();
    for (t, path) in pending.into_iter().rev() {
        if let Err(e) = t.persist_noclobber(&path) {
            for p in added {
                let _ = fs::remove_file(p);
            }
            return Err(e.error.into());
        }
        added.push(path);
    }
    if let Some((old, staged)) = merge {
        settings::persist_staged(staged, &ini, || {
            plain(&ini)?;
            ensure!(fs::read_to_string(&ini)? == old, "ReShade.ini changed. Retry setup.");
            Ok(())
        })?;
    }
    separate(root)
}

pub(super) fn framegen_only(root: &Path) -> Result<()> {
    let p = root.join("RTXMFG-Universal.json");
    if !p.is_file() {
        return Ok(());
    }
    plain(&p)?;
    let old = fs::read(&p)?;
    let mut json: serde_json::Value = serde_json::from_slice(&old)?;
    if json.get("dlss5").is_some_and(|v| v != false) {
        json["dlss5"] = false.into();
        settings::persist_staged(
            settings::stage_write(&p, &serde_json::to_vec_pretty(&json)?)?,
            &p,
            || {
                ensure!(fs::read(&p)? == old, "MFG settings changed, please retry");
                Ok(())
            },
        )?;
    }
    Ok(())
}

fn paired_core(selected: &Path, expected: &Path) -> bool {
    selected.is_absolute() && !selected.is_symlink() && !expected.is_symlink()
        && expected.is_file()
        && matches!((selected.canonicalize(), expected.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

#[tauri::command]
pub(super) fn reno_settings(
    state: State<'_, Launcher>,
    source: Option<PathBuf>,
    installed: Option<bool>,
    edit: Option<(String, String)>,
) -> Reply<Values> {
    reply((|| -> Result<Values> {
        let exe = std::env::current_exe()?;
        let root = exe.parent().context("Missing launcher directory")?;
        let ini = root.join("ReShade.ini");
        let source = if installed == Some(true) {
            ensure!(source.is_none(), "Choose one installation source");
            Some(root.to_owned())
        } else { source };
        let expected = root.join("ViceMeridianCore.exe");
        let saved = Config::read_saved(&state.base)?;
        if !saved.as_ref().is_some_and(|c| paired_core(&c.paths.larp_exe, &expected)) {
            ensure!(edit.is_none() && source.is_none(), "Select ViceMeridianCore.exe beside this launcher first.");
            let mut status = Values::new();
            status.insert("coreStatus".into(), if expected.is_file() && !expected.is_symlink() {
                "select".into()
            } else {
                "missing".into()
            });
            status.insert("localCore".into(), expected.to_string_lossy().into_owned());
            return Ok(status);
        }
        let read = || -> Result<Values> {
            let mut v = parse(&settings::read_optional(&ini)?, None)?.0;
            let ready = complete(root, &v);
            if root.join("dxgi.dll").is_file() && root.join("renodx-dlss5.addon64").is_file() {
                v.insert("detected".into(), "1".into());
            }
            v.insert("ready".into(), if ready { "1" } else { "0" }.into());
            v.insert(
                "shared".into(),
                if root.join("mfg/MFGUnlocker.dll").is_file()
                    && !root.join(NR_NAME).exists()
                    && !root.join("mfg").join(NR_NAME).exists()
                    && shared_nr().is_some()
                {
                    "1"
                } else {
                    "0"
                }
                .into(),
            );
            Ok(v)
        };
        if edit.is_none() && source.is_none() {
            return read();
        }
        ensure!(
            edit.is_none() || source.is_none(),
            "Choose only one operation"
        );
        let config = Config::load(&state.base)?;
        ensure!(paired_core(&config.paths.larp_exe, &expected), "Select ViceMeridianCore.exe beside this launcher first.");
        runtime_operation(&state, &expected, false, |dir| {
            let _gate = updater::begin_file_transaction()?;
            if let Some(src) = source {
                install(dir, &src)?;
            }
            if let Some((key, value)) = edit {
                ensure!(!ini.is_symlink(), "Linked ReShade configuration");
                let old = fs::read_to_string(&ini)?;
                ensure!(
                    complete(root, &parse(&old, None)?.0),
                    "Install the complete ReShade kit first"
                );
                let (_, new) = parse(&old, Some((&key, &value)))?;
                settings::persist_staged(
                    settings::stage_write(&ini, new.as_bytes())?,
                    &ini,
                    || {
                        ensure!(
                            fs::read_to_string(&ini)? == old,
                            "ReShade settings changed. Refresh and retry."
                        );
                        Ok(())
                    },
                )?;
            }
            Ok(())
        })?;
        read()
    })())
}

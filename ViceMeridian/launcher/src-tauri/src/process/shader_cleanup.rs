use std::{fs, path::{Path, PathBuf}};
use anyhow::{ensure, Result};

pub(super) fn clean(cache: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let exe = PathBuf::from(std::env::var_os("SystemRoot").ok_or_else(|| anyhow::anyhow!("Missing Windows directory"))?)
            .join("System32/tasklist.exe");
        let result = std::process::Command::new(exe).args(["/FO", "CSV", "/NH"])
            .creation_flags(0x08000000).output()?;
        ensure!(result.status.success() && result.stdout.contains(&b'"'), "Unable to check running processes");
        ensure!(!String::from_utf8_lossy(&result.stdout).to_ascii_lowercase().contains("vicemeridiancore.exe"),
            "Close Vice Meridian before rebuilding shaders");
    }
    clean_generated(cache)
}

fn directory(path: &Path) -> Result<bool> {
    let meta = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        result => result?,
    };
    ensure!(meta.is_dir() && !meta.is_symlink(), "Unexpected cache link or file");
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(meta.file_attributes() & 0x400 == 0, "Cache junctions are unsupported");
    }
    Ok(true)
}

fn hex(name: &str, len: usize) -> bool {
    name.len() == len && name.bytes().all(|b| b.is_ascii_hexdigit())
}

fn clean_generated(cache: &Path) -> Result<()> {
    if !directory(cache)? { return Ok(()); }
    let mut files = Vec::new();
    for (folder, len) in [("shaders", 62), ("pipelines", 0), ("pipelines/blobs", 30)] {
        let root = cache.join(folder);
        if !directory(&root)? { continue; }
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if len > 0 && hex(&name, 2) && directory(&entry.path())? {
                for item in fs::read_dir(entry.path())? {
                    let item = item?;
                    if item.file_type()?.is_file() && hex(&item.file_name().to_string_lossy(), len) {
                        files.push(item.path());
                    }
                }
            } else if entry.file_type()?.is_file() && ((len == 30 && name == "gc-graphics-v1.bin")
                || ["warmed-pipelines-v1-", "warm-manifest-v2-"].iter().any(|prefix|
                    name.strip_prefix(*prefix).and_then(|s| s.strip_suffix(".bin")).is_some_and(|key| hex(key, 64)))) {
                files.push(entry.path());
            }
        }
    }
    for file in files { fs::remove_file(file)?; }
    Ok(())
}

#[test]
fn shader_cleanup_preserves_history_and_unknown_files() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for (dir, n) in [("pipelines/blobs/aa",30),("shaders/00",62)] {
        fs::create_dir_all(root.join(dir)).unwrap();
        fs::write(root.join(dir).join("a".repeat(n)), b"x").unwrap();
    }
    let marker = root.join(format!("shaders/warmed-pipelines-v1-{}.bin", "f".repeat(64)));
    fs::write(&marker, b"x").unwrap();
    let keep = ["pipelines/drawn-pipelines.txt","pipelines/created-pipelines.bin","shaders/00/keep","shaders/prep-crashes.log"];
    for file in keep { fs::write(root.join(file), b"x").unwrap(); }
    clean_generated(root).unwrap();
    assert!(!marker.exists());
    assert!(!root.join("shaders/00").join("a".repeat(62)).exists());
    assert!(!root.join("pipelines/blobs/aa").join("a".repeat(30)).exists());
    for file in keep { assert!(root.join(file).exists()); }
}

# Building R1.25 test builds

This export requires an existing offline Windows build environment. It does not download or install dependencies. Use a disposable checkout because the launcher build updates its expected core hash.

1. Supply Rust 1.98.1 with the x86_64-pc-windows-msvc target, MSVC 14.44.35207 and Windows SDK 10.0.26100.0 with DXC. The script expects rust, msvc, sdk, sdk.x64 and a populated cargo cache beside Rebuild-Meridian.ps1. See the first lines of the script for their exact layout.
2. Restore the trusted VIrage 0.7.3 Windows archive from your local source backup to `ViceMeridian/launcher/src-tauri/src/virage-v0.7.3-win-x64.zip`. Its SHA-256 is `157326c0b9a89ea5d6f0e2a7c1322a75779559e3c521ba218e2f1e714ef6be3d`. The launcher embeds this archive at compile time. Keep its matching source and notices available separately.
3. The frontend is prebuilt. For UI changes run `pnpm install --offline --frozen-lockfile` and `pnpm build` inside ViceMeridian/launcher with a populated pnpm store.
4. From the repository root run the following in a fresh PowerShell session.

```powershell
.\Rebuild-Meridian.ps1
```

The script builds the core first and embeds its digest into the launcher. Pair the resulting ViceMeridianCore.exe with larp-launcher.exe renamed to Vice Meridian.exe in a separate compatible test installation. Preserve your previous pair. Use the shader-replace folder from the matching R1.25 Full or Update ZIP. The Agility runtime, SDL3, optional components and game files are separate prerequisites.

For a gameplay check, verify the launcher accepts the core and test the same city route after shader preparation. Record base frame times, slow frames over 100 ms, traffic and any focus changes. Check loading screens and road texture streaming visually.

## Distribution checks

The release launcher looks for the installed shader-replace folder. Only development builds fall back to the shader source tree. Release builds remap local compiler paths. Check both binaries before sharing and keep the paired core hash with the release source. The core checks resolved destination ancestors for the .larp-root marker to keep generated data outside source checkouts.

# Building Vice Meridian R1.25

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

## Windows release versions

Run these commands from the source root in PowerShell 7. Replace the tag in the example for a new release. The version setter updates the two Cargo manifests and locks, Tauri configuration, frontend package, Health label and rebuild default. Review the changes before committing.

```powershell
$tag = 'R1.25'
.\Set-MeridianVersion.ps1 -Tag $tag
.\Rebuild-Meridian.ps1 -Tag $tag
```

R1.25 maps to product version 1.25.0 and fixed Windows file version 1.25.0.0. Health derives the release label from the package version. Only an explicit internal build ID containing `-test-` adds the test suffix. The SDK resource compiler (rc.exe) adds the core resource before the launcher embeds its SHA-256. Tauri supplies the launcher resource. The rebuild fails if the version fields, product, descriptions or pairing differ from the release.

Before uploading, check the actual packaged files. Set $pair and $dist to the folders containing the renamed executables and ZIPs.

```powershell
.\Test-MeridianRelease.ps1 -Tag $tag -Launcher "$pair\Vice Meridian.exe" -Core "$pair\ViceMeridianCore.exe" -Archive @("$dist\Vice-Meridian-$tag-full.zip","$dist\Vice-Meridian-$tag-update.zip")
```

Use the named R1.25 source ZIP on the release page for the Windows metadata correction. The original Git tag and GitHub-generated source archives retain the initial R1.25 snapshot.

## Local tests and GitHub drafts

For internal builds use `-TestBuild` on the rebuild and verification scripts. Only upload a test build on explicit request. Use a separate tag such as `R1.26-test.1` for a test of build R1.26. It must be a pre-release and must never replace Latest.

For new releases, run Publish-MeridianDraft.ps1 with the build tag, release tag, executable folder and all Windows ZIPs. The default is a local check that returns the proposed GitHub flags. With explicit approval to publish, supply a process-scoped GH_TOKEN and add `-Publish` to verify the uploaded assets and publish the existing draft. Use `-TestBuild` for a test draft. This sets prerelease to true and make_latest to false and checks that the prior stable release is still Latest. Stable builds require identical build and release tags. In-place corrections use the existing release separately.

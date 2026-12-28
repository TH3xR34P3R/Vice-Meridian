# Optional ReShade and RenoDX setup for Windows

You can play without neural rendering. Vice Meridian installs this feature from local files. The Full and Update ZIPs contain the game shader replacements. The DLSS-Nexus kit is a separate download.

## Before you start

Use a trusted copy of the matching DLSS-Nexus package for ReShade and RenoDX, or a backup of a working installation. The standard ReShade installer alone lacks the add-on, preset and runtime. Check the filenames and SHA-256 values below before using files from another build.

**Using MFG?** The launcher shares the unsigned nvngx_dlssnr.dll at %LOCALAPPDATA%\DLSS5-NR\runtime. Other RenoDX games on the same Windows account can load it. Only proceed if you trust the files and accept this shared location.

## If the launcher asks for a paired core

Open Settings > Graphics and scroll to Neural rendering. Close the game first. Choose **Use local ViceMeridianCore.exe** to select the core beside the launcher. This changes the saved core selection. If the file is missing, extract the entire Full ZIP into a new folder and open the launcher there.

On an older launcher showing “Select the paired local core”, open **Settings > Launcher > Folders**, click **Browse** on the core row and select **ViceMeridianCore.exe** from the same folder as **Vice Meridian.exe**. Then return to **Settings > Graphics**. If you keep several installations, repeat this step whenever you switch folders. Do not select the game executable or the launcher itself.

## Install

1. Close the game. Open Vice Meridian and make sure the selected core is ViceMeridianCore.exe beside the launcher.
2. Extract the kit to a separate folder. Keep the Shaders, include and Textures subfolders in place. If you extract several archives, combine their contents to match the layout below.
3. Open Settings > Graphics and scroll to Neural rendering > ReShade. Click Install ReShade from folder.
4. Choose the folder where you can see dxgi.dll, renodx-dlss5.addon64, DLSS-Nexus.ini and reshade-shaders together. In the example below, select DLSS-Nexus. If the ZIP extracted into two nested DLSS-Nexus folders, select the inner one.
5. Wait for “Installation verified”. Start the game and press Home to open ReShade. Check the RenoDX controls. With MFG installed, use MFG for frame generation and RenoDX for neural rendering.

## Folder layout

The following list covers a clean installation. The launcher can reuse a matching installed file, including a shared nvngx_dlssnr.dll.

```text
DLSS-Nexus/
    dxgi.dll
    renodx-dlss5.addon64
    DLSS-Nexus.ini
    reshade-shaders/Shaders/DLSS5_Feed.fx
    reshade-shaders/Shaders/DrawText.fxh
    reshade-shaders/Shaders/include/lumenite_Compute.fxh
    reshade-shaders/Shaders/include/lumenite_Helpers.fxh
    reshade-shaders/Shaders/include/lumenite_Projections.fxh
    reshade-shaders/Shaders/lumenite_Kernel.fx
    reshade-shaders/Shaders/ReShade.fxh
    reshade-shaders/Shaders/ReShadeUI.fxh
    reshade-shaders/Textures/lumenite_bluenoise256.png
    nvngx_dlssnr.dll
```

## If setup stops

- **Missing file** — Check the extracted folder against the list above. Select the parent of reshade-shaders. Do not select the ZIP or the Shaders subfolder.
- **Version mismatch** — The launcher checks existing files first and preserves conflicting versions. Back up the existing installation, then use a clean Full installation and matching kit. A different shared runtime can still affect a clean install. Check other RenoDX games before changing it.
- **ReShade.ini has no RenoDX section** — Close the game and back up the existing ReShade.ini beside the launcher. Move it out of the folder and retry to let the launcher create its default configuration. Keep your backup for any custom effects.
- **Already installed** — Use Verify or repair from folder. The launcher creates the Natural Realism - 2 Pass preset if missing and preserves edits to an existing copy.

## Expected SHA-256 values

In PowerShell, run `Get-FileHash -Algorithm SHA256 .\dxgi.dll` from the extracted folder. Substitute any other relative path below to check that file.

```text
df86e94e6ed75c8cc19866a33064ca6467e6122f8bcdb595f8d234241540852b  dxgi.dll
79871879324053d49931a9f8c1865fcb83e8146df4a56b146d7a8a14cc7e70fe  renodx-dlss5.addon64
cec13e2ade5436c6ec705322d4c32b7f83d5807b781a1d55397fc8cbc89e4238  DLSS-Nexus.ini
c4ba1610df8e1593faa7c203d6d0517058d3a8ecf2dfda18ca67849844391456  reshade-shaders/Shaders/DLSS5_Feed.fx
b79cc4dfb3e98bcf4c06193d00ea7631d74f467f73a4deeeee13e71336d3e680  reshade-shaders/Shaders/DrawText.fxh
736e3f39fc0c48a405c4d10b0d158502009db940e2673ff778e6b919d3c1a55f  reshade-shaders/Shaders/include/lumenite_Compute.fxh
8826d613944be27e14095982b20098fff6d45e91c7d4028473c2f5b784c80028  reshade-shaders/Shaders/include/lumenite_Helpers.fxh
709ec414649b74e573ca0f12a5ef25998d332238f7cab14a3d91053c8d388cab  reshade-shaders/Shaders/include/lumenite_Projections.fxh
463d2bada33fd3058383bc0273aba74df9d5f1db75fe13d8f305a22bf94526e3  reshade-shaders/Shaders/lumenite_Kernel.fx
6dabfbbaf968c3871905d2ea17f96572ff7b1cec01310b5d0e5252b66b30174f  reshade-shaders/Shaders/ReShade.fxh
78adf672df47460297eb9fe6dd238d2aafa24510b52b84feb1a745dff70eb901  reshade-shaders/Shaders/ReShadeUI.fxh
2ad9e5b0bd28ddff569dbd756a551fe8e681b67eb72a83bb027434e1be24122b  reshade-shaders/Textures/lumenite_bluenoise256.png
cdfa6c1ec784867182164c7836f324f087b5c9f374d0c9fe46f54999feabf3ed  nvngx_dlssnr.dll
```

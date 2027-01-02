param([string]$Tag = "R1.58", [switch]$TestBuild, [switch]$LocalPair)
$ErrorActionPreference="Stop"
$null=& "$PSScriptRoot/Set-MeridianVersion.ps1" -Tag $Tag -Check
if ($LocalPair) {
    if (!$TestBuild -or $Tag -notmatch '^R[0-9]+[.][0-9]+$') { throw 'Local pair requires a numeric test tag' }
    $tools=Join-Path $PSScriptRoot '../tools'
    $id=$Tag.Replace('.','')
    foreach ($phase in 'Core','Launcher') {
        & "$tools/Build-$phase-$id.ps1"
    }
    return
}
$archive=Join-Path $PSScriptRoot 'ViceMeridian\launcher\src-tauri\src\virage-v0.7.3-win-x64.zip'
if (!(Test-Path -LiteralPath $archive -PathType Leaf)) { throw 'Missing VIrage input. See BUILD.md.' }
if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne '157326c0b9a89ea5d6f0e2a7c1322a75779559e3c521ba218e2f1e714ef6be3d') { throw 'Unexpected VIrage SHA-256. See BUILD.md.' }
$root=$PSScriptRoot
$src="$root\ViceMeridian"
if(!(Test-Path $src)){$src="$root\vodka"}
$ErrorActionPreference='Stop'
$vc="$root\msvc\Contents\VC\Tools\MSVC\14.44.35207"
$inc="$root\sdk\c\Include\10.0.26100.0"
$lib="$root\sdk.x64\c"
$env:Path="$root\rust\bin;$vc\bin\Hostx64\x64;$root\sdk\c\bin\10.0.26100.0\x64;$env:Path"
$env:INCLUDE="$vc\include;$inc\ucrt;$inc\shared;$inc\um;$inc\winrt"
$env:LIB="$vc\lib\x64;$lib\ucrt\x64;$lib\um\x64"
$env:CARGO_HOME="$root\cargo"
$env:CARGO_TARGET_DIR="$root\target"
Set-Location $src
$channel=if($TestBuild){'test'}else{'release'}
$env:VODKA_BUILD_ID='meridian-'+$Tag.ToLowerInvariant().Replace('.','')+"-$channel-"+(Get-FileHash "$src\crates\larp-overlay\src\theme.rs").Hash.Substring(0,12)
Remove-Item Env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS -ErrorAction SilentlyContinue
if(Test-Path "$root\emit.rs"){
 rustc --edition=2021 "$root\emit.rs" -o "$root\emit.exe"
 if($LASTEXITCODE){throw 'Compiler helper failed'}
 $env:RUSTC_WRAPPER="$root\emit.exe"
}
$remap=@("--remap-path-prefix=$root=/build/meridian","--remap-path-prefix=$($root.Replace('\','/'))=/build/meridian")
$env:CARGO_ENCODED_RUSTFLAGS=(@("-C","target-cpu=x86-64-v3") + $remap) -join [char]31
$env:DXC="$root\sdk\c\bin\10.0.26100.0\x64\dxc.exe"
$env:CARGO_TARGET_DIR="$root\meridian-target"
cargo build --release --locked --offline -p larp --target x86_64-pc-windows-msvc
if($LASTEXITCODE){throw 'Core build failed'}
$core="$env:CARGO_TARGET_DIR\x86_64-pc-windows-msvc\release\ViceMeridianCore.exe"
$new=(Get-FileHash $core).Hash.ToLowerInvariant()
$len=(Get-Item $core).Length
Set-Location "$src\launcher\src-tauri"
$path=(Resolve-Path 'src\main.rs').Path
$s=[IO.File]::ReadAllText($path)
if(!$s.Contains('include_str!("meridian.sha256")')){throw 'Check launcher build identity implementation'}
[IO.File]::WriteAllText("$src\launcher\src-tauri\src\meridian.sha256",$new)
$env:CARGO_TARGET_DIR="$root\launcher-target"
$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS='16'
$env:CARGO_ENCODED_RUSTFLAGS=$remap -join [char]31
Remove-Item Env:RUSTC_WRAPPER -ErrorAction SilentlyContinue
cargo build --offline --release --locked -j 6
if($LASTEXITCODE){throw 'Launcher build failed'}
& "$root/Test-MeridianRelease.ps1" -Tag $Tag -TestBuild:$TestBuild -Launcher "$env:CARGO_TARGET_DIR\release\larp-launcher.exe" -Core $core
Write-Output "Core $core ($len bytes)"
Write-Output "Launcher $env:CARGO_TARGET_DIR\release\larp-launcher.exe"

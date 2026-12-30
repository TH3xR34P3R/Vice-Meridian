param([Parameter(Mandatory)][ValidatePattern('^R[1-9]\d*\.(0|[1-9]\d*)(\.[1-9]\d*)?$')][string]$Tag,[switch]$Check)
$ErrorActionPreference='Stop'
$parts=$Tag.Substring(1).Split('.')
foreach($part in $parts){if([int]$part -gt 65535){throw 'Windows version component exceeds 65535'}}
$version=if($parts.Count -eq 2){"$($Tag.Substring(1)).0"}else{$Tag.Substring(1)}
$dir=$PSScriptRoot
function Update-MeridianField($file,$pattern,$value) {
    $path=Join-Path $dir $file
    $s=[IO.File]::ReadAllText($path)
    $m=[regex]::Matches($s,$pattern)
    if($m.Count -ne 1){throw "Ambiguous version in $file"}
    $field=$m[0].Groups[1]
    if($field.Value -ceq $value){return}
    if($Check){throw "$file has $($field.Value), expected $value for $Tag"}
    [IO.File]::WriteAllText($path,$s.Remove($field.Index,$field.Length).Insert($field.Index,$value))
}
Update-MeridianField 'Rebuild-Meridian.ps1' '^param\(\[string\]\$Tag = "(R[\d.]+)"' $Tag
$dir=Join-Path $PSScriptRoot 'ViceMeridian'
foreach($item in @(@('apps/larp/Cargo.toml','Cargo.lock','larp'),@('launcher/src-tauri/Cargo.toml','launcher/src-tauri/Cargo.lock','larp-launcher'))){
    Update-MeridianField $item[0] '(?m)^version = "([^"]+)"' $version
    Update-MeridianField $item[1] ('(?m)^name = "'+$item[2]+'"\r?\nversion = "([^"]+)"') $version
}
foreach($f in 'launcher/package.json','launcher/src-tauri/tauri.conf.json'){
    Update-MeridianField $f '(?m)^  "version": "([^"]+)"' $version
}
$version

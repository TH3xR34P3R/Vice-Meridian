param(
    [Parameter(Mandatory)][string]$Tag,
    [Parameter(Mandatory)][string]$Launcher,
    [Parameter(Mandatory)][string]$Core,
    [switch]$TestBuild,
    [string[]]$Archive = @()
)
$ErrorActionPreference='Stop'
$version=& "$PSScriptRoot/Set-MeridianVersion.ps1" -Tag $Tag -Check
$hashes=@{}
foreach($item in @(@($Launcher,'Vice Meridian.exe','Vice Meridian'),@($Core,'ViceMeridianCore.exe','Vice Meridian Core'))){
    $path=(Resolve-Path -LiteralPath $item[0]).Path
    $name=$item[1]
    $v=[Diagnostics.FileVersionInfo]::GetVersionInfo($path)
    $fixedFile="$($v.FileMajorPart).$($v.FileMinorPart).$($v.FileBuildPart).$($v.FilePrivatePart)"
    $fixedProduct="$($v.ProductMajorPart).$($v.ProductMinorPart).$($v.ProductBuildPart).$($v.ProductPrivatePart)"
    if($v.FileVersion -ne $version -or $v.ProductVersion -ne $version -or
       $fixedFile -ne "$version.0" -or $fixedProduct -ne "$version.0" -or
       $v.FileDescription -cne $item[2] -or $v.ProductName -cne 'Vice Meridian' -or
       $v.CompanyName -cne 'Vice Meridian'){
        throw "$name has incorrect Windows metadata for $Tag. $v"
    }
    $hashes[$name]=(Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
    Write-Host "$name verified for $Tag (file $fixedFile, product $version)"
}
$bytes=[IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $Launcher).Path)
$image=[Text.Encoding]::ASCII.GetString($bytes)
$label=if($TestBuild){"Local $Tag test"}else{"Verified $Tag"}
$channel=if($TestBuild){'test'}else{'release'}
$prefix='meridian-'+$Tag.ToLowerInvariant().Replace('.','')+"-$channel-"
$coreImage=[Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $Core).Path))
$stamp=[regex]::Match($coreImage,'VODKA-BUILD-ID:('+[regex]::Escape($prefix)+'[A-Za-z0-9._-]+);')
if(!$stamp.Success -or !$image.Contains($stamp.Groups[1].Value) -or
   !$image.Contains($hashes['ViceMeridianCore.exe']) -or !$image.Contains($label) -or
   (!$TestBuild -and $image.Contains("Local $Tag test"))){
    throw "Launcher does not identify the matching $Tag core"
}
foreach($file in $Archive){
    $zip=[IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $file).Path)
    try{
        foreach($name in $hashes.Keys){
            $entries=@($zip.Entries | Where-Object FullName -eq $name)
            if($entries.Count -ne 1){throw "Expected one $name in $file"}
            $stream=$entries[0].Open()
            try{$digest=(Get-FileHash -InputStream $stream -Algorithm SHA256).Hash}finally{$stream.Dispose()}
            if($digest -ne $hashes[$name]){throw "Stale $name in $file"}
        }
    }finally{$zip.Dispose()}
}

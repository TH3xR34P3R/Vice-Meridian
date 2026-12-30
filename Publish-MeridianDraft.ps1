param(
    [Parameter(Mandatory)][string]$Tag,
    [Parameter(Mandatory)][string]$ReleaseTag,
    [Parameter(Mandatory)][string]$Pair,
    [Parameter(Mandatory)][string[]]$Archive,
    [switch]$TestBuild,
    [switch]$Publish
)
$ErrorActionPreference='Stop'
if($TestBuild){
    if($ReleaseTag -cnotmatch ('^'+[regex]::Escape($Tag)+'-test(?:[.-][0-9]+)?$')){
        throw 'A test requires a distinct release tag such as R1.26-test.1'
    }
}elseif($ReleaseTag -cne $Tag){throw 'A stable release must use the exact build tag'}
if(!$Archive.Count){throw 'Supply all Windows ZIPs'}
& "$PSScriptRoot/Test-MeridianRelease.ps1" -Tag $Tag -TestBuild:$TestBuild -Launcher "$Pair/Vice Meridian.exe" -Core "$Pair/ViceMeridianCore.exe" -Archive $Archive
$body=@{draft=$false;prerelease=[bool]$TestBuild;make_latest=if($TestBuild){'false'}else{'true'}}
if(!$Publish){return $body}
if(!$env:GH_TOKEN){throw 'Set GH_TOKEN for this process before publishing a verified draft'}
$headers=@{Authorization="Bearer $env:GH_TOKEN";Accept='application/vnd.github+json'}
$api='https://api.github.com/repos/TH3xR34P3R/Vice-Meridian/releases'
$draft=Invoke-RestMethod "${api}?per_page=100" -Headers $headers | ForEach-Object {$_} | Where-Object tag_name -ceq $ReleaseTag
if(!$draft.draft -or $draft.tag_name -cne $ReleaseTag){throw 'Only a matching existing draft can be published'}
foreach($file in $Archive){
    $name=Split-Path $file -Leaf
    $asset=@($draft.assets|Where-Object name -ceq $name)
    if($asset.Count -ne 1 -or $asset[0].digest -ne "sha256:$((Get-FileHash -LiteralPath $file).Hash)"){throw "Check uploaded $name"}
}
$before=(Invoke-RestMethod "$api/latest" -Headers $headers).id
$release=Invoke-RestMethod "$api/$($draft.id)" -Headers $headers -Method Patch -ContentType application/json -Body ($body|ConvertTo-Json)
if($release.draft -or $release.prerelease -ne [bool]$TestBuild){throw 'Unexpected GitHub publication state'}
$latest=(Invoke-RestMethod "$api/latest" -Headers $headers).id
if(($TestBuild -and $latest -ne $before) -or (!$TestBuild -and $latest -ne $release.id)){throw 'Check GitHub Latest release'}
$release.html_url

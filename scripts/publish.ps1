# Adds the installer, its signature and latest.json to the tag's GitHub release;
# creates the release when it was not made on the website. Run by release.yml.
param([Parameter(Mandatory)][string]$tag)
$ErrorActionPreference = "Stop"
$version = $tag.TrimStart("v")
$name = "CloudTide_${version}_x64-setup.exe"
$dir = Join-Path (Split-Path $PSScriptRoot -Parent) "target/release/bundle/nsis"
# Fails here when the tag and the version in Cargo.toml differ.
$signature = Get-Content (Join-Path $dir "$name.sig") -Raw
$file = @{ signature = $signature.Trim(); url = "https://github.com/$env:GITHUB_REPOSITORY/releases/download/$tag/$name" }
$notes = "Kurulum: CloudTide_*_x64-setup.exe dosyasını indirip çalıştırın. Kurulu sürümler kendiliğinden güncellenir."
$json = Join-Path $dir "latest.json"
[ordered]@{
    version   = $version
    notes     = $notes
    pub_date  = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    platforms = @{ "windows-x86_64" = $file; "windows-x86_64-nsis" = $file }
} | ConvertTo-Json -Depth 5 | Set-Content $json -Encoding utf8NoBOM
gh release view $tag *> $null
if ($LASTEXITCODE -ne 0) { gh release create $tag --verify-tag --title "CloudTide $tag" --notes $notes }
if ($LASTEXITCODE -ne 0) { throw "release could not be created" }
# latest.json last: installed copies look at it, and the installer has to be there by then.
foreach ($f in (Join-Path $dir $name), (Join-Path $dir "$name.sig"), $json) {
    gh release upload $tag $f --clobber
    if ($LASTEXITCODE -ne 0) { throw "upload failed: $f" }
}

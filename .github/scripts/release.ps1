param([switch]$Preflight)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$repository = $env:GITHUB_REPOSITORY
$tag = $env:GITHUB_REF_NAME
$version = (Get-Content src-tauri/tauri.conf.json -Raw | ConvertFrom-Json).version
if ($tag -notmatch '^v\d+\.\d+\.\d+$' -or $tag -ne "v$version") {
    throw 'The release tag must match the stable version in tauri.conf.json.'
}

function Get-PublicStableTags {
    gh api --paginate "repos/$repository/releases" --jq '.[] | select(.draft == false and .prerelease == false) | .tag_name'
}

$published = @(Get-PublicStableTags)
$newer = $published | Where-Object {
    $_ -match '^v\d+\.\d+\.\d+$' -and [version]$_.Substring(1) -gt [version]$version
}
if ($newer) { throw "A newer stable release already exists: $newer" }
if ($Preflight) { return }

$release = gh release view $tag --repo $repository --json assets,isDraft | ConvertFrom-Json
$assetNames = @($release.assets | Where-Object state -eq 'uploaded' | ForEach-Object name)
$installers = @($assetNames | Where-Object { $_ -match '\.(msi|exe)$' })
if ($installers.Count -ne 1 -or $installers[0] -notmatch '\.msi$') {
    throw 'Publish exactly one Windows installer, in MSI format.'
}
$directory = Join-Path $env:RUNNER_TEMP "orbit-release-$tag"
gh release download $tag --repo $repository --pattern 'latest.json' --dir $directory --clobber
$manifest = Get-Content (Join-Path $directory latest.json) -Raw | ConvertFrom-Json
$platforms = @($manifest.platforms.PSObject.Properties | Where-Object Name -Like 'windows-x86_64*')
if ($manifest.version -ne $version -or !$platforms.Count) {
    throw 'The updater manifest must match this release and include a Windows x64 installer.'
}
foreach ($platform in $platforms) {
    $update = $platform.Value
    $url = [uri]$update.url
    $prefix = "/$repository/releases/download/$tag/"
    if (!$update.signature -or $url.Scheme -ne 'https' -or $url.Host -ne 'github.com' -or
        !$url.AbsolutePath.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)) {
        throw "Invalid updater entry for $($platform.Name)."
    }
    $installer = [uri]::UnescapeDataString($url.Segments[-1])
    if ($assetNames -notcontains $installer -or $assetNames -notcontains "$installer.sig") {
        throw "The installer or signature is missing for $($platform.Name)."
    }
}

gh release edit $tag --repo $repository --draft=false --latest
$latest = gh api "repos/$repository/releases/latest" --jq '.tag_name'
if ($latest -ne $tag) { throw "Expected $tag as the public latest release." }

foreach ($oldTag in $published) {
    if ($oldTag -match '^v\d+\.\d+\.\d+$' -and [version]$oldTag.Substring(1) -lt [version]$version) {
        gh release edit $oldTag --repo $repository --draft
        $draft = gh release view $oldTag --repo $repository --json isDraft --jq '.isDraft'
        if ($draft -ne 'true') { throw "Could not retire $oldTag." }
    }
}

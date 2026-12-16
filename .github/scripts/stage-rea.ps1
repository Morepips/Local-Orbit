$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$cache = Join-Path $root 'work\rea-build-tools'
$runtime = Join-Path $root 'src-tauri\resources\rea-runtime'
$manifest = Join-Path $root 'src-tauri\rea'
New-Item -ItemType Directory -Path $cache, $runtime -Force | Out-Null

function Get-VerifiedArchive($Name, $Version, $Integrity) {
    $folder = Join-Path $cache $Name
    New-Item -ItemType Directory -Path $folder -Force | Out-Null
    $archive = Join-Path $folder "$Name-$Version.tgz"
    if (-not (Test-Path -LiteralPath $archive)) {
        $download = "$archive.download"
        Invoke-WebRequest -Uri "https://registry.npmjs.org/$Name/-/$Name-$Version.tgz" -OutFile $download -TimeoutSec 120
        Move-Item -LiteralPath $download -Destination $archive -Force
    }
    $digest = (Get-FileHash -LiteralPath $archive -Algorithm SHA512).Hash
    if ([Convert]::ToBase64String([Convert]::FromHexString($digest)) -cne $Integrity) {
        throw "Checksum mismatch for $Name $Version. Remove the cached archive and rebuild."
    }
    tar.exe -xzf $archive -C $folder
    Join-Path $folder 'package'
}

$nodeVersion = '24.22.3'
$node = Join-Path (Get-VerifiedArchive 'node-win-x64' $nodeVersion 'aqVwIzdna4CA6EcE1gE9waFVuXn4zbRtKjI9BbXvw0vXxHV3Fbs4TKIP5dK3nwmifhfZMarisx+qNWgGYouaMA==') 'bin\node.exe'
$npm = Join-Path (Get-VerifiedArchive 'npm' '11.21.3' '5Cf+jE+XctbhH/zjOOqXC+ity7eec/Tkk4Ql38tf6w+1htp2wYPHmE4c1R1Es3DY227Ac14+SLrlYJwkBicbTg==') 'bin\npm-cli.js'

$license = Join-Path $cache 'node-LICENSE'
if (-not (Test-Path -LiteralPath $license)) {
    Invoke-WebRequest -Uri "https://raw.githubusercontent.com/nodejs/node/v$nodeVersion/LICENSE" -OutFile $license -TimeoutSec 30
}
if ((Get-FileHash -LiteralPath $license).Hash -ne '5888DBB9A1D2B18F2C3E6C5F6AF1B39DE658372B402A0577B002777F14C62ACE') {
    throw 'The Node.js license file did not match the pinned digest.'
}

Copy-Item -LiteralPath (Join-Path $manifest 'package.json'), (Join-Path $manifest 'package-lock.json') -Destination $runtime
Copy-Item -LiteralPath $license -Destination (Join-Path $runtime 'Node-LICENSE.txt')
$oldCache = $env:npm_config_cache
$env:npm_config_cache = Join-Path $cache 'npm-cache'
Push-Location $runtime
try {
    & $node $npm ci --ignore-scripts --no-bin-links --omit=dev --no-audit --no-fund
    & $node (Join-Path $runtime 'node_modules\rea-agents\scripts\rea.mjs') --version
    Copy-Item -LiteralPath $node -Destination (Join-Path $runtime 'node.exe') -Force
} finally {
    Pop-Location
    $env:npm_config_cache = $oldCache
}

# Ship the standard library with the MSI. Keep licensing files alongside Python.
$pythonZip = Join-Path $cache 'python-3.14.11-embed-amd64.zip'
if (!(Test-Path -LiteralPath $pythonZip)) {
    Invoke-WebRequest 'https://www.python.org/ftp/python/3.14.11/python-3.14.11-embed-amd64.zip' -OutFile $pythonZip -TimeoutSec 120
}
if ((Get-FileHash -LiteralPath $pythonZip -Algorithm SHA256).Hash -ne '52B9775FE08EB7344068FB2EA161482CD78FDCCBBE921603271CD60AAAEC5964') {
    throw 'Python archive checksum mismatch'
}
$pythonDir = Join-Path $runtime 'python'
Expand-Archive -LiteralPath $pythonZip -DestinationPath $pythonDir -Force
# Normal CLI path handling allows sibling imports in project scripts.
Remove-Item -LiteralPath (Join-Path $pythonDir 'python314._pth') -Force
& (Join-Path $pythonDir 'python.exe') -c 'import unittest, heapq, json'

# Portable Git for the read-only Git tool and child shells on Windows x64.
$gitZip = Join-Path $cache 'MinGit-2.56.1.2-64-bit.zip'
if (!(Test-Path -LiteralPath $gitZip)) {
    Invoke-WebRequest "https://github.com/git-for-windows/git/releases/download/v2.56.1.windows.2/MinGit-2.56.1.2-64-bit.zip" -OutFile $gitZip -TimeoutSec 180
}
if ((Get-FileHash -LiteralPath $gitZip -Algorithm SHA256).Hash -ne 'e9a9cad9be796c049d2bf709aadb728d85615011675b8e0c67548bda66f30d28') {
    throw 'MinGit archive checksum mismatch'
}
$gitDir = Join-Path $runtime 'mingit'
Expand-Archive -LiteralPath $gitZip -DestinationPath $gitDir -Force
& (Join-Path $gitDir 'cmd/git.exe') --version

$ErrorActionPreference = 'Stop'

$projectRoot = Split-Path -Parent $PSCommandPath
$tauriRoot = Join-Path $projectRoot 'src-tauri'
$buildDir = Join-Path $tauriRoot 'target-user-build-v2'
$appPath = Join-Path $buildDir 'release\local-orbit.exe'

Push-Location $tauriRoot
try {
    cargo tauri build --no-bundle --config tauri.dev.conf.json -- --target-dir $buildDir
    if ($LASTEXITCODE -ne 0) {
        throw "Local Orbit build failed with exit code $LASTEXITCODE."
    }
}
finally {
    Pop-Location
}

if (-not (Test-Path -LiteralPath $appPath -PathType Leaf)) {
    throw "Build succeeded but the Local Orbit executable was not found at $appPath."
}

Start-Process -FilePath $appPath -WorkingDirectory (Split-Path -Parent $appPath)

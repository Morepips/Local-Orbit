$ErrorActionPreference = 'Stop'

$projectRoot = Split-Path -Parent $PSCommandPath
$tauriRoot = Join-Path $projectRoot 'src-tauri'
$buildDir = Join-Path $tauriRoot 'target-dev'
$appPath = Join-Path $buildDir 'release\local-orbit.exe'

& (Join-Path $projectRoot '.github/scripts/stage-rea.ps1')

Push-Location $tauriRoot
try {
    cargo tauri build --no-bundle --config tauri.dev.conf.json -- --target-dir $buildDir
    if ($LASTEXITCODE -ne 0) {
        throw "Orbit build failed with exit code $LASTEXITCODE."
    }
}
finally {
    Pop-Location
}

if (-not (Test-Path -LiteralPath $appPath -PathType Leaf)) {
    throw "Build succeeded but the Orbit executable was not found at $appPath."
}

Start-Process -FilePath $appPath -WorkingDirectory (Split-Path -Parent $appPath)

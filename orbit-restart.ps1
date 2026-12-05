$log = 'C:\dev\local-orbit\restart-result.txt'
"started $(Get-Date -Format s)" | Set-Content $log
Start-Sleep 3
Push-Location C:\dev\local-orbit\src-tauri
$t = cargo test --locked 2>&1 | Select-Object -Last 6
if ($LASTEXITCODE -ne 0) { Pop-Location; "TESTS FAILED, Orbit left running:`n$($t -join "`n")" | Add-Content $log; exit 1 }
Set-Content (Join-Path $env:TEMP 'orbit-resume.flag') 'resume'
 Get-Process local-orbit -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep 2
$b = cargo tauri build --no-bundle --config tauri.dev.conf.json -- --target-dir C:\dev\local-orbit\src-tauri\target-dev 2>&1 | Select-Object -Last 6
$code = $LASTEXITCODE
Pop-Location
$exe = 'C:\dev\local-orbit\src-tauri\target-dev\release\local-orbit.exe'
if ($code -ne 0) { "BUILD FAILED ($code):`n$($b -join "`n")" | Add-Content $log; exit 1 }
Start-Process -FilePath $exe -WorkingDirectory 'C:\dev\local-orbit\src-tauri\target-dev\release'
"OK: tests passed, rebuilt, relaunched $(Get-Date -Format s)" | Add-Content $log

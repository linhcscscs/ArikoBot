# Builds rust/capture (the local Windows Graphics Capture & screen recorder utility).
# Its audio/capture libraries need dlltool from MinGW, which vtcore does not.
#   tools/build-capture.ps1 [-Test]
param([switch]$Test)
$ErrorActionPreference = "Stop"
$rust = Join-Path (Split-Path $PSScriptRoot -Parent) "rust"
$cargo = "$env:USERPROFILE\.cargo\bin\cargo.exe"
if (-not (Get-Command dlltool.exe -ErrorAction SilentlyContinue)) {
    $mingw = Get-ChildItem "$env:LOCALAPPDATA\Microsoft\WinGet\Packages\BrechtSanders.WinLibs*\mingw64\bin" -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $mingw) { throw "MinGW is needed: winget install BrechtSanders.WinLibs.POSIX.UCRT" }
    $env:PATH = "$($mingw.FullName);$env:PATH"
}
Push-Location $rust
try {
    if ($Test) { & $cargo test --release -p capture --quiet } else { & $cargo build --release -p capture }
    if ($LASTEXITCODE) { throw "capture build failed" }
}
finally { Pop-Location }

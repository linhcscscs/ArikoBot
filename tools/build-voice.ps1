# Builds rust/voice (the voice changer engine). Its audio library needs dlltool from MinGW, which vtcore does not.
#   tools/build-voice.ps1 [-Test]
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
    if ($Test) { & $cargo test --release -p voice --quiet } else { & $cargo build --release -p voice }
    if ($LASTEXITCODE) { throw "voice build failed" }
}
finally { Pop-Location }

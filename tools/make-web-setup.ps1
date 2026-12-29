# Builds VideoTranslator-WebSetup.exe (downloads the latest release and installs it) with the C# compiler that ships with Windows,
# so the exe is tiny and runs on any Windows 10/11 as is. Output: the `installer` worktree when present, else dist/.
param([string]$Out)
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
if (-not $Out) {
    $inst = Join-Path (Split-Path $root -Parent) "VideoTranslator-installer"
    $Out = if (Test-Path $inst) { $inst } else { Join-Path $root "dist" }
}
New-Item -ItemType Directory -Force $Out | Out-Null
$csc = Join-Path $env:WINDIR "Microsoft.NET\Framework64\v4.0.30319\csc.exe"
$exe = Join-Path $Out "VideoTranslator-WebSetup.exe"
& $csc /nologo /target:winexe /platform:x64 /optimize+ /codepage:65001 "/win32icon:$root\assets\icon.ico" /r:System.Web.Extensions.dll /r:System.Windows.Forms.dll /r:System.Drawing.dll /r:System.Security.dll "/out:$exe" "$root\ArikoBot.WebSetup\WebSetup.cs"
if ($LASTEXITCODE) { throw "csc failed" }
"Built: $exe"

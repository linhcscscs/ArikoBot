# Builds the packaged program into dist/VideoTranslator: VideoTranslator.exe (self-contained, no .NET needed),
# wwwroot/, and python/ (wheel + requirements; the exe builds its own .venv from them on first run).
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
# Output goes to a sibling "VideoTranslator-build" folder when one exists (any folder of that name), else dist/.
$buildRepo = Join-Path (Split-Path $root -Parent) "VideoTranslator-build"
$out = if (Test-Path $buildRepo) { Join-Path $buildRepo "VideoTranslator" } else { Join-Path $root "dist\VideoTranslator" }
if (Test-Path $out) { Remove-Item $out -Recurse -Force }
dotnet publish "$root\ArikoBot.Web" -c Release -r win-x64 --self-contained true -o $out -p:OutputType=WinExe `
    -p:PublishSingleFile=true -p:EnableCompressionInSingleFile=true -p:IncludeNativeLibrariesForSelfExtract=true -p:DebugType=none
if ($LASTEXITCODE) { throw "dotnet publish failed" }
$py = Join-Path $out "python"; New-Item -ItemType Directory $py | Out-Null
$venvPy = Join-Path $root ".venv\Scripts\python.exe"; if (-not (Test-Path $venvPy)) { $venvPy = "python" }
& $venvPy -m pip wheel $root --no-deps -q -w $py
if ($LASTEXITCODE) { throw "wheel build failed" }
Get-ChildItem $root -Directory -Filter "build" -ErrorAction SilentlyContinue | Remove-Item -Recurse -Force
Copy-Item "$root\requirements.txt", "$root\requirements.lock" $py
Remove-Item "$out\web.config","$out\*.staticwebassets.endpoints.json" -ErrorAction SilentlyContinue
@"
Ariko Bot - dich video cuc bo (phu de, long tieng, dich chu tren video)

1. Can Python 3.10+ tren may (https://www.python.org/downloads/, tick "Add to PATH"). Khong can cai .NET.
2. Chay VideoTranslator.exe. Lan dau chuong trinh tu tao moi truong Python (.venv) va cai thu vien (vai GB, vai phut).
3. Trinh duyet tu mo http://127.0.0.1:5000 . Dung de dong chuong trinh.

Du lieu: data\  (job dang chay)   exports\  (file xuat theo export_dir)   models\  (giong Piper)
Doi cong: VideoTranslator.exe --urls http://127.0.0.1:8080
"@ | Set-Content -Encoding utf8 (Join-Path $out "README.txt")
"Built: $out"
Get-ChildItem $out -Recurse -File | Measure-Object Length -Sum | ForEach-Object { "{0:N1} MB, {1} files" -f ($_.Sum/1MB), $_.Count }

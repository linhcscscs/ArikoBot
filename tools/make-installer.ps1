# Builds the plug-and-play installer: ArikoBot-Setup.exe + payload.zip.001.. (app + its own Python with every library).
# Output: ../VideoTranslator-installer (git worktree of the `installer` branch) when present, else dist/installer.
# Needs: a working .venv (its libraries are copied) and the Python it was created from (its interpreter is copied).
param([string]$Version = "dev")   # the release tag (vX.Y.Z); the updater shows it
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
$repoParent = Split-Path $root -Parent
$out = if (Test-Path "$repoParent\VideoTranslator-installer") { "$repoParent\VideoTranslator-installer" } else { "$root\dist\installer" }
$stage = "$root\dist\stage"
$venvPy = "$root\.venv\Scripts\python.exe"
$home_ = (Get-Content "$root\.venv\pyvenv.cfg" | Where-Object { $_ -match '^home\s*=' }) -replace '^home\s*=\s*', ''
if (-not (Test-Path "$home_\python.exe")) { throw "Base Python not found: $home_" }

# publish-release.ps1 publishes only what was built from its own commit: written at the very end, so a run that failed leaves none
$built = "$root\dist\release-commit.txt"
if (Test-Path $built) { Remove-Item $built }
# a release names its commit: git must answer, or "no output" would pass for a clean tree. A dev build works without git
function Get-Source {
    if (-not (Get-Command git -ErrorAction SilentlyContinue)) { return $null }
    $c = git -C $root rev-parse HEAD; if ($LASTEXITCODE -or "$c" -notmatch '^[0-9a-f]{40}$') { return $null }
    $s = git -C $root status --porcelain; if ($LASTEXITCODE) { return $null }
    @{ Commit = "$c"; Dirty = [bool]$s }
}
$source = Get-Source
if ($Version -ne "dev") {
    if (-not $source) { throw "git is needed for a release (the commit it is built from), and it failed or is missing." }
    if ($source.Dirty) { throw "Uncommitted changes: a release is built from a commit. Commit them, then build again." }
}
# the Rust binaries carry source paths (panic messages): the build machine's user folder must not travel with them.
# Every cargo run below inherits this (vtcore.dll through dotnet publish, voice.exe through build-voice.ps1, ui-native.exe).
# Encoded (0x1f-separated), not RUSTFLAGS: a path with spaces would split. The last matching prefix wins, so the widest goes first
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$env:USERPROFILE=/home", "--remap-path-prefix=$cargoHome=/cargo", "--remap-path-prefix=$root=/src") -join [char]0x1f

function Use-SystemCa { $env:NODE_OPTIONS = "--use-system-ca"; cmd /c "node -e 0 >nul 2>&1"; if ($LASTEXITCODE) { Remove-Item Env:NODE_OPTIONS } }  # Node 22.14 refuses the option
# a release needs the Rust window: stop before the long build, not after it
$fxc = "$root\.tools\winsdk\x64\fxc.exe"
if ($Version -ne "dev" -and -not (Test-Path $fxc)) { throw "no $fxc : a release without the Rust window would leave 1.8's ui-native.exe against this server (docs/cai-dat-va-build.md)" }
# a release ships the UI built from frontend/src (CLAUDE.md): rebuild it, and stop if the committed output was stale
if ($Version -ne "dev") {
    Push-Location "$root\frontend"; Use-SystemCa
    try {
        if (-not (Test-Path "node_modules")) { npm.cmd ci --no-fund --no-audit; if ($LASTEXITCODE) { throw "npm ci failed (Node 20.19+ is needed on the release machine)" } }
        npm.cmd run build; if ($LASTEXITCODE) { throw "UI build failed" }
    } finally { Pop-Location; Remove-Item Env:NODE_OPTIONS -ErrorAction SilentlyContinue }
    $ui = git -C $root status --porcelain -- ArikoBot.Web/wwwroot arikobot/web
    if ($ui) { throw "The UI output differs from frontend/src (or is not committed). Commit it, then build again:`n$($ui -join "`n")" }
}

if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory $stage | Out-Null

# 1. the web app (single-file, self-contained)
dotnet publish "$root\ArikoBot.Web" -c Release -r win-x64 --self-contained true -o $stage -p:OutputType=WinExe `
    -p:PublishSingleFile=true -p:EnableCompressionInSingleFile=true -p:IncludeNativeLibrariesForSelfExtract=true -p:DebugType=none
if ($LASTEXITCODE) { throw "publish web failed" }
Remove-Item "$stage\web.config", "$stage\*.staticwebassets.endpoints.json" -ErrorAction SilentlyContinue
& "$PSScriptRoot\build-voice.ps1"   # the voice changer: its own optional module
Copy-Item "$root\rust\target\release\voice.exe" $stage
& "$PSScriptRoot\build-capture.ps1" # local WGC capture & recorder: its own optional module
if (Test-Path "$root\rust\target\release\capture.exe") { Copy-Item "$root\rust\target\release\capture.exe" $stage }
# the experimental Rust window: another optional module (needs MinGW and fxc.exe, see docs/cai-dat-va-build.md)
if (Test-Path $fxc) {
    $env:GPUI_FXC_PATH = $fxc
    $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:LOCALAPPDATA\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.UCRT_Microsoft.Winget.Source_8wekyb3d8bbwe\mingw64\bin;$env:PATH"
    Push-Location "$root\ui-native"
    try { cargo build --release --quiet; if ($LASTEXITCODE) { throw "Rust window build failed" } } finally { Pop-Location }
    Copy-Item "$root\ui-native\target\release\ui-native.exe" $stage
} else { Write-Warning "no $fxc : the package is built without the Rust window" }
# licences of the Rust crates linked into vtcore.dll, voice.exe, ui-native.exe: read offline from cargo metadata and the crates' own files
@'
import hashlib, json, re, subprocess, sys
from pathlib import Path
out, root, cargo = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3]
crates, texts = {}, {}
for ws, roots in (('rust', ('vtcore', 'voice', 'capture')), ('ui-native', ('ui-native',))):
    if ws == 'ui-native' and not (out.parent / 'ui-native.exe').exists(): continue  # built without the window: not shipped, its crates may not be fetched
    m = json.loads(subprocess.run([cargo, 'metadata', '--offline', '--format-version', '1', '--filter-platform', 'x86_64-pc-windows-gnu'], cwd=root / ws, capture_output=True, check=True).stdout)
    pk, nodes = {p['id']: p for p in m['packages']}, {n['id']: n for n in m['resolve']['nodes']}
    todo, seen = [i for i, p in pk.items() if p['name'] in roots and p['source'] is None], set()
    while todo:  # normal dependencies only: dev and build-only crates are not linked
        i = todo.pop()
        if i in seen: continue
        seen.add(i)
        todo += [d['pkg'] for d in nodes[i]['deps'] if any(k['kind'] is None for k in d['dep_kinds'])]
    for i in seen:
        p = pk[i]
        if p['source'] is None or (p['name'], p['version']) in crates: continue
        files = sorted(f for f in Path(p['manifest_path']).parent.iterdir() if f.is_file() and re.match(r'(licen[cs]e|copying|notice)', f.name, re.I))
        text = '\n\n'.join(f.read_text(encoding='utf-8', errors='replace').strip() for f in files)
        key = hashlib.sha256(text.encode()).hexdigest() if text else ''
        crates[p['name'], p['version']] = (p.get('license') or 'see its licence file', p.get('repository') or '', key)
        if text: texts.setdefault(key, (text, []))[1].append(p['name'] + ' ' + p['version'])
assert crates, 'no Rust crates found'
with out.open('w', encoding='utf-8', newline='\n') as f:
    f.write('Rust crates linked into vtcore.dll, voice.exe, capture.exe and ui-native.exe (cargo metadata, normal dependencies).\n\n')
    for (n, v), (lic, repo, key) in sorted(crates.items()):
        f.write(n + ' ' + v + '  ' + lic + '  ' + repo + ('' if key else '  (no licence file in the crate: the licence named here applies)') + '\n')
    for text, names in texts.values():  # one copy of each distinct text
        f.write('\n' + '=' * 72 + '\n' + ', '.join(sorted(names)) + '\n\n' + text + '\n')
print('THIRD-PARTY-RUST.txt:', len(crates), 'crates')
'@ | & $venvPy - "$stage\THIRD-PARTY-RUST.txt" $root "$env:USERPROFILE\.cargo\bin\cargo.exe"
if ($LASTEXITCODE) { throw "listing the Rust crates' licences failed (cargo metadata --offline)" }

# 2. python/ (marks the folder as a packaged app) + wheel
$py = "$stage\python"; New-Item -ItemType Directory $py | Out-Null
$whl = "$root\dist\wheel"; if (Test-Path $whl) { Remove-Item $whl -Recurse -Force }
& $venvPy -m pip wheel $root --no-deps -q -w $whl; if ($LASTEXITCODE) { throw "wheel failed" }
Copy-Item "$whl\*.whl" $py; Copy-Item "$root\requirements.txt" $py
& $venvPy "$PSScriptRoot\make_lock.py" "$py\requirements.lock"; if ($LASTEXITCODE) { throw "lock failed" }
Get-ChildItem $root -Directory -Filter build -ErrorAction SilentlyContinue | Remove-Item -Recurse -Force

# 3. python-rt/: interpreter + every installed library, relocatable (no venv, no system Python needed)
$rt = "$stage\python-rt"
robocopy $home_ $rt /E /XD Doc include libs tcl Scripts __pycache__ /XF *.pyc /NFL /NDL /NJH /NJS /NP | Out-Null
if ($LASTEXITCODE -ge 8) { throw "copying the base Python failed (robocopy $LASTEXITCODE)" }   # below 8: copied
robocopy "$root\.venv\Lib\site-packages" "$rt\Lib\site-packages" /E /XD __pycache__ __editable__* /XF *.pyc *.whl __editable__* /NFL /NDL /NJH /NJS /NP | Out-Null
if ($LASTEXITCODE -ge 8) { throw "copying site-packages failed (robocopy $LASTEXITCODE)" }
Get-ChildItem "$rt\Lib\site-packages" | Where-Object { $_.Name -like "arikobot*" -or $_.Name -like "videotranslator*" } | Remove-Item -Recurse -Force
# pip writes the time into videotranslator.exe: a fixed one, or the runtime module looks changed on every build
$env:SOURCE_DATE_EPOCH = '1797752014'
& "$rt\python.exe" -m pip install --no-deps --force-reinstall --no-warn-script-location -q (Get-ChildItem "$py\*.whl").FullName
if ($LASTEXITCODE) { throw "wheel install into python-rt failed" }
# the parts the app downloads when a page needs them (Modules.cs ocr, manga, separate, lama, torch) stay out of the base; same names as their Packages there
$parts = "easyocr imageio lazy-loader ninja scikit-image tifffile torchvision " +
    "manga-ocr fire fugashi jaconv kernels loguru pyperclip safetensors termcolor tomlkit transformers unidic-lite win32-setctime " +
    "regex typer rich shellingham markdown-it-py mdurl pygments " +
    "torch sympy mpmath networkx jinja2 markupsafe " +
    "demucs einops julius lameenc sphn " +
    "simple-lama-inpainting"
& "$rt\python.exe" -m pip uninstall -y -q --disable-pip-version-check @($parts -split ' ')
if ($LASTEXITCODE) { throw "leaving the downloadable parts out of python-rt failed" }
# 2.0: translation reads the Argos packs itself (translate_direct.py), so argostranslate and what only it needed (stanza, spaCy)
# leave the base, and with them torch and what only torch / transformers need: the parts that use them download them.
# requests (and urllib3, charset-normalizer, certifi) stay: rapidocr, the base text reader (ocr.py), imports it.
# Once Modules.cs has them in a part, they move from here to $parts above.
$gone = "argostranslate stanza spacy spacy-legacy spacy-loggers thinc blis srsly preshed cymem murmurhash catalogue confection wasabi weasel " +
    "cloudpathlib smart-open wrapt sacremoses minisbd emoji"
# without torch in the base, a torch part that does not bring it is broken: refuse to build until Modules.cs pins it
if (-not (Select-String -Path "$root\ArikoBot.Web\Modules.cs" -Pattern '"torch==' -Quiet)) { throw "Modules.cs: the torch parts must install torch (docs/ke-hoach-2.0.md F1)" }
& "$rt\python.exe" -m pip uninstall -y -q --disable-pip-version-check @($gone -split ' ')
if ($LASTEXITCODE) { throw "leaving argostranslate and torch out of python-rt failed" }
# one cv2 build (requirements.lock): a .venv may hold opencv-python too, and both write the same cv2 folder, so both go before headless comes back
$cv = (Select-String -Path "$py\requirements.lock" -Pattern '^opencv-python-headless==').Line
if (-not $cv) { throw "requirements.lock has no opencv-python-headless pin" }
& "$rt\python.exe" -m pip uninstall -y -q --disable-pip-version-check opencv-python opencv-python-headless
& "$rt\python.exe" -m pip install --no-deps --no-warn-script-location -q --disable-pip-version-check $cv
if ($LASTEXITCODE) { throw "reinstalling $cv into python-rt failed" }
& "$rt\python.exe" -c "import cv2, importlib.metadata as m; d = {x.metadata['Name'].lower() for x in m.distributions()}; assert 'opencv-python' not in d, d; print('cv2', cv2.__version__)"
if ($LASTEXITCODE) { throw "cv2 does not import from python-rt" }
# what the base (requirements.txt) must import without any downloadable part
& "$rt\python.exe" -c "import importlib.util as u, ctranslate2, sentencepiece, rapidocr, faster_whisper, av, yt_dlp, piper_tts, noisereduce, bidi.algorithm, comtypes.client, imageio_ffmpeg, truststore, arikobot.translate_direct, arikobot.cli, arikobot.ai_engines; assert u.find_spec('torch') is None, 'torch is still in the base'"
if ($LASTEXITCODE) { throw "the base does not import from python-rt, or torch is still in it" }
& "$rt\python.exe" -m pip check --disable-pip-version-check
if ($LASTEXITCODE) { throw "pip check: python-rt has missing or conflicting libraries (see above)" }

# every DLL the app needs travels with it (Visual C++ runtime, CUDA): nothing is taken from the target machine
& $venvPy "$PSScriptRoot\bundle_dlls.py" $stage
if ($LASTEXITCODE) { throw "some DLLs are missing from the package (see MISSING above)" }
# FriBiDi turns Pillow's text shaping on (Arabic, Hebrew, Hindi, Thai on pictures). Pillow loads it with plain LoadLibrary: it must sit next to python.exe
# (third_party/fribidi/NOTICE.txt: unmodified, LGPL, replaceable)
$fribidi = "$root\third_party\fribidi\libfribidi-0.dll"
if ((Get-FileHash $fribidi -Algorithm SHA256).Hash -ne "84930FD86A3B46B62794A3BBAFF21FBBAEAADE5FF7CDC70BE7F717AD29AF87ED") { throw "third_party/fribidi/libfribidi-0.dll is not the file in NOTICE.txt" }
Copy-Item $fribidi $rt
Copy-Item "$root\third_party\fribidi\COPYING" "$rt\libfribidi-COPYING.txt"; Copy-Item "$root\third_party\fribidi\NOTICE.txt" "$rt\libfribidi-NOTICE.txt"
& "$rt\python.exe" -c "from PIL import features; assert features.check('raqm'), 'raqm is off: libfribidi-0.dll not found'"
if ($LASTEXITCODE) { throw "text shaping (raqm) is not on in python-rt" }
# nothing of the build machine's paths in the package: .pyc files, the Scripts folder (every console script records its build path) and pip's records of source folders
Get-ChildItem $rt -Recurse -Directory -Filter __pycache__ | Remove-Item -Recurse -Force
Remove-Item "$rt\Scripts" -Recurse -Force -ErrorAction SilentlyContinue
Get-ChildItem "$rt\Lib\site-packages" -Recurse -Filter direct_url.json -ErrorAction SilentlyContinue | Remove-Item -Force -ErrorAction SilentlyContinue

# 3b. desktop-app/: the same app in its own window (Electron), without console windows
$electron = "$root\desktop\node_modules\electron"
if (-not (Test-Path "$electron\dist\electron.exe")) {
    Push-Location "$root\desktop"; Use-SystemCa
    try { npm.cmd ci --no-fund --no-audit; node "$electron\install.js"; if ($LASTEXITCODE) { throw "Electron download failed" } }
    finally { Pop-Location; Remove-Item Env:NODE_OPTIONS -ErrorAction SilentlyContinue }
}
$desk = "$stage\desktop-app"
Copy-Item "$electron\dist" $desk -Recurse
Rename-Item "$desk\electron.exe" "VideoTranslator Desktop.exe"
Remove-Item "$desk\resources\default_app.asar"
Get-ChildItem "$desk\locales" -Exclude vi.pak, en-US.pak | Remove-Item
New-Item -ItemType Directory "$desk\resources\app" | Out-Null
Copy-Item "$root\desktop\main.js", "$root\desktop\preload.js", "$root\desktop\overlay.js", "$root\desktop\package.json", "$root\assets\icon.ico", "$root\assets\splash.svg", "$root\assets\splash.html", "$root\assets\splash.js" "$desk\resources\app"

# 3c. Uninstall.exe: removes only what the installer put there
$csc = Join-Path $env:WINDIR "Microsoft.NET\Framework64\v4.0.30319\csc.exe"
& $csc /nologo /target:winexe /platform:x64 /optimize+ /codepage:65001 "/win32icon:$root\assets\icon.ico" /r:System.Windows.Forms.dll /r:Microsoft.CSharp.dll "/out:$stage\Uninstall.exe" "$root\ArikoBot.Uninstall\Uninstall.cs"
if ($LASTEXITCODE -or -not (Test-Path "$stage\Uninstall.exe")) { throw "uninstaller build failed (antivirus may have removed it)" }

@"
Ariko Bot - chay la dung, khong can cai them gi.
Cua so rieng: loi tat Ariko Bot (desktop-app\VideoTranslator Desktop.exe).
Trinh duyet: loi tat Ariko Bot (Web) = VideoTranslator.exe, mo http://127.0.0.1:5000
Lan dau dung moi ngon ngu/model co the tu tai model nho (Whisper/Argos/EasyOCR) - can mang mot lan.
Du lieu: data\   Xuat file: exports\   Go cai dat: Uninstall.exe (hoac Settings > Apps)
"@ | Set-Content -Encoding utf8 "$stage\README.txt"

# 3d. nothing of this machine (name, profile path, repo path) may leave it: scan the whole stage, refuse the build on any hit
& powershell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\scan-stage.ps1" -Stage $stage -Repo $root
if ($LASTEXITCODE) { throw "the stage holds paths or names of this machine (see the list above)" }

# 4. modules (app, ui, runtime, rust, desktop, gpu, voice, capture, native) with release.json, then the installer exe
& $venvPy "$PSScriptRoot\make_payload.py" $stage $out $Version
if ($LASTEXITCODE) { throw "payload failed" }
dotnet publish "$root\ArikoBot.Setup" -c Release -r win-x64 --self-contained true -o "$root\dist\setup" `
    -p:PublishSingleFile=true -p:EnableCompressionInSingleFile=true -p:IncludeNativeLibrariesForSelfExtract=true -p:DebugType=none
if ($LASTEXITCODE) { throw "publish setup failed" }
Copy-Item "$root\dist\setup\ArikoBot-Setup.exe" $out -Force
# Copy-Item keeps the old time if publish did not rewrite the exe: publish-release.ps1 wants it newer than release.json
(Get-Item "$out\ArikoBot-Setup.exe").LastWriteTime = Get-Date
if ($Version -ne "dev") {
    $now = Get-Source
    if (-not $now -or $now.Commit -ne $source.Commit -or $now.Dirty) { throw "The source changed while the installer was being built (or git failed): build again." }
    # with the output folder: publish-release.ps1 reads the installer worktree, which may not be where this run wrote
    "$Version $($source.Commit) $out" | Set-Content -Encoding utf8 $built
}
"Installer: $out"

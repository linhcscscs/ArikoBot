# Builds the whole project from a fresh clone: Python environment, React UI, ASP.NET app, tests.
#   powershell -ExecutionPolicy Bypass -File tools/build-all.ps1                 # environment + UI + app + tests
#   ... -SkipTests        do not run the tests
#   ... -UiTest           also drive the UI in headless Edge
#   ... -Graph            also install Graphify (.tools/graphify) and rebuild the code graph
#   ... -Package          also publish the packaged program (tools/build.ps1)
#   ... -Installer        also build the plug-and-play installer (tools/make-installer.ps1, about 20 minutes)
# Needs: Python 3.11+, .NET SDK 10, Node 20.19+. Publishing a release stays a separate, deliberate step (tools/publish-release.ps1).
param([switch]$SkipTests, [switch]$UiTest, [switch]$Graph, [switch]$Package, [switch]$Installer)
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

function Step($text) { Write-Host "`n=== $text ===" -ForegroundColor Cyan }
# native programs do not stop the script by themselves
function Run($exe) { & $exe @args; if ($LASTEXITCODE) { throw "$exe $($args -join ' ') failed (exit $LASTEXITCODE)" } }
# npm downloads trust the Windows certificate store (networks that inspect HTTPS); Node before 22.15 rejects the flag, so try it first
function Use-SystemCa { $env:NODE_OPTIONS = "--use-system-ca"; cmd /c "node -e 0 >nul 2>&1"; if ($LASTEXITCODE) { Remove-Item Env:NODE_OPTIONS } }

# tests that publish to a fake platform must not write the server's started-posts.json into this user's profile
$env:VideoTranslator__LocalStateDir = Join-Path ([IO.Path]::GetTempPath()) "vt-test-state"

Step "Checking tools"
foreach ($t in "python", "dotnet", "node", "npm") {
    if (-not (Get-Command $t -ErrorAction SilentlyContinue)) { throw "$t not found. Install Python 3.11+, .NET SDK 10 and Node 20.19+." }
}

Step "Python environment (.venv)"
$py = "$root\.venv\Scripts\python.exe"
if (-not (Test-Path $py)) { Run python -m venv "$root\.venv" }
# truststore: use the Windows certificate store (networks that inspect HTTPS), verification stays on
Run $py -m pip install --use-feature=truststore -q -r "$root\requirements.txt"
# installed without its dependencies on purpose: they pin versions that do not build on current Python
Run $py -m pip install --use-feature=truststore -q --no-deps simple-lama-inpainting==0.1.2

Step "React UI (frontend -> arikobot/web and wwwroot)"
# npm.cmd, not npm: npm.ps1 garbles arguments when called through a function
Use-SystemCa
Push-Location "$root\frontend"
try { Run npm.cmd ci --no-fund --no-audit; Run npm.cmd run build } finally { Pop-Location; Remove-Item Env:NODE_OPTIONS -ErrorAction SilentlyContinue }

Step "ASP.NET app"
Run dotnet build "$root\ArikoBot.Web" -nologo -v q
Run dotnet build "$root\ArikoBot.Setup" -nologo -v q

if (-not $SkipTests) {
    Step "Tests"
    Run $py -m unittest discover -s "$root\tests"
    Run node "$root\tests\segments_test.mjs"
    Run node "$root\tests\workflow_lib_test.mjs"
    foreach ($t in "accounts_lib_test", "bio_ledger_test", "calendar_test", "features_tree_test", "fonts_lib_test", "guide_pictures_test", "needs_test", "script_test", "thumbnail_lib_test", "videojob_test", "store_edit_lib_test", "prefs_unsent_lib_test", "prefs_session_lib_test") { Run node "$root\tests\$t.mjs" }
    Push-Location "$root\rust"; Run "$env:USERPROFILE\.cargo\bin\cargo.exe" test --release --quiet; Pop-Location
    & "$PSScriptRoot\build-voice.ps1" -Test
    & "$PSScriptRoot\build-voice.ps1"
    Run node "$root\tests\changer_test.js"
    Run node "$root\tests\no_speech_test.js"
    Run node "$root\tests\social_e2e.js"
    Run node "$root\tests\flows_e2e.js"
    Run node "$root\tests\features_e2e.js"
    Run node "$root\tests\watch_review_test.js"
    Run node "$root\tests\websetup_test.js"
    Run node "$root\tests\update_test.js"
    Run node "$root\tests\parts_after_update_test.js"
    Run node "$root\tests\agent_test.js"
    Run node "$root\tests\bots_test.js"
    Run node "$root\tests\bots_twin_test.js"
    Run node "$root\tests\bots_state_test.js"
    Run node "$root\tests\backup_test.js"
    foreach ($t in "backup_damaged_test", "backup_marks_test", "modules_file_test") { Run node "$root\tests\$t.js" }
    Run node "$root\tests\screen_test.js"
    Run node "$root\tests\voice_test.js"
    Run node "$root\tests\portal_test.js"
    Run node "$root\tests\wave64_test.js"
    Run node "$root\tests\i18n_test.mjs"
    # each starts the Debug build above on its own port (VT_BIN overrides); offline_test is left out: it asks PyPI, run it by hand
    foreach ($t in "migrate_test", "accounts_test", "address_test", "agent_actions_test", "calendar_test", "channels_test", "downloads_test", "estimate_test", "excel_test",
        "ledger_test", "metadata_test", "products_test", "productvideo_test", "sessions_test", "shorts_test", "sub_style_test", "stats_test", "thumbnail_test", "instances_test", "store_test", "triggers_test", "triggers_review_test", "damaged_files_test", "security_test", "social_add_test", "disk_full_test", "guard_review_test", "machines_test", "media_guard_test", "job_races_test", "library_test", "portal_races_test", "post_freeze_review_test", "rerun_review_test", "flows_again_test", "flows_post_twice_test", "source_gone_test", "folder_key_review_test", "hooks_key_test", "orphans_test", "youtube_schedule_test", "highlights_test", "vieneu_rust_test", "compose_test", "analyze_test") { Run node "$root\tests\$t.js" }
}
if ($UiTest) {
    Step "UI smoke test (headless Edge)"; Run node "$root\tests\ui_smoke.js"
    foreach ($t in "ui_pages_test", "ui_names_test", "ui_keys_test", "ui_tabs_test", "ui_translate_share_test", "ui_excel_test", "ui_layout_test", "ui_behaviour_test", "ui_contracts_test", "ui_glue_test", "ui_post_test", "ui_voice_test", "ui_sheet_test", "ui_substyle_test") { Step "UI test: $t"; Run node "$root\tests\$t.js" }
    Step "Desktop shell test (Electron)"
    Push-Location "$root\desktop"; Use-SystemCa
    try { Run npm.cmd ci --no-fund --no-audit; Run node node_modules\electron\install.js } finally { Pop-Location; Remove-Item Env:NODE_OPTIONS -ErrorAction SilentlyContinue }
    Run node "$root\tests\desktop_smoke.js"; Run node "$root\tests\desktop_join_test.js"
}

if ($Graph) {
    Step "Graphify code graph"
    $g = "$root\.tools\graphify"
    if (-not (Test-Path "$g\Scripts\graphify.exe")) {
        Run python -m venv $g
        Run "$g\Scripts\python.exe" -m pip install --use-feature=truststore -q "graphifyy==0.9.131"
    }
    Run "$g\Scripts\graphify.exe" update . # local parsing only, no AI calls
}
if ($Package) { Step "Packaged program"; & "$root\tools\build.ps1" }
if ($Installer) { Step "Installer"; & "$root\tools\make-installer.ps1" }

Step "Done"
Write-Host "Run the app:  dotnet run --project ArikoBot.Web   (http://localhost:5000)"

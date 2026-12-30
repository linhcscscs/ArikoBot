# Publishes the installer built by make-installer.ps1 as a GitHub Release (assets up to 2 GB each, not stored in git history).
# Needs the GitHub CLI, logged in once:  winget install GitHub.cli ; gh auth login
#   powershell -File tools/publish-release.ps1 -Tag v1.0.0            # create the release with the installer files
#   powershell -File tools/publish-release.ps1 -Tag v1.0.0 -PruneBranch   # afterwards: remove the big files from the `installer` branch (web installer and README stay)
param([Parameter(Mandatory)][string]$Tag, [switch]$PruneBranch, [string]$NotesFile, [string]$Title = "Ariko Bot $Tag", [string]$PublicRepo = "linhcscscs/ArikoBot")
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
$inst = Join-Path (Split-Path $root -Parent) "VideoTranslator-installer"
if (-not (Get-Command gh -ErrorAction SilentlyContinue)) { throw "GitHub CLI not found. Install: winget install GitHub.cli ; then: gh auth login" }
gh auth status | Out-Null; if ($LASTEXITCODE) { throw "Not logged in. Run: gh auth login" }
$assets = @(Get-ChildItem "$inst\ArikoBot-Setup.exe", "$inst\release.json", "$inst\*.zip.*" | ForEach-Object FullName)
if (-not $PruneBranch) {
    $release = Get-Content "$inst\release.json" -Raw | ConvertFrom-Json
    if ($release.version -ne $Tag) { throw "Installer was built as '$($release.version)'. Run: tools/make-installer.ps1 -Version $Tag" }
    # make-installer writes release.json, then the Setup exe: an older exe means that run stopped half way
    if ((Get-Item "$inst\ArikoBot-Setup.exe").LastWriteTime -lt (Get-Item "$inst\release.json").LastWriteTime) { throw "ArikoBot-Setup.exe is older than release.json: make-installer.ps1 did not finish. Run it again." }
    foreach ($m in $release.modules.PSObject.Properties) {
        $size = ($m.Value.files | ForEach-Object { (Get-Item "$inst\$_").Length } | Measure-Object -Sum).Sum
        if ($size -ne $m.Value.size) { throw "Module $($m.Name): its parts make $size bytes, release.json says $($m.Value.size). Run make-installer.ps1 again." }
    }
    # the release must name the commit it was built from: committed, pushed, and the tag (if any) on it
    if (git -C $root status --porcelain) { throw "Uncommitted changes: commit them, run make-installer.ps1 again, then publish." }
    $head = git -C $root rev-parse HEAD
    # make-installer.ps1 writes it last, after checking the source did not change while it built
    $built = if (Test-Path "$root\dist\release-commit.txt") { (Get-Content "$root\dist\release-commit.txt" -Raw).Trim() }
    if ($built -ne "$Tag $head $inst") { throw "The installer was built as '$built', not '$Tag $head $inst'. Run: tools/make-installer.ps1 -Version $Tag (with the VideoTranslator-installer worktree beside the repo)" }
    git -C $root fetch -q origin; if ($LASTEXITCODE) { throw "git fetch origin failed" }
    if (-not (git -C $root branch -r --contains $head)) { throw "HEAD $head is not on the remote yet: push it first." }
    $local = git -C $root rev-parse -q --verify "refs/tags/$Tag^{commit}"
    if ($local -and $local -ne $head) { throw "Local tag $Tag points at $local, not HEAD $head." }
    $remote = @(git -C $root ls-remote origin "refs/tags/$Tag" "refs/tags/$Tag^{}")   # an annotated tag: its ^{} line is the commit
    if ($LASTEXITCODE) { throw "git ls-remote origin failed" }
    $remote = if ($remote) { ($remote[-1] -split '\s+')[0] }
    if ($remote -and $remote -ne $head) { throw "Tag $Tag on the remote points at $remote, not HEAD $head." }
    $target = if ($remote) { @() } else { @("--target", $head) }   # no tag yet: GitHub creates it on this commit, not on the default branch
}
$commit = (git -C $root rev-parse --short HEAD)
$branch = (git -C $root rev-parse --abbrev-ref HEAD)

if (-not $PruneBranch) {
    $notes = @"
Plug-and-play Windows installer (no Python/.NET needed).

- **Standard Edition (Electron):** download ``ArikoBot-WebSetup.exe`` (or all required ``app``, ``ui``, ``runtime``, ``rust`` ``.zip.NNN`` + ``ArikoBot-Setup.exe`` + ``release.json``).
- **Rust Native Edition (GPUI + WGC Capture, lighter):** download ``ArikoBot-Rust-Setup.exe`` (installs ``rust`` + ``native`` + ``capture``, skips Electron ``desktop``).

Optional modules: ``desktop.zip.NNN`` (Electron window), ``native.zip.NNN`` (Rust GPUI window), ``capture.zip.NNN`` (local WGC screen capture), ``voice.zip.NNN`` (live voice changer), and ``gpu.zip.NNN`` (NVIDIA CUDA only).
Silent install: ``ArikoBot-Setup.exe /S /D=C:\target`` (add ``/RUST`` for Rust Native). Built from $branch $commit.
"@
    # Leak-prevention gate: verify public repo, installer branch, and staged release assets before creating a release
    & "$PSScriptRoot\public-gate.ps1" -CheckInstaller -Stage $inst -CheckPublicRemote -PublicRepo $PublicRepo
    if ($LASTEXITCODE) { throw "public-gate failed: refusing to publish release $Tag to $PublicRepo" }
    Push-Location $root   # gh takes the repository from the current folder
    try { $said = if ($NotesFile) { @("--notes-file", (Resolve-Path $NotesFile).Path) } else { @("--notes", $notes) }; gh release create $Tag -R $PublicRepo @assets @target --title $Title @said; if ($LASTEXITCODE) { throw "gh release create failed" } } finally { Pop-Location }
    "Release $Tag created. To slim the installer branch: -PruneBranch"
    return
}

# Only after the release exists: the big files leave the installer branch. Its README and web installer always point at the latest release.
Push-Location $inst
# every file about to leave the branch must be in the release, whole: a release that exists may still lack an upload
$online = @(gh release view $Tag -R $PublicRepo --json assets --jq '.assets[] | [.name, .size] | @tsv')   # no quotes: PowerShell 5 passes them to gh unescaped
if ($LASTEXITCODE) { Pop-Location; throw "Release $Tag does not exist yet." }
$lacking = @($assets | Get-Item | Where-Object { "$($_.Name)`t$($_.Length)" -notin $online } | ForEach-Object Name)
if ($lacking) { Pop-Location; throw "Release $Tag lacks these files or has them at another size: $($lacking -join ', '). Upload them again (gh release upload $Tag -R $PublicRepo --clobber ...), then prune." }
& "$PSScriptRoot\public-gate.ps1" -CheckInstaller -CheckPublicRemote -PublicRepo $PublicRepo
if ($LASTEXITCODE) { Pop-Location; throw "public-gate failed: refusing to push installer branch" }
git rm -q --ignore-unmatch ArikoBot-Setup.exe VideoTranslator-Setup.exe release.json *.zip.*
git commit -q -m "Installer moved to GitHub Releases: $Tag"; git push public installer
Pop-Location

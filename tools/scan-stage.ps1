# scan-stage.ps1 - last step before the installer: scan a staged release folder for this machine's
# personal data (user name, profile/OneDrive/repo/temp paths, computer name) and fail on any hit.
# Reports only, changes nothing. Prints needle NAMES, never their values.
# Usage: powershell -ExecutionPolicy Bypass -File scan-stage.ps1 -Stage dist\stage [-Extra "foo","bar"] [-Report scan.txt] [-Repo <root>]
# Exit code: 1 = hits found (or bad stage), 0 = clean.
param(
    [Parameter(Mandatory = $true)][string]$Stage,
    [string[]]$Extra = @(),
    [string]$Report,
    [string]$Repo
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem

if (-not (Test-Path -LiteralPath $Stage -PathType Container)) { Write-Host "Stage folder not found: $Stage"; exit 1 }
$Stage = (Resolve-Path -LiteralPath $Stage).ProviderPath.TrimEnd('\')

$lines = New-Object System.Collections.Generic.List[string]
function Out-Line([string]$s) { Write-Host $s; $lines.Add($s) }

# Repository root: -Repo, else the first folder holding .git above the stage, else above the current folder.
function Find-Repo([string]$from) {
    $d = $from
    while ($d) { if (Test-Path -LiteralPath (Join-Path $d '.git')) { return $d }; $d = Split-Path $d -Parent }
    return $null
}
if (-not $Repo) { $Repo = Find-Repo $Stage }
if (-not $Repo) { $Repo = Find-Repo (Get-Location).ProviderPath }

# --- needles (name -> value), taken from this machine at run time ---
$raw = New-Object System.Collections.Generic.List[object]
function Add-Needle([string]$name, [string]$value) { $raw.Add(@($name, $value)) }
Add-Needle 'USERNAME' $env:USERNAME
if ($env:USERPROFILE) { Add-Needle 'USERPROFILE_LEAF' (Split-Path $env:USERPROFILE -Leaf); Add-Needle 'USERPROFILE' $env:USERPROFILE }
Add-Needle 'COMPUTERNAME' $env:COMPUTERNAME
Add-Needle 'ONEDRIVE' $env:OneDrive
Add-Needle 'REPO' $Repo
Add-Needle 'TEMP' ([IO.Path]::GetTempPath())
$i = 0; foreach ($e in $Extra) { $i++; Add-Needle "EXTRA$i" $e }

$latin1 = [Text.Encoding]::GetEncoding(28591)   # 1 byte = 1 char, so byte offsets == string offsets
$needles = @{}       # name -> list of lowered Latin1 patterns (UTF-8 and UTF-16LE, \ / and \\ forms)
$seen = @{}
$maxLen = 1
foreach ($n in $raw) {
    $name = $n[0]; $v = [string]$n[1]
    if (-not $v) { continue }
    $v = $v.TrimEnd('\', '/')
    if ($v.Length -lt 4) { Out-Line "SKIP needle $name (shorter than 4 characters)"; continue }
    $key = $v.ToLowerInvariant()
    if ($seen.ContainsKey($key)) { Out-Line "SKIP needle $name (same value as $($seen[$key]))"; continue }
    $seen[$key] = $name
    $forms = @($v, $v.Replace('\', '/'), $v.Replace('\', '\\')) | Select-Object -Unique
    $pats = New-Object System.Collections.Generic.List[string]
    foreach ($f in $forms) {
        foreach ($enc in @([Text.Encoding]::UTF8, [Text.Encoding]::Unicode)) {
            $p = $latin1.GetString($enc.GetBytes($f)).ToLowerInvariant()
            if (-not $pats.Contains($p)) { $pats.Add($p) }
            if ($p.Length -gt $maxLen) { $maxLen = $p.Length }
        }
    }
    $needles[$name] = $pats
}
if ($needles.Count -eq 0) { Out-Line 'No needles to search for.'; exit 1 }
$overlap = $maxLen - 1
$chunk = 4MB

$script:files = 0; $script:bytes = 0L; $script:total = 0; $script:hitFiles = 0

# Counts needle hits in a stream, chunk by chunk; the tail of each chunk is kept so a hit across a border is found once.
function Scan-Stream([IO.Stream]$s) {
    $counts = @{}
    $buf = New-Object byte[] ($chunk + $overlap)
    $tail = 0
    while ($true) {
        $got = 0
        while ($got -lt $chunk) { $r = $s.Read($buf, $tail + $got, $chunk - $got); if ($r -le 0) { break }; $got += $r }
        if ($got -eq 0) { break }
        $script:bytes += $got
        $len = $tail + $got
        $text = $latin1.GetString($buf, 0, $len).ToLowerInvariant()
        foreach ($name in $needles.Keys) {
            foreach ($p in $needles[$name]) {
                $at = $text.IndexOf($p, [StringComparison]::Ordinal)
                while ($at -ge 0) {
                    if ($at + $p.Length -gt $tail) { $counts[$name] = 1 + [int]$counts[$name] }  # not already counted in the previous chunk
                    $at = $text.IndexOf($p, $at + 1, [StringComparison]::Ordinal)
                }
            }
        }
        $keep = [Math]::Min($overlap, $len)
        [Array]::Copy($buf, $len - $keep, $buf, 0, $keep)
        $tail = $keep
        if ($got -lt $chunk) { break }
    }
    return $counts
}

function Note([string]$label, $counts) {
    $script:files++
    if ($counts.Count -eq 0) { return }
    $sum = 0; $parts = @()
    foreach ($k in ($counts.Keys | Sort-Object)) { $parts += "$k=$($counts[$k])"; $sum += $counts[$k] }
    $script:total += $sum; $script:hitFiles++
    Out-Line ("HIT  {0}  {1}" -f $label, ($parts -join ' '))
}

function Test-Name([string]$entryName) {
    $counts = @{}
    $low = $entryName.ToLowerInvariant()
    foreach ($name in $needles.Keys) { foreach ($p in $needles[$name]) { if ($low.Contains($p)) { $counts[$name] = 1 + [int]$counts[$name] } } }
    return $counts
}

$zipExt = @('.zip', '.whl', '.nupkg')
function Scan-Zip([IO.Stream]$zs, [string]$label, [int]$depth) {
    try { $za = New-Object IO.Compression.ZipArchive($zs, [IO.Compression.ZipArchiveMode]::Read, $true) }
    catch { Out-Line "WARN $label is not a readable zip: $($_.Exception.Message)"; $script:total++; return }  # unopened = not proven clean
    try {
        foreach ($e in $za.Entries) {
            if ($e.FullName.EndsWith('/')) { continue }
            $el = "$label!$($e.FullName)"
            $nc = Test-Name $e.FullName
            if ($nc.Count) { $script:files--; Note "$el (entry name)" $nc }
            $isZip = $zipExt -contains [IO.Path]::GetExtension($e.FullName).ToLowerInvariant()
            if ($isZip -and $depth -lt 1) {
                # nested zip, one level deep: needs a seekable copy
                $ms = New-Object IO.MemoryStream
                $es = $e.Open(); try { $es.CopyTo($ms) } finally { $es.Dispose() }
                $ms.Position = 0; Note $el (Scan-Stream $ms)
                $ms.Position = 0; Scan-Zip $ms $el ($depth + 1); $ms.Dispose()
            } else {
                $es = $e.Open(); try { Note $el (Scan-Stream $es) } finally { $es.Dispose() }
            }
        }
    } finally { $za.Dispose() }
}

$sw = [Diagnostics.Stopwatch]::StartNew()
Out-Line ("Needles: " + (($needles.Keys | Sort-Object) -join ', '))
foreach ($f in (Get-ChildItem -LiteralPath $Stage -Recurse -File -Force)) {
    $rel = $f.FullName.Substring($Stage.Length + 1)
    $nc = Test-Name $rel
    if ($nc.Count) { $script:files--; Note "$rel (file name)" $nc }
    try {
        $fs = [IO.File]::Open($f.FullName, 'Open', 'Read', 'ReadWrite')
        try {
            Note $rel (Scan-Stream $fs)   # raw bytes, also for zips (stored entries, comments)
            if ($zipExt -contains $f.Extension.ToLowerInvariant()) { $fs.Position = 0; Scan-Zip $fs $rel 0 }
        } finally { $fs.Dispose() }
    } catch { Out-Line "WARN cannot read $rel : $($_.Exception.Message)"; $script:total++ }  # unread = not proven clean
}
$sw.Stop()
Out-Line ("Total hits: {0} in {1} file(s); scanned {2} files/entries, {3:N0} bytes, {4:N1} s" -f $script:total, $script:hitFiles, $script:files, $script:bytes, $sw.Elapsed.TotalSeconds)
if ($Report) { $lines | Out-File -LiteralPath $Report -Encoding utf8 }
if ($script:total -gt 0) { exit 1 } else { exit 0 }

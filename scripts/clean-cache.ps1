# Safe build-cache cleanup for rustyfiles (FolderPersonal).
# Reduces disk usage in target\ while EXCLUDING compiled dependency libraries
# (target\debug\deps, target\release\deps, target\*\build) so incremental rebuilds stay fast.

param(
    [switch]$IncludeDebugPdb,
    [switch]$DryRun
)

$ErrorActionPreference = "SilentlyContinue"
$repo = Split-Path -Parent $PSScriptRoot
$target = Join-Path $repo "target"

if (-not (Test-Path $target)) {
    Write-Host "No target\ directory found at $target." -ForegroundColor Yellow
    exit 0
}

function Get-DirBytes([string]$p) {
    if (-not (Test-Path $p)) { return 0 }
    (Get-ChildItem -LiteralPath $p -Recurse -File -Force | Measure-Object -Property Length -Sum).Sum
}

function Format-Bytes([double]$b) {
    if ($b -ge 1GB) { return "{0:N2} GB" -f ($b / 1GB) }
    if ($b -ge 1MB) { return "{0:N1} MB" -f ($b / 1MB) }
    if ($b -ge 1KB) { return "{0:N0} KB" -f ($b / 1KB) }
    return "{0:N0} B" -f $b
}

$totalFreed = 0L

function Clean-Path([string]$p, [string]$reason) {
    if (-not (Test-Path $p)) { return }
    $sz = Get-DirBytes $p
    if ($DryRun) {
        Write-Host "[DRY RUN] Would remove $p ($reason) — $(Format-Bytes $sz)" -ForegroundColor Cyan
    } else {
        Remove-Item -LiteralPath $p -Recurse -Force
        Write-Host "Removed $p ($reason) — $(Format-Bytes $sz)" -ForegroundColor Green
    }
    $script:totalFreed += $sz
}

# 1. Incremental compilation cache (safe; deps libraries stay intact)
Clean-Path (Join-Path $target "debug\incremental") "debug incremental cache"
Clean-Path (Join-Path $target "release\incremental") "release incremental cache"

# 2. Temporary cargo scratch folder
Clean-Path (Join-Path $target "tmp") "cargo temp folder"

# 3. Stale debug test binaries & temp artifacts in target\debug\examples or target\debug\.fingerprint older caches
Clean-Path (Join-Path $target "debug\examples") "debug examples"
Clean-Path (Join-Path $target "release\examples") "release examples"

# 4. Portable app runtime cache (if present next to binaries)
Clean-Path (Join-Path $target "debug\cache") "debug app runtime cache"
Clean-Path (Join-Path $target "release\cache") "release app runtime cache"

# 5. Optional: remove large debug PDB files (does not touch deps\)
if ($IncludeDebugPdb) {
    $pdbs = Get-ChildItem -LiteralPath (Join-Path $target "debug") -Filter "*.pdb" -File
    foreach ($f in $pdbs) {
        $sz = $f.Length
        if ($DryRun) {
            Write-Host "[DRY RUN] Would remove $($f.FullName) — $(Format-Bytes $sz)" -ForegroundColor Cyan
        } else {
            Remove-Item -LiteralPath $f.FullName -Force
            Write-Host "Removed $($f.FullName) — $(Format-Bytes $sz)" -ForegroundColor Green
        }
        $totalFreed += $sz
    }
}

Write-Host ""
Write-Host "Kept compiled dependency libraries intact:" -ForegroundColor DarkGray
Write-Host "  - target\debug\deps" -ForegroundColor DarkGray
Write-Host "  - target\release\deps" -ForegroundColor DarkGray
Write-Host "  - target\*\build" -ForegroundColor DarkGray
Write-Host ("Total {0}: {1}" -f ($(if ($DryRun) { "reclaimable" } else { "freed" }), (Format-Bytes $totalFreed))) -ForegroundColor Yellow

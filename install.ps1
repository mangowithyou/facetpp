# Facet++ Universal Windows Installer (PowerShell 5.1+ / PowerShell 7+)
param(
  [Parameter(ValueFromRemainingArguments = $true)]
  [string[]]$SetupArgs
)

$ErrorActionPreference = "Stop"
$RepoUrl = "https://github.com/mangowithyou/facetpp.git"
$SrcDir = if ($env:FACETPP_SRC) { $env:FACETPP_SRC } else { Join-Path $HOME ".facetpp-src" }

if ($PSScriptRoot -and (Test-Path (Join-Path $PSScriptRoot "setup.py")) -and (Test-Path (Join-Path $PSScriptRoot "crates\facetc"))) {
  $Root = $PSScriptRoot
} else {
  if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
    Write-Host "error: git is required. Install with: winget install Git.Git" -ForegroundColor Red
    exit 1
  }
  if (Test-Path (Join-Path $SrcDir ".git")) {
    git -C $SrcDir pull --ff-only
  } else {
    git clone --depth 1 $RepoUrl $SrcDir
  }
  $Root = $SrcDir
}

$Py = $null
foreach ($cand in @("py", "python3", "python")) {
  if (Get-Command $cand -ErrorAction SilentlyContinue) {
    try {
      if ($cand -eq "py") {
        & py -3 -c "import sys; raise SystemExit(0 if sys.version_info[0]>=3 else 1)" 2>$null
      } else {
        & $cand -c "import sys; raise SystemExit(0 if sys.version_info[0]>=3 else 1)" 2>$null
      }
      if ($LASTEXITCODE -eq 0) {
        $Py = $cand
        break
      }
    } catch {}
  }
}
if (-not $Py) {
  Write-Host "error: Python 3 is required. Install with: winget install Python.Python.3.12" -ForegroundColor Red
  exit 1
}

if ($Py -eq "py") {
  & py -3 (Join-Path $Root "setup.py") @SetupArgs
} else {
  & $Py (Join-Path $Root "setup.py") @SetupArgs
}
exit $LASTEXITCODE

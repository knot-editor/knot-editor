# Builds the release editor and console launcher for a version and archives
# them with a checksum. The zip holds a Knot folder with the GUI editor at
# Knot\knot.exe and the launcher at Knot\bin\knot.exe, so putting Knot\bin on
# PATH makes `knot` the console launcher.
param(
    [Parameter(Mandatory = $true)][string]$Version
)
$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $repoRoot

# The version is compiled into the editor.
$env:KNOT_VERSION = $Version
cargo build --locked --release -p knot-app -p knot-cli
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$arch = switch ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture) {
    'Arm64' { 'arm64' }
    default { 'x86_64' }
}
$dist = Join-Path $repoRoot 'dist'
$staging = Join-Path $dist 'windows'
$knot = Join-Path $staging 'Knot'
$archive = "Knot-$Version-windows-$arch.zip"

if (Test-Path $staging) { Remove-Item -Recurse -Force $staging }
New-Item -ItemType Directory -Force (Join-Path $knot 'bin') | Out-Null
Copy-Item 'target\release\knot.exe' (Join-Path $knot 'knot.exe')
Copy-Item 'target\release\knot-cli.exe' (Join-Path $knot 'bin\knot.exe')

Remove-Item -Force -ErrorAction SilentlyContinue (Join-Path $dist $archive), (Join-Path $dist "$archive.sha256")
# Windows' own bsdtar writes zips; a Git tar earlier on PATH cannot.
& (Join-Path $env:SystemRoot 'System32\tar.exe') -a -c -f (Join-Path $dist $archive) -C $staging Knot
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Remove-Item -Recurse -Force $staging

$hash = (Get-FileHash -Algorithm SHA256 (Join-Path $dist $archive)).Hash.ToLowerInvariant()
Set-Content -Encoding ascii -NoNewline -Path (Join-Path $dist "$archive.sha256") -Value "$hash  $archive`n"

Join-Path $dist $archive

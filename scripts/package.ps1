# Package a ready-to-download release of Notepad for Windows.
#
# Produces dist/notepad-<version>-windows-x86_64.zip containing the release
# executable, the MIT license and this readme. The zip is the portable build;
# packaging/notepad.iss turns the same files into an install wizard
# (next/finish, Start Menu shortcuts, uninstaller) via Inno Setup.
#
# Usage:  powershell -ExecutionPolicy Bypass -File scripts/package.ps1

$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$version = (Select-String -Path (Join-Path $root "Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value

Write-Host "Building release..."
Push-Location $root
cargo build --release
if ($LASTEXITCODE -ne 0) { Pop-Location; exit 1 }
Pop-Location

$exe = Join-Path $root "target\release\notepad.exe"
if (-not (Test-Path $exe)) {
    Write-Error "Release executable not found at $exe"
}

$dist = Join-Path $root "dist"
New-Item -ItemType Directory -Force -Path $dist | Out-Null

$name = "notepad-$version-windows-x86_64"
$stage = Join-Path $dist $name
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force -Path $stage | Out-Null

Copy-Item $exe (Join-Path $stage "notepad.exe")
Copy-Item (Join-Path $root "LICENSE") (Join-Path $stage "LICENSE")
Copy-Item (Join-Path $root "README.md") (Join-Path $stage "README.md")

$zip = Join-Path $dist "$name.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path $stage -DestinationPath $zip -CompressionLevel Optimal
Remove-Item -Recurse -Force $stage

$size = [math]::Round((Get-Item $zip).Length / 1MB, 2)
Write-Host "Packaged $zip ($size MB)"

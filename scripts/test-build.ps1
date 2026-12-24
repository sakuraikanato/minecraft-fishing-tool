$ErrorActionPreference='Stop'
Set-Location (Split-Path -Parent $PSScriptRoot)
$target='x86_64-pc-windows-msvc'
cargo build --release --locked --target $target --target-dir target\test-build-current --features test-build
if ($LASTEXITCODE) {throw 'Test build failed'}
$binary = "target\test-build-current\$target\release\MinecraftFishingTool.exe"
Get-Item -LiteralPath $binary | Select-Object Name,Length,FullName

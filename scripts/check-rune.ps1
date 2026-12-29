# Offscreen only. No window enumeration, capture, input registration or config writes.
param([string]$TargetDir = 'target/rune-debug')
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path -Parent $PSScriptRoot)
$target = 'x86_64-pc-windows-msvc'
cargo build --locked --target $target --target-dir $TargetDir --features ui-check
if ($LASTEXITCODE) {throw 'UI build failed'}
$binary = Join-Path $TargetDir "$target/debug/MinecraftFishingTool.exe"
$previous = $env:FISHING_UI_VIEW
try {
    foreach ($view in 'main','settings','debug','range') {
        $env:FISHING_UI_VIEW = $view
        $image = "target/rune-$view.png"
        & $binary --snap $image --scale 1 --settle --tree "target/rune-$view.json"
        if ($LASTEXITCODE -or !(Test-Path -LiteralPath $image)) {throw "Render failed: $view"}
    }
} finally {
    $env:FISHING_UI_VIEW = $previous
}

# Offscreen only. No window enumeration, capture, input registration or config writes.
param([string]$TargetDir = 'target/rune-debug', [ValidateSet('1','1.25','1.5','2')][string]$Scale = '1')
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path -Parent $PSScriptRoot)
$target = 'x86_64-pc-windows-msvc'
cargo build --locked --target $target --target-dir $TargetDir --features ui-check
if ($LASTEXITCODE) {throw 'UI build failed'}
$binary = Join-Path $TargetDir "$target/debug/MinecraftFishingTool.exe"
$baseline = Get-Content -LiteralPath tests/ui-layout.json -Raw | ConvertFrom-Json
$suffix = if ($Scale -eq '1') {''} else {"-x$Scale"}
$previous = $env:FISHING_UI_VIEW
try {
    foreach ($view in 'main','settings','debug','range') {
        $env:FISHING_UI_VIEW = $view
        $image = "target/rune-$view$suffix.png"
        $tree = "target/rune-$view$suffix.json"
        & $binary --snap $image --scale $Scale --settle --tree $tree
        if ($LASTEXITCODE -or !(Test-Path -LiteralPath $image)) {throw "Render failed: $view"}
        $render = Get-Content -LiteralPath $tree -Raw -Encoding UTF8 | ConvertFrom-Json
        if ($render.warnings.Count -or ($render.viewport -join ',') -ne ($baseline.$view.size -join ',')) {
            throw "Unexpected viewport or layout warnings in $view"
        }
        foreach ($field in $baseline.$view.PSObject.Properties) {
            if ($field.Name -eq 'size') {continue}
            $item = @($render.elements | Where-Object {$_.key -eq $field.Name})
            if ($item.Count -ne 1) {throw "Missing or duplicate $view.$($field.Name)"}
            for ($i=0; $i -lt 4; $i++) {
                if ([math]::Abs($item[0].rect[$i] - $field.Value[$i]) -gt 0.5) {
                    throw "Unexpected bounds for $view.$($field.Name)"
                }
            }
        }
        Write-Host "$view layout verified at scale $Scale"
    }
} finally {
    $env:FISHING_UI_VIEW = $previous
}

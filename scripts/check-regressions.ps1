# Run after scripts/package.ps1. Never probe a running game or the user's config.
param([string]$TestLog)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path -Parent $PSScriptRoot)
$version = (Select-String -Path Cargo.toml -Pattern '^version = "([^"]+)"$').Matches[0].Groups[1].Value
if (!$TestLog) {
    $TestLog = "target/test-v$version.log"
    cargo test --locked --release -- --test-threads=1 | Tee-Object -FilePath $TestLog
    if ($LASTEXITCODE) {throw 'Test run failed'}
}
if (Select-String -Path $TestLog -Pattern 'test result: FAILED') {throw 'Failed tests in log'}
$passed = (Select-String -Path $TestLog -Pattern '^test (\S+) \.\.\. ok').Matches | ForEach-Object {$_.Groups[1].Value}
$expected = Get-Content -LiteralPath tests/baseline.txt
$missing = $expected | Where-Object {$_ -notin $passed}
if ($missing) {throw "Missing baseline tests: $missing"}
Write-Host "$($expected.Count) baseline checks passed"

$folder = New-Item -ItemType Directory -Path "target/verify-$version-$([guid]::NewGuid())"
Expand-Archive -LiteralPath "dist/MinecraftFishingTool-$version-win-x64.zip" -DestinationPath $folder.FullName
$exe = Join-Path $folder.FullName 'MinecraftFishingTool.exe'
if (@(Get-ChildItem -LiteralPath $folder.FullName -Force).Count -ne 1 -or
    (Get-FileHash $exe).Hash -ne (Get-FileHash "target/x86_64-pc-windows-msvc/release/MinecraftFishingTool.exe").Hash) {
    throw 'Archive contents do not match the release'
}
function Test-FishingCommand([string]$option, [int]$expectedExit = 0) {
    $probe = Start-Process -FilePath $exe -ArgumentList $option -WorkingDirectory $folder.FullName -WindowStyle Hidden -PassThru -Wait
    if ($probe.ExitCode -ne $expectedExit) {throw "$option returned $($probe.ExitCode)"}
}
Test-FishingCommand '--self-test'
Test-FishingCommand '--licenses'
Test-FishingCommand '--licenses'
$notices = Join-Path $folder.FullName 'FishingTool-Licenses.txt'
$export = [System.IO.File]::ReadAllText($notices).Replace("`r`n", "`n")
foreach ($source in 'assets/NOTICES.txt','assets/RUNE-NOTICES.txt') {
    $notice = [System.IO.File]::ReadAllText((Resolve-Path $source).Path).Replace("`r`n", "`n")
    if (!$export.Contains($notice)) {throw "Missing notices from $source"}
}
[System.IO.File]::WriteAllText($notices, 'existing')
Test-FishingCommand '--licenses' 1
if ([System.IO.File]::ReadAllText($notices) -ne 'existing') {throw 'Existing notices were overwritten'}
Test-FishingCommand '--init-config'
$config = Join-Path $folder.FullName 'config.json'
$settings = Get-Content -LiteralPath $config -Encoding UTF8 -Raw | ConvertFrom-Json
$utf8 = [System.Text.UTF8Encoding]::new($false)
foreach ($key in 'left_click','right_click','U') {
    $settings.use_key = $key
    $settings.ocr_interval_ms = 145
    $settings.timeouts_ms.bite = 42000
    [System.IO.File]::WriteAllText($config, ($settings | ConvertTo-Json -Depth 5), $utf8)
    $hash = (Get-FileHash $config).Hash
    Test-FishingCommand '--init-config'
    if ((Get-FileHash $config).Hash -ne $hash) {throw 'Unexpected config rewrite'}
}
[System.IO.File]::WriteAllText($config, '{"use_key":"invalid"}', $utf8)
Test-FishingCommand '--init-config' 1
if ([System.IO.File]::ReadAllText($config) -ne '{"use_key":"invalid"}') {throw 'Invalid config was overwritten'}
Write-Host "v$version extracted ZIP checks passed"

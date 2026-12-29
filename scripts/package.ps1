$ErrorActionPreference='Stop'
Set-Location (Split-Path -Parent $PSScriptRoot)
$target='x86_64-pc-windows-msvc'
cargo build --release --locked --target $target
if ($LASTEXITCODE) {throw 'Build failed'}
$version = (Select-String -Path Cargo.toml -Pattern '^version = "([^"]+)"$').Matches[0].Groups[1].Value
$exe='MinecraftFishingTool.exe'
$dist=New-Item -ItemType Directory -Path dist -Force
$current=Join-Path $dist.FullName $exe
$versionDir = New-Item -ItemType Directory -Path (Join-Path $dist.FullName $version) -Force
$binary = Join-Path $versionDir.FullName $exe
$archive=Join-Path $dist.FullName "MinecraftFishingTool-$version-win-x64.zip"
$built = "target\$target\release\$exe"
if (!(Test-Path -LiteralPath $binary) -or (Get-FileHash $binary).Hash -ne (Get-FileHash $built).Hash) {
    Copy-Item -LiteralPath $built -Destination $binary
}
$sevenZip = Join-Path $env:ProgramFiles '7-Zip\7z.exe'
if (Test-Path -LiteralPath $sevenZip) {
    # Standard ZIP/Deflate. Use a new file so an old archive cannot contribute entries.
    $temp = Join-Path $PWD "target/package-$([guid]::NewGuid()).zip"
    & $sevenZip a -tzip -mm=Deflate -mx=9 -mfb=258 -mpass=15 $temp $binary
    if ($LASTEXITCODE) {throw 'ZIP compression failed'}
    Move-Item -LiteralPath $temp -Destination $archive -Force
} else {
    Compress-Archive -LiteralPath $binary -DestinationPath $archive -CompressionLevel Optimal -Force
}
if ((Get-Item -LiteralPath $archive).Length -gt 19000000) {throw 'ZIP too large'}
if ((Get-Item -LiteralPath $archive).Length -gt 9000000) {Write-Warning 'ZIP exceeds 9 MB target'}
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip=[System.IO.Compression.ZipFile]::OpenRead($archive)
try {
    if($zip.Entries.Count -ne 1 -or $zip.Entries[0].FullName -ne $exe) {throw 'Unexpected archive contents'}
    $stream=$zip.Entries[0].Open()
    try {
        if((Get-FileHash -InputStream $stream).Hash -ne (Get-FileHash -LiteralPath $binary).Hash) {throw 'ZIP binary mismatch'}
    } finally {$stream.Dispose()}
} finally {$zip.Dispose()}
$probe=Start-Process -FilePath $binary -ArgumentList '--self-test' -WorkingDirectory (Split-Path -Parent $binary) -WindowStyle Hidden -PassThru -Wait
if ($probe.ExitCode -ne 0) {throw "Offline startup self-test failed: $($probe.ExitCode)"}
try {
    Copy-Item -LiteralPath $binary -Destination $current
} catch [System.IO.IOException] {
    if (($_.Exception.HResult -band 0xffff) -ne 32) {throw}
    Write-Warning "Current EXE in use. New build is available at $binary"
}
Get-Item -LiteralPath $binary,$archive | Select-Object Name,Length
Get-FileHash -LiteralPath $binary,$archive | Format-List Hash,Path

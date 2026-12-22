Set-StrictMode -Version latest
$ErrorActionPreference = 'Stop'

Write-Host -ForegroundColor Cyan "----- create windows64 msi package -----"

$project_dir = (Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$package_dir = "$project_dir\target\win-package"
$package_version = (Get-Content "$package_dir\version.txt" -Raw).Trim()
if ($package_version -notmatch '^(\d+\.\d+\.\d+)(?:-SNAPSHOT)?$') {
    throw "Unsupported MSI package version: $package_version"
}
$msi_version = $Matches[1]

$wix_version = '3.14.1.8722'
$candle = Get-Command candle.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
if (!$candle) {
    choco install --confirm --no-progress wixtoolset --version=3.14.1.20250415
    if ($LASTEXITCODE) { throw "WiX installation failed" }
    $wix_dir = [Environment]::GetEnvironmentVariable('WIX', 'Machine')
    if (!$wix_dir) { throw "WiX installation did not set the WIX environment variable" }
    $env:Path = "$(Join-Path $wix_dir 'bin');$env:Path"
    $candle = Get-Command candle.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
}
if (!$candle) { throw "WiX candle.exe was not found" }
$light = Join-Path (Split-Path -Parent $candle.Source) 'light.exe'
if (!(Test-Path $light -PathType Leaf)) { throw "WiX light.exe was not found next to candle.exe" }
foreach ($tool in @($candle.Source, $light)) {
    $actual_version = (Get-Item -LiteralPath $tool).VersionInfo.FileVersion
    if ($actual_version -ne $wix_version) {
        throw "Expected WiX $wix_version, but $tool has version $actual_version"
    }
}

$wixobj = "$package_dir\hurl.wixobj"
$msi = "$package_dir\hurl-$package_version-x86_64-pc-windows-msvc.msi"
& $candle.Source -nologo -arch x64 "-dVersion=$msi_version" "-dPackageDir=$package_dir" "-dProjectDir=$project_dir" -out $wixobj "$project_dir\bin\windows\hurl.wxs"
if ($LASTEXITCODE) { throw "WiX compilation failed" }
& $light -nologo -out $msi $wixobj
if ($LASTEXITCODE) { throw "MSI creation failed" }

param([string]$InstallDir)

Set-StrictMode -Version latest
$ErrorActionPreference = 'Stop'

Write-Host -ForegroundColor Cyan "----- test windows64 msi package -----"

$project_dir = (Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$package_version = (Get-Content "$project_dir\target\win-package\version.txt" -Raw).Trim()
$msi = "$project_dir\target\win-package\hurl-$package_version-x86_64-pc-windows-msvc.msi"
$arguments = "/i `"$msi`" /qn /norestart"
if ($InstallDir) {
    $install_dir = $InstallDir.TrimEnd('\')
    $arguments += " INSTALLFOLDER=`"$install_dir`""
} else {
    $install_dir = "$env:ProgramFiles\hurl"
}
$result = Start-Process msiexec.exe -ArgumentList $arguments -Wait -PassThru
if ($result.ExitCode -ne 0) { throw "msiexec /i failed with exit code $($result.ExitCode)" }

$machine_path = [Environment]::GetEnvironmentVariable('Path', 'Machine')
$user_path = [Environment]::GetEnvironmentVariable('Path', 'User')
$path_entries = @($machine_path -split ';' | Where-Object { $_.TrimEnd('\') -ieq $install_dir })
$files = @(
    'hurl.exe', 'hurlfmt.exe', 'iconv-2.dll', 'libxml2.dll', 'libz.dll',
    'libcurl.dll', 'nghttp2.dll', 'version.txt', 'README.md', 'CHANGELOG.md',
    'LICENSE', 'completions\_hurl.ps1', 'completions\_hurlfmt.ps1'
)
if ($path_entries.Count -ne 1) { throw "MSI did not add $install_dir exactly once to the machine PATH" }
foreach ($file in $files) {
    if (!(Test-Path "$install_dir\$file" -PathType Leaf)) { throw "MSI did not install $file" }
}
$env:Path = "$install_dir;$machine_path;$user_path"
foreach ($command in @('hurl', 'hurlfmt')) {
    if ((Get-Command $command).Source -ine "$install_dir\$command.exe") {
        throw "$command was not resolved from the MSI installation"
    }
    & $command --version
    if ($LASTEXITCODE) { throw "$command failed" }
}

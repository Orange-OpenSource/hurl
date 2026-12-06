Set-StrictMode -Version latest
$ErrorActionPreference = 'Stop'

write-host -foregroundcolor Cyan "----- unit tests  -----"

# link libs
$actual_path=$env:Path
$vcpkg_dir=(Split-Path -Parent (Get-Command vcpkg).Source) -replace '\\','/'
$triplet = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'arm64-windows' } else { 'x64-windows' }
$lib_dir="$vcpkg_dir/installed/$triplet/bin"
$env:VCPKGRS_DYNAMIC=1
$env:BINDGEN_EXTRA_CLANG_ARGS="-I$vcpkg_dir/installed/$triplet/include/libxml2 -v"
$env:Path="$lib_dir" + ";" + "$actual_path"

# execute test units
cargo test --release --tests
if ($LASTEXITCODE) { Throw }


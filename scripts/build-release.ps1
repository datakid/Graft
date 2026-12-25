$ErrorActionPreference = "Stop"

$root = (Get-Location).Path
$flags = @(
    "-C", "link-arg=/Brepro",
    "-C", "link-arg=/PDBALTPATH:%_PDB%",
    "--remap-path-prefix=$root=."
)
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f
cargo build --release --locked -p graft-cli
if ($LASTEXITCODE -ne 0) { throw "release build in $root failed" }
$helper = Join-Path $root "target\stable_ids.exe"
rustc --edition 2021 -O crates/graft-gui/tools/stable_ids.rs -o $helper
if ($LASTEXITCODE -ne 0) { throw "the build helper did not compile in $root" }
$env:RUSTC_WRAPPER = $helper
cargo build --release --locked --manifest-path crates/graft-gui/Cargo.toml
if ($LASTEXITCODE -ne 0) { throw "release build of graft-gui in $root failed" }
Remove-Item Env:RUSTC_WRAPPER
Remove-Item Env:CARGO_ENCODED_RUSTFLAGS

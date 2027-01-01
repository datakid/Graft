$ErrorActionPreference = "Stop"

$root = (Get-Location).Path
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME ".cargo" }
$flags = @(
    "-C", "target-feature=+crt-static",
    "-C", "link-arg=/Brepro",
    "-C", "link-arg=/PDBALTPATH:%_PDB%",
    "--remap-path-prefix=$root=.",
    "--remap-path-prefix=$cargo=cargo"
)
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f
cargo build --release --locked -p graft-cli
if ($LASTEXITCODE -ne 0) { throw "release build in $root failed" }
cargo build --release --locked -p graft-gui
if ($LASTEXITCODE -ne 0) { throw "release build of graft-gui in $root failed" }
Remove-Item Env:CARGO_ENCODED_RUSTFLAGS

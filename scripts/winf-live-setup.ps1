$ErrorActionPreference = "Stop"

function New-LiveVhd([string]$Path, [int]$SizeMb, [bool]$Format, [string]$Letter) {
    $lines = @(
        "create vdisk file=`"$Path`" maximum=$SizeMb type=expandable",
        "select vdisk file=`"$Path`"",
        "attach vdisk"
    )
    if ($Format) {
        $lines += "create partition primary"
        $lines += "format fs=ntfs quick label=GRAFTLIVE"
        $lines += "assign letter=$Letter"
    }
    $script = Join-Path $env:RUNNER_TEMP ("diskpart-" + [IO.Path]::GetFileNameWithoutExtension($Path) + ".txt")
    Set-Content -Path $script -Value $lines -Encoding ascii
    diskpart /s $script
    if ($LASTEXITCODE -ne 0) { throw "diskpart failed for $Path" }
    $disk = Get-DiskImage -ImagePath $Path | Get-Disk
    return $disk
}

$main = Join-Path $env:RUNNER_TEMP "graft-live.vhd"
$spare = Join-Path $env:RUNNER_TEMP "graft-disposable.vhd"
$scratch = Join-Path $env:RUNNER_TEMP "graft-scratch.vhd"
$second = Join-Path $env:RUNNER_TEMP "graft-second.vhd"

$mainDisk = New-LiveVhd -Path $main -SizeMb 64 -Format $true -Letter "R"
$spareDisk = New-LiveVhd -Path $spare -SizeMb 64 -Format $false -Letter ""
$scratchDisk = New-LiveVhd -Path $scratch -SizeMb 64 -Format $true -Letter "S"
New-LiveVhd -Path $second -SizeMb 64 -Format $true -Letter "Q" | Out-Null

Add-Content -Path $env:GITHUB_ENV -Value "GRAFT_LIVE_VHD_LETTER=R"
Add-Content -Path $env:GITHUB_ENV -Value "GRAFT_LIVE_VHD_DISK=$($mainDisk.Number)"
Add-Content -Path $env:GITHUB_ENV -Value "GRAFT_LIVE_VHD_BYTES=$($mainDisk.Size)"
Add-Content -Path $env:GITHUB_ENV -Value "GRAFT_LIVE_VHD_DISPOSABLE_FILE=$spare"
Add-Content -Path $env:GITHUB_ENV -Value "GRAFT_LIVE_VHD_DISPOSABLE_DISK=$($spareDisk.Number)"
Add-Content -Path $env:GITHUB_ENV -Value "GRAFT_LIVE_VHD_SCRATCH_LETTER=S"
Add-Content -Path $env:GITHUB_ENV -Value "GRAFT_LIVE_VHD_SCRATCH_DISK=$($scratchDisk.Number)"
Add-Content -Path $env:GITHUB_ENV -Value "GRAFT_LIVE_VHD_SECOND_LETTER=Q"

$serial = [string]$mainDisk.SerialNumber
$info = "main disk=$($mainDisk.Number) bytes=$($mainDisk.Size) logical=$($mainDisk.LogicalSectorSize) physical=$($mainDisk.PhysicalSectorSize) serial=[$serial] bus=$($mainDisk.BusType) style=$($mainDisk.PartitionStyle); spare disk=$($spareDisk.Number) serial=[$($spareDisk.SerialNumber)]; scratch disk=$($scratchDisk.Number)"
Write-Host "::notice title=winf-live disks::$info"

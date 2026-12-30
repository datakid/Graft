param([string]$Letter)
$out = "$($Letter):\log"
New-Item -ItemType Directory -Force -Path $out | Out-Null

function Graft([string]$name, [string[]]$arguments) {
    Say "STEP $name"
    & C:\graft-test\graft.exe @arguments 2>&1 | ForEach-Object {
        $line = "$_"
        Add-Content -Path "$out\$name.txt" -Value $line
        Say "$name $line"
    }
    $code = $LASTEXITCODE
    Say "EXIT $name=$code"
    return $code
}

New-Item -ItemType Directory -Force -Path C:\graft-test\payload | Out-Null
$random = New-Object System.Random 7
$lines = foreach ($index in 1..24) {
    $bytes = New-Object byte[] (($index * 1048576) + $index)
    $random.NextBytes($bytes)
    $path = "C:\graft-test\payload\file$index.bin"
    [System.IO.File]::WriteAllBytes($path, $bytes)
    "$((Get-FileHash $path -Algorithm SHA256).Hash) $path"
}
Set-Content -Path C:\graft-test\payload.sha256 -Value $lines

Get-Disk | ForEach-Object { Say "DISK number=$($_.Number) size=$($_.Size) style=$($_.PartitionStyle) serial=$($_.SerialNumber)" }
$target = Get-Disk | Where-Object { $_.Size -eq 85899345920 } | Select-Object -First 1
if (-not $target) { Say "ERROR no destination disk"; return }
$number = "$($target.Number)"

$null = Graft "probe" @("probe", "--destination", $number)
$found = Get-Content "$out\probe.txt" | Where-Object { $_ -match "^\s+disk $number .*serial (.+)$" } | Select-Object -First 1
if (-not ($found -match "serial (.+)$")) { Say "ERROR no serial in the probe output"; return }
$serial = $Matches[1].Trim()
Say "SERIAL $serial"

$null = Graft "probe-all" @("probe")
$all = @(Get-Content "$out\probe-all.txt")
$ready = @($all -match "ready to be copied").Count
$usable = @($all -match "can be a destination").Count
Say "PROBEALL ready=$ready usable=$usable"

Add-Type -Namespace Graft -Name Raw -MemberDefinition '[DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] public static extern Microsoft.Win32.SafeHandles.SafeFileHandle CreateFile(string name, uint access, uint share, System.IntPtr security, uint disposition, uint flags, System.IntPtr template);'

function OemId([string]$path, [long]$offset) {
    $handle = [Graft.Raw]::CreateFile($path, [uint32]2147483648, 3, [IntPtr]::Zero, 3, 0, [IntPtr]::Zero)
    $stream = New-Object System.IO.FileStream($handle, [System.IO.FileAccess]::Read)
    $null = $stream.Seek($offset, "Begin")
    $bytes = New-Object byte[] 4096
    $null = $stream.Read($bytes, 0, 4096)
    $stream.Dispose()
    return [System.Text.Encoding]::ASCII.GetString($bytes, 3, 8).Trim()
}

function Read-Raw([int]$disk, [long]$offset, [int]$length) {
    $handle = [Graft.Raw]::CreateFile("\\.\PhysicalDrive$disk", [uint32]2147483648, 3, [IntPtr]::Zero, 3, 0, [IntPtr]::Zero)
    $stream = New-Object System.IO.FileStream($handle, [System.IO.FileAccess]::Read)
    $null = $stream.Seek($offset, "Begin")
    $bytes = New-Object byte[] $length
    $done = 0
    while ($done -lt $length) {
        $count = $stream.Read($bytes, $done, $length - $done)
        if ($count -le 0) { break }
        $done += $count
    }
    $stream.Dispose()
    return ,$bytes
}

function Compare-Partitions([int]$from, [int]$to) {
    $sha = [System.Security.Cryptography.SHA256]::Create()
    foreach ($part in Get-Partition -DiskNumber $to | Sort-Object Offset | Where-Object { $_.Size -gt 100MB -and $_.Size -lt 2GB -and $_.Offset -gt 1GB }) {
        $total = 0
        $sectors = @()
        for ($at = [long]0; $at -lt $part.Size; $at += 4MB) {
            $length = [int][Math]::Min([long]4MB, $part.Size - $at)
            $left = Read-Raw $from ($part.Offset + $at) $length
            $right = Read-Raw $to ($part.Offset + $at) $length
            if ([BitConverter]::ToString($sha.ComputeHash($left)) -eq [BitConverter]::ToString($sha.ComputeHash($right))) { continue }
            for ($i = 0; $i -lt $length; $i += 512) {
                if ([BitConverter]::ToString($left, $i, 512) -eq [BitConverter]::ToString($right, $i, 512)) { continue }
                $total++
                if ($sectors.Count -lt 40) {
                    $sector = ($at + $i) / 512
                    $sectors += $sector
                    if ($sectors.Count -le 4) {
                        $first = -1
                        $last = -1
                        for ($j = 0; $j -lt 512; $j++) { if ($left[$i + $j] -ne $right[$i + $j]) { if ($first -lt 0) { $first = $j }; $last = $j } }
                        $start = $first - ($first % 16)
                        Say "DIFFSECTOR partition=$($part.PartitionNumber) sector=$sector bytes=$first..$last"
                        Say "DIFFSOURCE $([BitConverter]::ToString($left, $i, 8)) at=$start $([BitConverter]::ToString($left, $i + $start, [Math]::Min(48, 512 - $start)))"
                        Say "DIFFCOPY   $([BitConverter]::ToString($right, $i, 8)) at=$start $([BitConverter]::ToString($right, $i + $start, [Math]::Min(48, 512 - $start)))"
                    }
                }
            }
        }
        $boot = Read-Raw $from $part.Offset 512
        $cluster = [BitConverter]::ToUInt16($boot, 11) * $boot[13]
        Say "DIFF partition=$($part.PartitionNumber) size=$($part.Size) sectors=$total mftsector=$([BitConverter]::ToInt64($boot, 48) * $cluster / 512) first=$($sectors -join ',')"
    }
}

$system = Get-Partition -DriveLetter C
$extra = New-Partition -DiskNumber $system.DiskNumber -UseMaximumSize -AssignDriveLetter
$spare = "$($extra.DriveLetter)"
$null = Format-Volume -DriveLetter $spare -FileSystem NTFS -Confirm:$false
$password = ConvertTo-SecureString ([guid]::NewGuid().ToString()) -AsPlainText -Force
$null = Enable-BitLocker -MountPoint "$($spare):" -PasswordProtector -Password $password -UsedSpaceOnly -SkipHardwareTest
foreach ($attempt in 1..60) {
    if ((Get-BitLockerVolume -MountPoint "$($spare):").VolumeStatus -eq "FullyEncrypted") { break }
    Start-Sleep -Seconds 5
}
Say "BITLOCKERSTATE $((Get-BitLockerVolume -MountPoint "$($spare):").VolumeStatus)"
$through = OemId "\\.\$($spare):" 0
$beneath = OemId "\\.\PhysicalDrive$($system.DiskNumber)" (Get-Partition -DriveLetter $spare).Offset
$code = @(Graft "bitlocker" @("plan", "--destination", $number))[-1]
$refused = [int]($code -eq 2 -and [bool](Select-String -Path "$out\bitlocker.txt" -Pattern "R08" -Quiet))
Say "BITLOCKER volume=$through disk=$beneath refused=$refused"
Remove-Partition -DriveLetter $spare -Confirm:$false

Initialize-Disk -Number $number -PartitionStyle GPT
$old = New-Partition -DiskNumber $number -Size 1GB
$null = $old | Format-Volume -FileSystem NTFS -NewFileSystemLabel "OLDDATA" -Confirm:$false
$left = @(Get-Partition -DiskNumber $number | Where-Object { $_.Type -eq "Basic" })
$lettered = @($left | Where-Object { [int]$_.DriveLetter -ne 0 })
Say "USEDDISK partitions=$($left.Count) letters=$($lettered.Count)"

$data = New-Partition -DiskNumber $system.DiskNumber -Size 800MB -DriveLetter R
$null = $data | Format-Volume -FileSystem NTFS -NewFileSystemLabel "GRAFTDATA" -Confirm:$false
New-Item -ItemType Directory -Force -Path R:\data | Out-Null
$lines = foreach ($index in 1..8) {
    $bytes = New-Object byte[] (($index * 1048576) + $index)
    $random.NextBytes($bytes)
    [System.IO.File]::WriteAllBytes("R:\data\file$index.bin", $bytes)
    "$((Get-FileHash "R:\data\file$index.bin" -Algorithm SHA256).Hash) data\file$index.bin"
}
Set-Content -Path C:\graft-test\data.sha256 -Value $lines

$vendors = @(
    @{ Label = "OEMTOOLS"; FileSystem = "FAT32"; Size = 300MB; Type = "{ebd0a0a2-b9e5-4433-87c0-68b6b72699c7}" },
    @{ Label = "OEMRESTORE"; FileSystem = "NTFS"; Size = 500MB; Type = "{de94bba4-06d1-4d40-a16a-bfd50179d6ac}" }
)
$lines = foreach ($vendor in $vendors) {
    $part = New-Partition -DiskNumber $system.DiskNumber -Size $vendor.Size -AssignDriveLetter
    $temporary = "$($part.DriveLetter)"
    $null = $part | Format-Volume -FileSystem $vendor.FileSystem -NewFileSystemLabel $vendor.Label -Confirm:$false
    $bytes = New-Object byte[] 3145729
    $random.NextBytes($bytes)
    [System.IO.File]::WriteAllBytes("$($temporary):\vendor.bin", $bytes)
    "$((Get-FileHash "$($temporary):\vendor.bin" -Algorithm SHA256).Hash) $($vendor.Label)"
    Remove-PartitionAccessPath -DiskNumber $system.DiskNumber -PartitionNumber $part.PartitionNumber -AccessPath "$($temporary):\"
    Set-Partition -DiskNumber $system.DiskNumber -PartitionNumber $part.PartitionNumber -GptType $vendor.Type -IsHidden $true -NoDefaultDriveLetter $true
}
Set-Content -Path C:\graft-test\vendor.sha256 -Value $lines
$layout = @(Get-Layout $system.DiskNumber)
Set-Content -Path C:\graft-test\layout.txt -Value $layout
$layout | ForEach-Object { Say "SOURCELAYOUT $_" }

reagentc.exe /info 2>&1 | ForEach-Object { if ("$_".Trim()) { Say "SOURCEWINRE $_" } }
$null = Graft "plan" @("plan", "--destination", $number)
$run = @(Graft "run" @("run", "--destination", $number, "--confirm-serial", $serial, "--confirm-destroy", "ERASE $serial", "--accept-warnings", $serial, "--evidence", "$($Letter):\evidence"))[-1]
$verify = -1
$record = Get-ChildItem "$($Letter):\evidence" -Recurse -Filter manifest.tsv -ErrorAction SilentlyContinue | Select-Object -First 1
if ($record) {
    $verify = @(Graft "verify" @("verify", "--evidence", $record.DirectoryName, "--destination", $number))[-1]
}
if ($verify -ne 0) { Compare-Partitions $system.DiskNumber $target.Number }
Copy-Item C:\graft-test\agent.log "$out\agent.log" -Force
Say "MIGRATED run=$run verify=$verify"

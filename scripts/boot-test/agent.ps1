. C:\graft-test\common.ps1
if (-not (Test-Path C:\graft-test\ready)) { exit 0 }
Say "AGENT started"
Start-Sleep -Seconds 60
$volume = Get-Volume | Where-Object { $_.FileSystemLabel -eq "GRAFTEV" } | Select-Object -First 1
try {
    if ($volume -and (Test-Path "$($volume.DriveLetter):\mode.txt")) {
        . C:\graft-test\migrate.ps1 -Letter $volume.DriveLetter
    } else {
        . C:\graft-test\boot.ps1
    }
} catch {
    Say "ERROR $_"
}
Stop-Machine

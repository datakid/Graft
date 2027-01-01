. C:\graft-test\common.ps1
if (-not (Test-Path C:\graft-test\ready)) { exit 0 }
Say "AGENT started"
Start-Sleep -Seconds 60
$volume = Get-Volume | Where-Object { $_.FileSystemLabel -eq "GRAFTEV" } | Select-Object -First 1
try {
    if ($volume -and (Test-Path "$($volume.DriveLetter):\mode.txt")) {
        if (Test-Path C:\graft-test\migrating) {
            Say "AGENT started again, the migration already ran"
        } else {
            Set-Content -Path C:\graft-test\migrating -Value migrating
            . C:\graft-test\migrate.ps1 -Letter $volume.DriveLetter
        }
        if (-not (Test-Path C:\graft-test\restarted)) {
            Set-Content -Path C:\graft-test\restarted -Value restarted
            Say "FORCED restart"
            shutdown.exe /r /t 5
            exit 0
        }
    } else {
        . C:\graft-test\boot.ps1
    }
} catch {
    Say "ERROR $_"
}
Stop-Machine

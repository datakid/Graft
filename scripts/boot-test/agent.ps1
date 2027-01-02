. C:\graft-test\common.ps1
if (-not (Test-Path C:\graft-test\ready)) { exit 0 }
Say "AGENT started"
Start-Sleep -Seconds 60
$volume = Get-Volume | Where-Object { $_.FileSystemLabel -eq "GRAFTEV" } | Select-Object -First 1
try {
    if ($volume -and (Test-Path "$($volume.DriveLetter):\mode.txt")) {
        if (Test-Path C:\graft-test\migrating) {
            Say "RESTARTED after the migration had started, not running it again"
            $events = Get-WinEvent -FilterHashtable @{ LogName = "System"; Id = 41, 1001, 1074, 6008 } -MaxEvents 8 -ErrorAction SilentlyContinue
            foreach ($record in $events) {
                if ($record.ProviderName -eq "Microsoft-Windows-WER-SystemErrorReporting") { Say "BUGCHECK" }
                Say "EVENT $($record.Id) $($record.ProviderName) $($record.Message -replace '\s+', ' ')"
            }
        } else {
            Set-Content -Path C:\graft-test\migrating -Value migrating
            . C:\graft-test\migrate.ps1 -Letter $volume.DriveLetter
        }
    } else {
        . C:\graft-test\boot.ps1
    }
} catch {
    Say "ERROR $_"
}
Stop-Machine

function Show([string]$tag, $lines) {
    foreach ($line in $lines) { if ("$line".Trim()) { Say "$tag $("$line".TrimEnd())" } }
}

function Show-State([string]$tag) {
    Show "$tag-INFO" (reagentc.exe /info 2>&1)
    Show "$tag-XML" (Get-Content C:\Windows\System32\Recovery\ReAgent.xml -ErrorAction SilentlyContinue)
    Show "$tag-BCD" (bcdedit.exe /enum all 2>&1)
}

function Offline-Probe {
    $disk = Get-Disk | Where-Object { $_.Size -eq 85899345920 } | Select-Object -First 1
    $parts = Get-Partition -DiskNumber $disk.Number
    $letters = @{ 1 = "S"; 3 = "W"; 4 = "R" }
    foreach ($entry in $letters.GetEnumerator()) {
        Add-PartitionAccessPath -DiskNumber $disk.Number -PartitionNumber $entry.Key -AccessPath "$($entry.Value):\" -ErrorAction Continue 2>&1 | ForEach-Object { Say "MOUNT $_" }
    }
    Start-Sleep -Seconds 5
    Show "DEST-FILES" (Get-ChildItem R:\Recovery -Recurse -Force -ErrorAction Continue | ForEach-Object { "$($_.FullName) $($_.Length)" })
    Show "DEST-XML-BEFORE" (Get-Content W:\Windows\System32\Recovery\ReAgent.xml -ErrorAction SilentlyContinue)
    $xml = (Get-FileHash C:\Windows\System32\Recovery\ReAgent.xml).Hash
    $bcd = (bcdedit.exe /enum all) -join "`n"
    Show "SETREIMAGE" (reagentc.exe /setreimage /path R:\Recovery\WindowsRE /target W:\Windows 2>&1)
    Say "SETREIMAGE-EXIT $LASTEXITCODE"
    Say "SOURCE-XML-UNCHANGED $($xml -eq (Get-FileHash C:\Windows\System32\Recovery\ReAgent.xml).Hash)"
    Say "SOURCE-BCD-UNCHANGED $($bcd -eq ((bcdedit.exe /enum all) -join "`n"))"
    Show "DEST-XML-AFTER" (Get-Content W:\Windows\System32\Recovery\ReAgent.xml -ErrorAction SilentlyContinue)
    Show "DEST-TARGET-INFO" (reagentc.exe /info /target W:\Windows 2>&1)
    Show "DEST-BCD" (bcdedit.exe /store S:\EFI\Microsoft\Boot\BCD /enum all 2>&1)
    Show "DEST-FILES-AFTER" (Get-ChildItem R:\Recovery -Recurse -Force -ErrorAction Continue | ForEach-Object { "$($_.FullName) $($_.Length)" })
    Get-Partition -DiskNumber $disk.Number | ForEach-Object { Say "DEST-PART number=$($_.PartitionNumber) guid=$($_.Guid) offset=$($_.Offset)" }
    foreach ($entry in $letters.GetEnumerator()) {
        Remove-PartitionAccessPath -DiskNumber $disk.Number -PartitionNumber $entry.Key -AccessPath "$($entry.Value):\" -ErrorAction Continue
    }
}

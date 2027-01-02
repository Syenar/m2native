# Stop a run started by pre2.ps1 (by pid), move its <tmp>/m2oracle-<pid>-*
# files to target\oracle-recordings\<N>-<pid>, keep the sandbox profile
# before/after, and compare the Documents profile (read-only, safe with
# another live game). keeplogs -Restore and the *_*.md move run only when
# no game is left and this run took the Save.
param([string]$N, [int]$id, [string]$Work = "$env:TEMP\m2oracle-work")
Stop-Process -Id $id -Force -ErrorAction SilentlyContinue; Wait-Process -Id $id -Timeout 30 -ErrorAction SilentlyContinue
$S=$Work; New-Item -ItemType Directory -Force $S | Out-Null
$SB="$env:TEMP\m2sandbox-$N"
$D="D:\m2native\target\oracle-recordings\$N-$id"; New-Item -ItemType Directory -Force $D | Out-Null
Move-Item "$env:TEMP\m2oracle-$id-*" $D
Copy-Item "$S\sbx-before-$N" "$D\sandbox-before.profile"; Copy-Item "$SB\majesty2\profiles\0\0.profile" "$D\sandbox-after.profile"
$others = @(Get-Process Majesty2,m2 -ErrorAction SilentlyContinue | ? { $_.Id -ne $id -and -not $_.HasExited -and $_.HandleCount -gt 0 })
$docs="$env:USERPROFILE\Documents\majesty2"
if ($others.Count -eq 0) {
  if (Test-Path "$S\logs-$N") { pwsh $PSScriptRoot\keeplogs.ps1 -Restore "$S\logs-$N" | Out-Null; Write-Output "logs restored" } else { Write-Output "logs: restore from the other run's saved copy" }
  New-Item -ItemType Directory -Force "$S\md-$N" | Out-Null
  Get-ChildItem $docs -Filter '*_*.md' -File -ErrorAction SilentlyContinue | Move-Item -Destination "$S\md-$N"
} else { Write-Output "other game $($others.Id) runs: logs and *_*.md left for its owner" }
$P="$docs\profiles"
$now = Get-ChildItem $P -Recurse -File | ? { $_.FullName -notmatch '\\saves\\' } | % { "$((Get-FileHash $_.FullName -Algorithm MD5).Hash) $($_.FullName)" }
$d = Compare-Object (Get-Content "$S\profiles-before-$N.md5") $now
Write-Output ("profile diff: " + ($d | Measure).Count)
Write-Output ("saves: " + (Get-ChildItem "$P\0\saves" -Force -ErrorAction SilentlyContinue | Measure).Count)
$B='D:\m2native\target\sav2-backup\profiles-20261223171255'
foreach($f in '0\0.profile','.update','profiles.list'){ Write-Output ("$f " + ((Get-FileHash "$P\$f" -Algorithm MD5).Hash -eq (Get-FileHash "$B\$f" -Algorithm MD5).Hash)) }
Write-Output ("running: " + (@(Get-Process -ErrorAction SilentlyContinue | ? { $_.Name -eq 'Majesty2' -or $_.Name -eq 'm2' -or $_.Name -like 'm2-*' }) | % { "$($_.Name) $($_.Id)" }) -join ', ')

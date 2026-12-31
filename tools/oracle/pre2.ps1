# Start a hidden real-game run that may overlap one other live game (at
# most two instances). Each run gets its own sandbox copy
# (%TEMP%\m2sandbox-<N>, named to sandbox.js through
# <tmp>/m2oracle-<pid>-docs.txt, written before sandbox.js is loaded) and
# its own before-snapshots under -Work. keeplogs -Save runs only when no
# other game is live (a live game may be writing the shared
# Documents\majesty2 logs); otherwise the other run's saved copy stands
# and its owner restores. Prints the pid. Load sandbox.js after this.
param([string]$N, [string]$Work = "$env:TEMP\m2oracle-work")
$others = @(Get-Process Majesty2,m2 -ErrorAction SilentlyContinue)
if ($others.Count -ge 2) { Write-Output "TWO GAMES RUNNING"; exit 1 }
$S=$Work; New-Item -ItemType Directory -Force $S | Out-Null
"$($others | % { $_.Id })" | Set-Content "$S\others-$N.txt"
$SB="$env:TEMP\m2sandbox-$N"
if (Test-Path $SB) { Write-Output "sandbox $SB exists"; exit 1 }
Copy-Item "$env:TEMP\m2sandbox" $SB -Recurse
Copy-Item "$SB\majesty2\profiles\0\0.profile" "$S\sbx-before-$N"
$P="$env:USERPROFILE\Documents\majesty2\profiles"
Get-ChildItem $P -Recurse -File | ? { $_.FullName -notmatch '\\saves\\' } | % { "$((Get-FileHash $_.FullName -Algorithm MD5).Hash) $($_.FullName)" } | Set-Content "$S\profiles-before-$N.md5"
Write-Output ("saves " + (Get-ChildItem "$P\0\saves" -Force -ErrorAction SilentlyContinue | Measure).Count)
if ($others.Count -eq 0) { pwsh $PSScriptRoot\keeplogs.ps1 -Save "$S\logs-$N" | Out-Null; Write-Output "logs saved" } else { Write-Output "logs not saved: other game $($others.Id) runs" }
$id = pwsh $PSScriptRoot\start.ps1 -Multi
Set-Content "$env:TEMP\m2oracle-$id-docs.txt" $SB -NoNewline
Write-Output "pid $id sandbox $SB"

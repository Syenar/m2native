# Keep the player's own game logs (Documents\majesty2\M2_Debug.log,
# M2_Error.log and their .old copies) through an oracle run.
#
# They cannot be pointed at the sandbox: LogManager::GetStdLogFileName
# (Majesty2.exe 0x4b2bd0, REA decompile-all) builds the name from
# xIo::ProfilePath once, and the log object made from it (0x7509e0 ->
# 0x750c30 -> 0x754d40) opens the file while the game starts, before Frida
# can attach to a copy started by start.ps1 (the old log is turned into
# .old then).
#
#   keeplogs.ps1 -Save DIR      before start.ps1: copy the four files to DIR
#   keeplogs.ps1 -Restore DIR   after stopping your copy: put them back
#
# -Restore does nothing while another Majesty2.exe runs (a copy someone
# else started still writes the log); run it again once none does.
param([string]$Save, [string]$Restore)
$docs = Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'majesty2'
$names = 'M2_Debug.log', 'M2_Error.log', 'M2_Debug.log.old', 'M2_Error.log.old'
if ($Save) {
    New-Item -ItemType Directory -Force $Save | Out-Null
    foreach ($n in $names) {
        $p = Join-Path $docs $n
        if (Test-Path $p) { Copy-Item $p (Join-Path $Save $n) -Force }
    }
    "saved logs to $Save"
} elseif ($Restore) {
    if (Get-Process Majesty2 -ErrorAction SilentlyContinue | ? { $_.HandleCount -gt 0 }) {
        'a Majesty2.exe still runs: logs not restored'
        exit 1
    }
    foreach ($n in $names) {
        $b = Join-Path $Restore $n
        $p = Join-Path $docs $n
        if (Test-Path $b) { Copy-Item $b $p -Force }
    }
    "restored logs from $Restore"
}

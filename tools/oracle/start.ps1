# Start Majesty 2 minimized and without activation; prints its pid. Attach
# Frida and load background.js next (it answers the launcher, so the game
# waits at the launcher until then). -Multi passes the game's -multi_run
# switch so several copies can run at once; every recorder names its
# output after the game's pid (<tmp>/m2oracle-<pid>-*), so runs stay apart.
param([switch]$Multi)
$dir = 'D:\SteamLibrary\steamapps\common\Majesty 2 Collection'
$su = New-CimInstance -ClassName Win32_ProcessStartup -ClientOnly -Property @{ ShowWindow = [uint16]7 } # SW_SHOWMINNOACTIVE
$r = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = "`"$dir\Majesty2.exe`" -windowed$(if ($Multi) { ' -multi_run' })"; CurrentDirectory = $dir; ProcessStartupInformation = $su }
$r.ProcessId

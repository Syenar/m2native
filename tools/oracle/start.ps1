# Start Majesty 2 minimized and without activation; prints its pid. Attach
# Frida and load background.js next (it answers the launcher, so the game
# waits at the launcher until then).
$dir = 'D:\SteamLibrary\steamapps\common\Majesty 2 Collection'
$su = New-CimInstance -ClassName Win32_ProcessStartup -ClientOnly -Property @{ ShowWindow = [uint16]7 } # SW_SHOWMINNOACTIVE
$r = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = "`"$dir\Majesty2.exe`" -windowed"; CurrentDirectory = $dir; ProcessStartupInformation = $su }
$r.ProcessId

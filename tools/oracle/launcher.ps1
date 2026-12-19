param([string]$cmd, [int]$procId, [string]$cls, [int]$x, [int]$y)
Add-Type @"
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public class Wn {
  public delegate bool P(IntPtr h, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] public struct R { public int l,t,r,b; }
  [DllImport("user32.dll")] static extern bool EnumWindows(P p, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  public static List<string> For(uint want) { var r = new List<string>(); EnumWindows((h,l) => { uint p; GetWindowThreadProcessId(h, out p); if (p == want) { var t = new StringBuilder(256); var c = new StringBuilder(256); GetWindowText(h,t,256); GetClassName(h,c,256); R cr; GetClientRect(h, out cr); r.Add(h + "|" + t + "|" + c + "|visible=" + IsWindowVisible(h) + "|client=" + cr.r + "x" + cr.b); } return true; }, IntPtr.Zero); return r; }
  public static IntPtr Find(uint want, string cls) { IntPtr found = IntPtr.Zero; EnumWindows((h,l) => { uint p; GetWindowThreadProcessId(h, out p); var c = new StringBuilder(256); GetClassName(h,c,256); if (p == want && c.ToString() == cls) { found = h; return false; } return true; }, IntPtr.Zero); return found; }
}
"@
switch ($cmd) {
  'list' { [Wn]::For([uint32]$procId) }
  'click' {
    $h = [Wn]::Find([uint32]$procId, $cls)
    $lp = [IntPtr](($y -shl 16) -bor ($x -band 0xffff))
    [void][Wn]::PostMessage($h, 0x0200, [IntPtr]0, $lp)   # WM_MOUSEMOVE
    [void][Wn]::PostMessage($h, 0x0201, [IntPtr]1, $lp)   # WM_LBUTTONDOWN
    Start-Sleep -Milliseconds 80
    [void][Wn]::PostMessage($h, 0x0202, [IntPtr]0, $lp)   # WM_LBUTTONUP
    "posted click to $h at $x,$y"
  }
}

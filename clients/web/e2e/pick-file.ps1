# Fills in the file dialog of one process. Everything goes to that window's own handles, so it
# cannot reach another program, wherever the keyboard focus is.
param([int]$Process, [string]$File)
Add-Type @'
using System; using System.Text; using System.Runtime.InteropServices;
public static class W {
  delegate bool P(IntPtr h, IntPtr l);
  [DllImport("user32")] static extern bool EnumWindows(P p, IntPtr l);
  [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32")] static extern bool EnumChildWindows(IntPtr d, P p, IntPtr l);
  [DllImport("user32")] static extern int GetDlgCtrlID(IntPtr h);
  [DllImport("user32", CharSet = CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, string l);
  [DllImport("user32")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32")] public static extern IntPtr GetDlgItem(IntPtr h, int id);
  // The field for the name: 1148 when opening, 1001 when saving.
  public static IntPtr Name(IntPtr d) {
    IntPtr found = IntPtr.Zero;
    EnumChildWindows(d, (h, l) => { var s = new StringBuilder(64); GetClassName(h, s, 64); int id = GetDlgCtrlID(h);
      if (s.ToString() == "Edit" && IsWindowVisible(h) && (id == 1148 || id == 1001)) { found = h; return false; } return true; }, IntPtr.Zero);
    return found;
  }
  public static IntPtr Dialog(uint pid) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); var s = new StringBuilder(64); GetClassName(h, s, 64);
      if (p == pid && s.ToString() == "#32770" && IsWindowVisible(h)) { found = h; return false; } return true; }, IntPtr.Zero);
    return found;
  }
}
'@
for ($i = 0; $i -lt 50; $i++) {
  $d = [W]::Dialog($Process)
  if ($d -ne 0) {
    $e = [W]::Name($d)
    if ($e -ne 0) {
      Start-Sleep -Milliseconds 500
      [void][W]::SendMessage($e, 0x000C, 0, $File)
      [void][W]::PostMessage([W]::GetDlgItem($d, 1), 0x00F5, 0, 0)
      for ($j = 0; $j -lt 25; $j++) { Start-Sleep -Milliseconds 200; if ([W]::Dialog($Process) -eq 0) { exit 0 } }
      Write-Error 'the dialog stayed open'; exit 1
    }
  }
  Start-Sleep -Milliseconds 200
}
Write-Error 'no file dialog'; exit 1

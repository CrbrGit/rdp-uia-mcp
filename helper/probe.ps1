# M1 feasibility probe. Uses only components shipped with Windows; writes results to the RDP shared folder.
param([string]$Out = '\\tsclient\rdpmcp')
$sw = [Diagnostics.Stopwatch]::StartNew()
function Log($m) { [IO.File]::AppendAllText("$Out\result.txt", ("[{0,6} ms] {1}`r`n" -f $sw.ElapsedMilliseconds, $m)) }
try {
  Log "started pid=$PID ps=$($PSVersionTable.PSVersion) os=$([Environment]::OSVersion.Version) lang=$($ExecutionContext.SessionState.LanguageMode)"
  try { $d = Get-MpComputerStatus -ErrorAction Stop; Log "defender realtime=$($d.RealTimeProtectionEnabled) antivirus=$($d.AntivirusEnabled)" } catch { Log "defender status unavailable: $_" }
  Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase
  $refs = 'UIAutomationClient','UIAutomationTypes','WindowsBase' | ForEach-Object { $n = $_; ([AppDomain]::CurrentDomain.GetAssemblies() | Where-Object { $_.GetName().Name -eq $n }).Location }
  Add-Type -ReferencedAssemblies $refs -TypeDefinition @'
using System; using System.Text; using System.Diagnostics; using System.Runtime.InteropServices; using System.Windows.Automation;
public static class Probe {
  [DllImport("wtsapi32.dll", SetLastError=true, CharSet=CharSet.Ansi)] static extern IntPtr WTSVirtualChannelOpenEx(uint session, string name, uint flags);
  [DllImport("wtsapi32.dll", SetLastError=true)] static extern bool WTSVirtualChannelWrite(IntPtr h, byte[] b, uint n, out uint done);
  [DllImport("wtsapi32.dll", SetLastError=true)] static extern bool WTSVirtualChannelRead(IntPtr h, uint ms, byte[] b, uint n, out uint done);
  [DllImport("wtsapi32.dll")] static extern bool WTSVirtualChannelClose(IntPtr h);
  public static string Echo() {
    IntPtr h = WTSVirtualChannelOpenEx(0xFFFFFFFF, "ECHO", 1);
    if (h == IntPtr.Zero) return "open failed, error " + Marshal.GetLastWin32Error();
    try {
      byte[] m = Encoding.UTF8.GetBytes("{\"hello\":\"rdp-mcp\"}"); byte[] r = new byte[4096]; uint n; Stopwatch t = Stopwatch.StartNew();
      if (!WTSVirtualChannelWrite(h, m, (uint)m.Length, out n)) return "write failed, error " + Marshal.GetLastWin32Error();
      if (!WTSVirtualChannelRead(h, 5000, r, (uint)r.Length, out n)) return "read failed, error " + Marshal.GetLastWin32Error();
      string s = Encoding.UTF8.GetString(r, 0, (int)n);
      return (s.Contains("rdp-mcp") ? "OK" : "MISMATCH") + ", " + n + " bytes back in " + t.ElapsedMilliseconds + " ms";
    } finally { WTSVirtualChannelClose(h); }
  }
  static int id, seen;
  public static string Dump(AutomationElement w, int max) {
    CacheRequest c = new CacheRequest(); c.TreeScope = TreeScope.Subtree; c.TreeFilter = Automation.ControlViewCondition;
    foreach (AutomationProperty p in new AutomationProperty[] { AutomationElement.NameProperty, AutomationElement.ControlTypeProperty, AutomationElement.IsOffscreenProperty, AutomationElement.IsEnabledProperty, AutomationElement.HasKeyboardFocusProperty, AutomationElement.IsPasswordProperty, ValuePattern.ValueProperty, TogglePattern.ToggleStateProperty }) c.Add(p);
    Stopwatch t = Stopwatch.StartNew(); AutomationElement root = w.GetUpdatedCache(c); long ms = t.ElapsedMilliseconds;
    id = 0; seen = 0; StringBuilder b = new StringBuilder(); Walk(root, b, max);
    return "read " + seen + " elements in " + ms + " ms, listed " + id + ", total " + t.ElapsedMilliseconds + " ms\r\n" + b;
  }
  static void Walk(AutomationElement e, StringBuilder b, int max) {
    seen++; AutomationElement.AutomationElementInformation i = e.Cached;
    string role = i.ControlType == null ? "unknown" : i.ControlType.ProgrammaticName.Replace("ControlType.", "").ToLowerInvariant();
    object v = i.IsPassword ? "***" : e.GetCachedPropertyValue(ValuePattern.ValueProperty, true); object g = e.GetCachedPropertyValue(TogglePattern.ToggleStateProperty, true);
    string val = v as string;
    if (val == null && (role == "document" || role == "edit")) { object tp; if (e.TryGetCurrentPattern(TextPattern.Pattern, out tp)) val = ((TextPattern)tp).DocumentRange.GetText(200); }
    if (!i.IsOffscreen && (!String.IsNullOrEmpty(i.Name) || !String.IsNullOrEmpty(val)) && id < max) {
      b.Append("e" + (++id) + " " + role + " \"" + i.Name + "\"");
      if (!String.IsNullOrEmpty(val)) b.Append(" =\"" + (val.Length > 200 ? val.Substring(0, 200) : val) + "\"");
      if (g is ToggleState) b.Append(" " + g.ToString().ToLowerInvariant());
      if (!i.IsEnabled) b.Append(" disabled"); if (i.HasKeyboardFocus) b.Append(" focused");
      b.Append("\r\n");
    }
    foreach (AutomationElement k in e.CachedChildren) Walk(k, b, max);
  }
}
'@
  Log 'C# compiled'
  Log "channel: $([Probe]::Echo())"
  $root = [Windows.Automation.AutomationElement]::RootElement
  function WaitWindow($class) {
    $c = New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::ClassNameProperty, $class)
    for ($i = 0; $i -lt 60; $i++) { $w = $root.FindFirst('Children', $c); if ($w) { return $w }; Start-Sleep -Milliseconds 250 }
  }
  Log 'ready'
  $w = WaitWindow 'Notepad'
  if ($w) { Start-Sleep -Seconds 4; Log "NOTEPAD $([Probe]::Dump($w, 60))" } else { Log 'NOTEPAD window not found' }
  Start-Process explorer.exe 'C:\Windows\System32'
  $x = WaitWindow 'CabinetWClass'
  if ($x) {
    Start-Sleep -Seconds 3
    try { Log "EXPLORER $([Probe]::Dump($x, 40))" }
    finally {
      # Close only the System32 windows this probe opened.
      $c = New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::ClassNameProperty, 'CabinetWClass')
      foreach ($e in $root.FindAll('Children', $c)) { if ($e.Current.Name -like 'System32*') { $e.GetCurrentPattern([Windows.Automation.WindowPattern]::Pattern).Close() } }
      Start-Sleep -Milliseconds 700; Log "explorer windows left: $($root.FindAll('Children', $c).Count)"
    }
  } else { Log 'EXPLORER window not found' }
} catch { Log "ERROR $_ $($_.ScriptStackTrace)" }
Log 'done'

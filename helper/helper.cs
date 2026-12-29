// Compiled in the Windows session by the in-box C# 5 compiler: no newer syntax.
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;
using System.Windows.Automation;

public class Fail : Exception { public string Code; public Fail(string c, string m) : base(m) { Code = c; } }

public static class H {
  // ---- Virtual channel: 4-byte little-endian length, then UTF-8 JSON.
  [DllImport("wtsapi32.dll", SetLastError = true, CharSet = CharSet.Ansi)] static extern IntPtr WTSVirtualChannelOpenEx(uint s, string n, uint f);
  [DllImport("wtsapi32.dll", SetLastError = true)] static extern bool WTSVirtualChannelWrite(IntPtr h, byte[] b, uint n, out uint done);
  [DllImport("wtsapi32.dll", SetLastError = true)] static extern bool WTSVirtualChannelRead(IntPtr h, uint ms, byte[] b, uint n, out uint done);
  static IntPtr chan; static readonly List<byte> inbox = new List<byte>(); static readonly byte[] buf = new byte[65536];
  const int Header = 8, MaxMessage = 4 * 1024 * 1024;

  public static void Open(string name) {
    try { SetProcessDpiAwarenessContext(new IntPtr(-4)); } catch { }
    chan = WTSVirtualChannelOpenEx(0xFFFFFFFF, name, 1);
    if (chan == IntPtr.Zero) throw new Exception("cannot open RDP channel, error " + Marshal.GetLastWin32Error());
    LeaveFront();
  }
  public static void Send(string json) {
    byte[] p = Encoding.UTF8.GetBytes(json);
    if (p.Length > MaxMessage) p = Encoding.UTF8.GetBytes("{\"err\":{\"code\":\"failed\",\"msg\":\"reply too large\"}}");
    byte[] m = new byte[p.Length + 4]; BitConverter.GetBytes(p.Length).CopyTo(m, 0); p.CopyTo(m, 4);
    for (int off = 0; off < m.Length; ) {
      byte[] part = new byte[Math.Min(16384, m.Length - off)]; Array.Copy(m, off, part, 0, part.Length); uint n;
      if (!WTSVirtualChannelWrite(chan, part, (uint)part.Length, out n)) Environment.Exit(0);
      off += part.Length;
    }
  }
  public static string Receive() {
    while (true) {
      if (inbox.Count >= 4) {
        int len = inbox[0] | inbox[1] << 8 | inbox[2] << 16 | inbox[3] << 24;
        if (len < 0 || len > MaxMessage) return null;
        if (inbox.Count >= 4 + len) { string s = Encoding.UTF8.GetString(inbox.GetRange(4, len).ToArray()); inbox.RemoveRange(0, 4 + len); return s; }
      }
      uint n;
      if (!WTSVirtualChannelRead(chan, 0xFFFFFFFF, buf, (uint)buf.Length, out n)) return null;
      for (int i = Header; i < n; i++) inbox.Add(buf[i]);
    }
  }

  // ---- Requests. UI Automation runs on its own thread so a hung application cannot block the helper.
  static JavaScriptSerializer Json() { JavaScriptSerializer j = new JavaScriptSerializer(); j.MaxJsonLength = int.MaxValue; j.RecursionLimit = 50; return j; }
  static Dictionary<string, object> D(params object[] kv) { Dictionary<string, object> d = new Dictionary<string, object>(); for (int i = 0; i < kv.Length; i += 2) d[(string)kv[i]] = kv[i + 1]; return d; }
  static string S(Dictionary<string, object> a, string k) { object v; return a.TryGetValue(k, out v) && v != null ? Convert.ToString(v) : ""; }

  public static string Handle(string json) {
    Dictionary<string, object> q = (Dictionary<string, object>)Json().DeserializeObject(json);
    object id = q["id"]; string op = (string)q["op"]; Dictionary<string, object> a = (Dictionary<string, object>)q["args"];
    object ok = null; string code = null, msg = null; string act = S(a, "do");
    Thread t = new Thread(delegate() {
      try { if (op == "snap" || op == "do" || op == "win" || op == "rect") Reachable(); ok = op == "snap" ? Snap(a) : op == "do" ? Do(a) : op == "win" ? Win(a) : op == "layout" ? Layout() : op == "clip" ? Clip(a) : op == "rect" ? Area(a) : null; if (ok == null) { code = "failed"; msg = "unknown op " + op; } }
      catch (Fail e) { code = e.Code; msg = e.Message; }
      catch (ElementNotAvailableException) { code = "stale_ref"; msg = "that element no longer exists; look again"; }
      catch (ElementNotEnabledException) { code = "unsupported"; msg = "the element is disabled"; }
      catch (UnauthorizedAccessException) { code = "access_denied"; msg = "Windows denied access (elevated window?)"; }
      catch (Exception e) { code = "failed"; msg = e.Message; }
    });
    t.IsBackground = true; if (op == "clip") t.SetApartmentState(ApartmentState.STA); t.Start();
    if (!t.Join(op == "do" ? 3000 : 8000)) {
      // Invoke can block while a modal dialog it opened is on screen; that is a success, not a failure.
      if (op == "do" && act == "invoke") return Json().Serialize(D("id", id, "ok", D("pending", true)));
      return Json().Serialize(D("id", id, "err", D("code", "timeout", "msg", "the application did not answer in time")));
    }
    return Json().Serialize(code == null ? D("id", id, "ok", ok) : D("id", id, "err", D("code", code, "msg", msg)));
  }

  // ---- References. Ids are never reused while the helper runs.
  static int nextE = 1, nextW = 1;
  static readonly Dictionary<string, int> idOf = new Dictionary<string, int>();
  static readonly Dictionary<int, AutomationElement> byId = new Dictionary<int, AutomationElement>();
  static readonly Dictionary<IntPtr, int> winId = new Dictionary<IntPtr, int>();
  static readonly Dictionary<int, IntPtr> winBy = new Dictionary<int, IntPtr>();
  static string WRef(IntPtr h) { int i; lock (winId) { if (!winId.TryGetValue(h, out i)) { i = nextW++; winId[h] = i; winBy[i] = h; } } return "w" + i; }
  static IntPtr Hwnd(string r) {
    int i; IntPtr h;
    if (r.Length < 2 || r[0] != 'w' || !int.TryParse(r.Substring(1), out i)) throw new Fail("stale_ref", "'" + r + "' is not a window id");
    lock (winId) if (!winBy.TryGetValue(i, out h) || !IsWindow(h)) throw new Fail("stale_ref", r + " no longer exists; list windows again");
    return h;
  }
  static AutomationElement El(string r) {
    int i; AutomationElement e;
    if (r.Length < 2 || r[0] != 'e' || !int.TryParse(r.Substring(1), out i)) throw new Fail("stale_ref", "'" + r + "' is not an element id");
    lock (idOf) if (!byId.TryGetValue(i, out e)) throw new Fail("stale_ref", r + " is unknown; look again");
    return e;
  }

  // ---- Snapshot
  static CacheRequest Cache() {
    CacheRequest c = new CacheRequest(); c.TreeScope = TreeScope.Subtree; c.TreeFilter = Automation.ControlViewCondition;
    foreach (AutomationProperty p in new AutomationProperty[] { AutomationElement.RuntimeIdProperty, AutomationElement.NameProperty, AutomationElement.AutomationIdProperty, AutomationElement.ControlTypeProperty,
      AutomationElement.IsOffscreenProperty, AutomationElement.IsEnabledProperty, AutomationElement.HasKeyboardFocusProperty, AutomationElement.IsPasswordProperty, ValuePattern.ValueProperty,
      TogglePattern.ToggleStateProperty, SelectionItemPattern.IsSelectedProperty, ExpandCollapsePattern.ExpandCollapseStateProperty }) c.Add(p);
    return c;
  }
  static string Clean(string s) {
    if (s == null) return ""; StringBuilder b = new StringBuilder(s.Length);
    foreach (char c in s) if (c != '\u200e' && c != '\u200f' && c != '\u202a' && c != '\u202c' && c != '\0' && c != '\ufffc' && !(c >= '\ue000' && c <= '\uf8ff')) b.Append(c == '\u00a0' ? ' ' : c);
    return b.ToString().Trim();
  }
  static string Role(AutomationElement e) { ControlType t = e.Cached.ControlType; return t == null ? "unknown" : t.ProgrammaticName.Replace("ControlType.", "").ToLowerInvariant(); }
  static readonly HashSet<string> Skip = new HashSet<string> { "scrollbar", "thumb", "separator", "titlebar" };
  static readonly HashSet<string> Box = new HashSet<string> { "pane", "group", "custom", "window", "list", "tree", "toolbar", "menubar", "menu", "tab", "header", "statusbar", "datagrid", "table", "image", "unknown", "text" };
  static readonly HashSet<string> Quiet = new HashSet<string> { "pane", "group", "custom", "header", "statusbar", "toolbar", "menubar" };

  static int RefOf(AutomationElement e, string role, string name) {
    object v = e.GetCachedPropertyValue(AutomationElement.RuntimeIdProperty, true); int[] rid = v as int[]; if (rid == null) rid = e.GetRuntimeId();
    string key = string.Join(".", rid); if (role == "listitem" || role == "dataitem") key += "|" + name; // rows can be recycled while scrolling
    int i; lock (idOf) { if (!idOf.TryGetValue(key, out i)) { i = nextE++; idOf[key] = i; } byId[i] = e; } return i;
  }
  static string Val(AutomationElement e, string role) {
    if (e.Cached.IsPassword) return "***";
    string v = e.GetCachedPropertyValue(ValuePattern.ValueProperty, true) as string;
    if (string.IsNullOrEmpty(v) && (role == "edit" || role == "document")) { try { object p; if (e.TryGetCurrentPattern(TextPattern.Pattern, out p)) v = ((TextPattern)p).DocumentRange.GetText(4000); } catch { } }
    return Clean(v);
  }
  // Set when a visible web page has nothing readable in it. Frames inside a page do not count on their own.
  [ThreadStatic] static bool blankPage;
  static void Walk(AutomationElement e, string parentName, bool text, List<object> list) {
    string role = Role(e); if (Skip.Contains(role)) return;
    AutomationElement.AutomationElementInformation c = e.Cached; string name = Clean(c.Name); bool shown = false, page = false;
    AutomationElementCollection kids = e.CachedChildren; HashSet<int> merged = null;
    if (!c.IsOffscreen) {
      string val = role == "text" ? "" : Val(e, role); if (val == name) val = "";
      if ((role == "listitem" || role == "dataitem") && kids.Count > 0) { // one line per row
        List<string> cells = new List<string>(); merged = new HashSet<int>();
        for (int i = 0; i < kids.Count; i++) { string r = Role(kids[i]); if (r != "edit" && r != "text") continue; merged.Add(i);
          string x = r == "edit" ? Val(kids[i], r) : Clean(kids[i].Cached.Name); if (x != "" && x != name && !cells.Contains(x)) cells.Add(x); }
        if (cells.Count > 0) val = string.Join(" | ", cells);
      }
      shown = Box.Contains(role) ? name != "" && !Quiet.Contains(role) && role != "window" : true;
      if (role == "text" && (!text && parentName == name)) shown = false;
      if (role == "image" && !text) shown = false;
      if (shown && name == "" && val == "" && c.AutomationId == "") shown = false;
      if (shown) {
        List<string> st = new List<string>(); object g;
        if (c.HasKeyboardFocus) st.Add("focused"); if (!c.IsEnabled) st.Add("disabled");
        g = e.GetCachedPropertyValue(TogglePattern.ToggleStateProperty, true); if (g is ToggleState) st.Add((ToggleState)g == ToggleState.On ? "on" : (ToggleState)g == ToggleState.Off ? "off" : "mixed");
        g = e.GetCachedPropertyValue(SelectionItemPattern.IsSelectedProperty, true); if (g is bool && (bool)g) st.Add("selected");
        g = e.GetCachedPropertyValue(ExpandCollapsePattern.ExpandCollapseStateProperty, true);
        if (g is ExpandCollapseState && (ExpandCollapseState)g == ExpandCollapseState.Expanded) st.Add("expanded");
        if (g is ExpandCollapseState && (ExpandCollapseState)g == ExpandCollapseState.Collapsed && (role == "treeitem" || role == "combobox")) st.Add("collapsed");
        if (name == "" && c.AutomationId != "") name = "#" + c.AutomationId;
        page = role == "document" && val.Contains("://");
        list.Add(D("id", RefOf(e, role, name), "r", role, "n", name, "v", val, "s", string.Join(" ", st)));
      }
    }
    int start = list.Count; bool before = blankPage;
    for (int i = 0; i < kids.Count; i++) if (merged == null || !merged.Contains(i)) Walk(kids[i], shown ? name : parentName, text, list);
    if (page) {
      bool any = false; for (int i = start; i < list.Count; i++) if ((string)((Dictionary<string, object>)list[i])["r"] != "document") any = true;
      blankPage = before || !any;
    }
  }
  static Dictionary<string, object> Tree(AutomationElement root, IntPtr h, string rf, bool text) {
    AutomationElement e = root.GetUpdatedCache(Cache()); List<object> n = new List<object>(); blankPage = false; Walk(e, Clean(e.Cached.Name), text, n);
    return D("ref", rf, "title", h == IntPtr.Zero ? Clean(e.Cached.Name) : Title(h), "focused", h != IntPtr.Zero && h == GetForegroundWindow(), "blank", blankPage, "n", n);
  }
  static readonly HashSet<IntPtr> looked = new HashSet<IntPtr>();
  static bool FirstLook(IntPtr h) { lock (looked) return looked.Add(h); }
  static bool HasPage(Dictionary<string, object> tree) {
    foreach (object n in (List<object>)tree["n"]) if ((string)((Dictionary<string, object>)n)["r"] == "document") return true;
    return false;
  }
  static object Snap(Dictionary<string, object> a) {
    string scope = S(a, "scope"); bool text = S(a, "text") == "True"; List<object> wins = new List<object>();
    if (scope.StartsWith("e")) { wins.Add(Tree(El(scope), IntPtr.Zero, scope, text)); return D("wins", wins); }
    if (scope == "desktop") {
      IntPtr bar = FindWindow("Shell_TrayWnd", null); if (bar != IntPtr.Zero) wins.Add(Tree(AutomationElement.FromHandle(bar), bar, WRef(bar), text));
      return D("wins", wins, "list", List());
    }
    if (scope == "") LeaveFront();
    IntPtr h = scope.StartsWith("w") ? Hwnd(scope) : GetForegroundWindow();
    if (h == IntPtr.Zero) return D("wins", wins);
    foreach (IntPtr p in Popups(h)) { try { wins.Add(Tree(AutomationElement.FromHandle(p), p, WRef(p), text)); } catch (ElementNotAvailableException) { } }
    Dictionary<string, object> main = Tree(AutomationElement.FromHandle(h), h, WRef(h), text);
    // Chrome, Edge and apps built on them expose their page only a moment after the first request, so wait once per window.
    if (Class(h).StartsWith("Chrome_WidgetWin") && FirstLook(h) && !HasPage(main)) {
      for (int i = 0; i < 10 && !HasPage(main); i++) { Thread.Sleep(150); main = Tree(AutomationElement.FromHandle(h), h, WRef(h), text); }
      if (HasPage(main)) { Thread.Sleep(200); main = Tree(AutomationElement.FromHandle(h), h, WRef(h), text); }
    }
    wins.Add(main);
    return D("wins", wins);
  }

  // ---- Actions
  static object At(AutomationElement e) {
    object p; if (e.Current.IsOffscreen && e.TryGetCurrentPattern(ScrollItemPattern.Pattern, out p)) { ((ScrollItemPattern)p).ScrollIntoView(); Thread.Sleep(150); }
    System.Windows.Rect r = e.Current.BoundingRectangle;
    if (r.IsEmpty || r.Width < 1 || r.Height < 1) throw new Fail("unsupported", "the element is not visible on screen");
    return D("click", new int[] { (int)(r.X + r.Width / 2), (int)(r.Y + r.Height / 2) });
  }
  // Where an element or window is on screen, for screenshots and OCR. No id means the active window.
  static object Area(Dictionary<string, object> a) {
    string rf = S(a, "ref"); RECT w;
    if (rf == "desktop") return D("rect", new int[] { GetSystemMetrics(76), GetSystemMetrics(77), GetSystemMetrics(78), GetSystemMetrics(79) });
    if (rf == "" || rf.StartsWith("w")) {
      IntPtr h = rf == "" ? GetForegroundWindow() : Hwnd(rf); if (h == IntPtr.Zero) throw new Fail("unsupported", "no active window"); if (IsIconic(h)) throw new Fail("unsupported", "the window is minimized");
      if (DwmGetWindowAttribute(h, 9, out w, 16) != 0) GetWindowRect(h, out w); // without the invisible resize border
      return D("rect", new int[] { w.L, w.T, w.R - w.L, w.B - w.T });
    }
    AutomationElement e = El(rf); At(e); System.Windows.Rect r = e.Current.BoundingRectangle; // At scrolls it into view
    return D("rect", new int[] { (int)r.X, (int)r.Y, (int)Math.Ceiling(r.Width), (int)Math.Ceiling(r.Height) });
  }
  static T P<T>(AutomationElement e, AutomationPattern p, string what) where T : BasePattern {
    object o; if (!e.TryGetCurrentPattern(p, out o)) throw new Fail("unsupported", "this element cannot " + what); return (T)o;
  }
  static bool Selected(AutomationElement e) {
    try {
      for (int i = 0; i < 8; i++) { if (((SelectionItemPattern)e.GetCurrentPattern(SelectionItemPattern.Pattern)).Current.IsSelected) return true; Thread.Sleep(50); }
      return false;
    } catch (ElementNotAvailableException) { return true; } // choosing it closed its list
    catch (InvalidOperationException) { return true; }
  }
  // Text set by a program does not make a classic combo box tell its dialog, so OK stays disabled in the Run box. Say it for it.
  static void TellCombo(AutomationElement e) {
    IntPtr h = new IntPtr(e.Current.NativeWindowHandle); if (h == IntPtr.Zero) return;
    if (Class(h) == "Edit") h = GetAncestor(h, 1);
    if (Class(h) == "ComboBox") PostMessage(GetAncestor(h, 1), 0x111, new IntPtr(5 << 16 | (GetDlgCtrlID(h) & 0xFFFF)), h); // WM_COMMAND, CBN_EDITCHANGE
  }
  // Scrolls the area the element is in by pages, negative is down. Without one that obeys, the caller turns the wheel there.
  static object Scroll(AutomationElement e, int n) {
    object o;
    for (AutomationElement x = e; x != null && x != AutomationElement.RootElement; x = TreeWalker.ControlViewWalker.GetParent(x)) {
      if (!x.TryGetCurrentPattern(ScrollPattern.Pattern, out o) || !((ScrollPattern)o).Current.VerticallyScrollable) continue;
      ScrollPattern p = (ScrollPattern)o; double was = p.Current.VerticalScrollPercent, now = was;
      for (int i = 0; i < Math.Min(Math.Abs(n), 50); i++) p.ScrollVertical(n < 0 ? ScrollAmount.LargeIncrement : ScrollAmount.LargeDecrement);
      for (int i = 0; i < 10 && now == was; i++) { Thread.Sleep(30); now = p.Current.VerticalScrollPercent; }
      if (now == was && (n < 0 ? was < 99.9 : was > 0.1)) break;
      return D("percent", now < 0.01 ? 0 : now > 99.99 ? 100 : Math.Max(0.1, Math.Min(99.9, Math.Round(now, 1)))); // a page of a long list is a fraction
    }
    return At(e);
  }
  static object Do(Dictionary<string, object> a) {
    AutomationElement e = El(S(a, "ref")); string act = S(a, "do"); object p;
    switch (act) {
      case "at": return At(e);
      case "invoke":
        if (!e.Current.IsEnabled) throw new ElementNotEnabledException();
        if (e.TryGetCurrentPattern(InvokePattern.Pattern, out p)) { ((InvokePattern)p).Invoke(); return D("via", "invoke"); }
        return At(e);
      case "set":
        if (!e.Current.IsEnabled) throw new ElementNotEnabledException();
        if (e.TryGetCurrentPattern(ValuePattern.Pattern, out p) && !((ValuePattern)p).Current.IsReadOnly) { ((ValuePattern)p).SetValue(S(a, "value")); TellCombo(e); return D("via", "value"); }
        if (e.TryGetCurrentPattern(TextPattern.Pattern, out p)) { e.SetFocus(); return D("type", true); }
        throw new Fail("unsupported", "this element's value cannot be set");
      case "toggle": P<TogglePattern>(e, TogglePattern.Pattern, "be toggled").Toggle(); break;
      case "select":
        P<SelectionItemPattern>(e, SelectionItemPattern.Pattern, "be selected").Select();
        if (Selected(e)) break;
        return At(e); // some web controls accept the request but only take focus
      case "selected": return D("selected", Selected(e));
      case "expand": P<ExpandCollapsePattern>(e, ExpandCollapsePattern.Pattern, "expand").Expand(); break;
      case "collapse": P<ExpandCollapsePattern>(e, ExpandCollapsePattern.Pattern, "collapse").Collapse(); break;
      case "focus": e.SetFocus(); break;
      case "scroll": return Scroll(e, Convert.ToInt32(a["n"]));
      default: throw new Fail("unsupported", "unknown action " + act);
    }
    return D("via", act);
  }

  // ---- Windows
  // UAC prompts, the lock screen and Ctrl+Alt+Del are on another desktop, where this script sees nothing and clicks
  // meant for a window would land on the prompt. Leaving it takes Windows a moment, so ask again before giving up.
  static void Reachable() {
    for (int i = 0; i < 10; i++) {
      IntPtr d = OpenInputDesktop(0, false, 1);
      if (d != IntPtr.Zero) {
        StringBuilder s = new StringBuilder(64); uint n; bool ok = GetUserObjectInformation(d, 2, s, 128, out n); CloseDesktop(d);
        if (!ok || s.ToString() == "Default") return;
      }
      Thread.Sleep(100);
    }
    throw new Fail("protected_screen", "Windows shows a protected screen (UAC prompt, lock screen or Ctrl+Alt+Del) that text and OCR cannot read; keys and clicks by position still reach it");
  }
  [DllImport("user32.dll")] static extern int GetSystemMetrics(int i);
  [DllImport("user32.dll")] static extern IntPtr OpenInputDesktop(uint flags, bool inherit, uint access);
  [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr d);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool GetUserObjectInformation(IntPtr o, int i, StringBuilder s, uint n, out uint need);
  // The script's own hidden console can stay the active window after it starts, so hand over to the window below it, or the desktop.
  static void LeaveFront() {
    IntPtr me = GetConsoleWindow(); if (me == IntPtr.Zero || GetForegroundWindow() != me) return;
    IntPtr next = IntPtr.Zero;
    EnumWindows(delegate(IntPtr h, IntPtr l) {
      if (h == me || !Seen(h) || IsIconic(h) || (GetWindowLong(h, -20) & 0x08000080) != 0 || Title(h) == "") return true; // tool windows and those that never take focus
      next = h; return false;
    }, IntPtr.Zero);
    if (next == IntPtr.Zero) next = FindWindow("Progman", null); // nothing open: the desktop
    if (next != IntPtr.Zero) SetForegroundWindow(next);
    for (int i = 0; i < 10 && GetForegroundWindow() == me; i++) Thread.Sleep(20);
  }
  [DllImport("kernel32.dll")] static extern IntPtr GetConsoleWindow();
  [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h, uint f);
  [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr h);
  delegate bool EnumProc(IntPtr h, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] struct RECT { public int L, T, R, B; }
  [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr v);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc p, IntPtr l);
  [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] static extern bool BringWindowToTop(IntPtr h);
  [DllImport("user32.dll")] static extern bool IsWindow(IntPtr h);
  [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint c);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] static extern bool IsZoomed(IntPtr h);
  [DllImport("user32.dll")] static extern bool ShowWindowAsync(IntPtr h, int c);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr z, int x, int y, int w, int t, uint f);
  [DllImport("user32.dll")] static extern int GetWindowLong(IntPtr h, int i);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] static extern bool AttachThreadInput(uint a, uint b, bool on);
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string c, string t);
  [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
  [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int a, out int v, int n);
  [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int a, out RECT v, int n);
  static string Title(IntPtr h) { StringBuilder s = new StringBuilder(512); GetWindowText(h, s, 512); return Clean(s.ToString()); }
  static string Class(IntPtr h) { StringBuilder s = new StringBuilder(256); GetClassName(h, s, 256); return s.ToString(); }
  static bool Seen(IntPtr h) { int c; if (!IsWindowVisible(h)) return false; return DwmGetWindowAttribute(h, 14, out c, 4) != 0 || c == 0; }
  static List<IntPtr> Popups(IntPtr fg) {
    uint pid, q; GetWindowThreadProcessId(fg, out pid); List<IntPtr> r = new List<IntPtr>(); bool above = true;
    EnumWindows(delegate(IntPtr h, IntPtr l) {
      if (h == fg) { above = false; return false; }
      if (!above || !Seen(h)) return true; string c = Class(h); if (c.StartsWith("tooltips") || (c.StartsWith("Shell_") && c.EndsWith("TrayWnd"))) return true;
      GetWindowThreadProcessId(h, out q); RECT b; GetWindowRect(h, out b);
      if ((q == pid || c == "#32768") && b.R - b.L > 20 && b.B - b.T > 20 && r.Count < 4) r.Add(h);
      return true;
    }, IntPtr.Zero);
    return r;
  }
  // Untitled windows are often invisible helpers: click-through, never active, tiny, or part of another window.
  static bool Helping(IntPtr h, RECT b) {
    return (GetWindowLong(h, -20) & 0x08000020) != 0 || b.R - b.L < 60 || b.B - b.T < 40 || GetWindow(h, 4) != IntPtr.Zero;
  }
  static string Program(IntPtr h) {
    uint pid; GetWindowThreadProcessId(h, out pid);
    try { return System.Diagnostics.Process.GetProcessById((int)pid).ProcessName; } catch { return "unknown"; }
  }
  static List<object> List() {
    List<object> r = new List<object>(); IntPtr fg = GetForegroundWindow();
    EnumWindows(delegate(IntPtr h, IntPtr l) {
      if (!Seen(h) || (GetWindowLong(h, -20) & 0x80) != 0) return true; string t = Title(h); if (Class(h) == "Progman" || t == "PopupHost") return true;
      RECT b; GetWindowRect(h, out b); if (t == "" && h != fg && Helping(h, b)) return true;
      string s = (h == fg ? "focused " : "") + (IsIconic(h) ? "minimized" : IsZoomed(h) ? "maximized" : "") + (t == "" ? " untitled, from " + Program(h) : "");
      r.Add(D("ref", WRef(h), "title", t, "s", s.Trim(), "rect", new int[] { b.L, b.T, b.R - b.L, b.B - b.T })); return true;
    }, IntPtr.Zero);
    return r;
  }
  // Puts text on the clipboard, or clears it when there is none, and returns the text that was there.
  static object Clip(Dictionary<string, object> a) {
    string old = System.Windows.Forms.Clipboard.ContainsText() ? System.Windows.Forms.Clipboard.GetText() : null; object v; a.TryGetValue("text", out v);
    if (v == null) System.Windows.Forms.Clipboard.Clear();
    else {
      System.Windows.Forms.DataObject d = new System.Windows.Forms.DataObject(); d.SetText((string)v, System.Windows.Forms.TextDataFormat.UnicodeText);
      // Keeps the text out of clipboard history and cloud sync.
      d.SetData("ExcludeClipboardContentFromMonitorProcessing", false, new System.IO.MemoryStream(new byte[4]));
      System.Windows.Forms.Clipboard.SetDataObject(d, true, 10, 50);
    }
    return D("old", old);
  }
  [DllImport("user32.dll")] static extern IntPtr GetKeyboardLayout(uint thread);
  [DllImport("user32.dll")] static extern short GetKeyState(int k);
  static object Layout() {
    uint p; long l = GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), out p)).ToInt64();
    return D("us", (l & 0xFFFFFFFF) == 0x04090409 && (GetKeyState(0x14) & 1) == 0);
  }
  // Windows ignores these requests for a window that runs as admin when this script does not, without any error.
  delegate bool Check();
  static void Expect(Check done, string what) {
    for (int i = 0; i < 20; i++) { if (done()) return; Thread.Sleep(50); }
    throw new Fail("access_denied", "the window did not " + what + "; if it runs as admin, use keys such as alt+f4 or win+down, or click its buttons by position");
  }
  static object Win(Dictionary<string, object> a) {
    string op = S(a, "op"); if (op == "list") return D("list", List());
    IntPtr h = Hwnd(S(a, "ref"));
    switch (op) {
      case "focus":
        if (IsIconic(h)) { ShowWindowAsync(h, 9); Thread.Sleep(200); }
        if (!SetForegroundWindow(h) || GetForegroundWindow() != h) {
          uint x, me = GetCurrentThreadId(), other = GetWindowThreadProcessId(GetForegroundWindow(), out x);
          AttachThreadInput(me, other, true); BringWindowToTop(h); SetForegroundWindow(h); AttachThreadInput(me, other, false); Thread.Sleep(100);
        }
        if (GetForegroundWindow() != h) throw new Fail("access_denied", "Windows refused to bring this window to the front");
        break;
      case "min": ShowWindowAsync(h, 6); Expect(delegate() { return IsIconic(h); }, "minimize"); break;
      case "max": ShowWindowAsync(h, 3); Expect(delegate() { return IsZoomed(h); }, "maximize"); break;
      case "restore": bool small = IsIconic(h); ShowWindowAsync(h, 9); Expect(delegate() { return !IsIconic(h) && (small || !IsZoomed(h)); }, "restore"); break;
      case "close": bool sent = PostMessage(h, 0x10, IntPtr.Zero, IntPtr.Zero); Expect(delegate() { return sent; }, "accept the close request");
        for (int i = 0; i < 40; i++) { if (!IsWindow(h) || !Seen(h)) return D("closed", true); Thread.Sleep(50); }
        return D("closed", false);
      case "move":
        object[] r = a.ContainsKey("rect") ? a["rect"] as object[] : null; if (r == null || r.Length != 4) throw new Fail("failed", "move needs rect [x,y,width,height]");
        bool moved = SetWindowPos(h, IntPtr.Zero, Convert.ToInt32(r[0]), Convert.ToInt32(r[1]), Convert.ToInt32(r[2]), Convert.ToInt32(r[3]), 0x14); Expect(delegate() { return moved; }, "move"); break;
      default: throw new Fail("failed", "unknown window op " + op);
    }
    return D("done", true);
  }
}

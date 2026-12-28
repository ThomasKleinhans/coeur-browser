"""Check what a screen reader finds in every view, with the tab-smoke build.

Needs Pillow, like scenes.py whose made-up views it uses. Reads the UI Automation
tree of the window as a screen reader does, and listens to the announcements.
The window stays on the display chosen with COEUR_BROWSER_SCREEN.
"""
import re
import argparse
import collections
import http.server
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
from pathlib import Path

from scenes import Handler

# Windows describes its interface in the library itself. This turns the description
# into an assembly, because the one of .NET does not hear the announcements.
BRIDGE = r"""
using System; using System.Reflection; using System.Reflection.Emit; using System.Runtime.InteropServices;
public class Sink : ITypeLibImporterNotifySink {
  public void ReportEvent(ImporterEventKind kind, int code, string message) { }
  public Assembly ResolveRef(object library) { return null; }
}
public static class Bridge {
  [DllImport("oleaut32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
  static extern void LoadTypeLibEx(string file, int kind, [MarshalAs(UnmanagedType.Interface)] out object library);
  public static void Make(string name) {
    object library; LoadTypeLibEx("UIAutomationCore.dll", 2, out library);
    new TypeLibConverter().ConvertTypeLibToAssembly(library, name, 0, new Sink(), null, null, "UIA", null).Save(name);
  }
}
"""
READER = r"""
using System; using System.Collections.Generic; using System.Threading; using System.Windows.Automation;
public class Ear : UIA.IUIAutomationNotificationEventHandler {
  public void HandleNotificationEvent(UIA.IUIAutomationElement sender, UIA.NotificationKind kind,
      UIA.NotificationProcessing processing, string text, string activity) {
    if (activity == "coeur") Reader.Say(sender.CurrentProcessId, "said", "", text);
  }
}
public static class Reader {
  static readonly object Turn = new object();
  public static void Say(int id, string kind, string a, string b) {
    lock (Turn) Console.WriteLine(id + "\t" + kind + "\t" + a + "\t" + b.Replace("\t", " ").Replace("\r", " ").Replace("\n", " "));
  }
  // One reader for all the browsers, as a computer has one screen reader.
  public static void Run(string ids, int seconds) {
    var ears = (UIA.IUIAutomation5)new UIA.CUIAutomation8();
    ears.AddNotificationEventHandler(ears.GetRootElement(), UIA.TreeScope.TreeScope_Subtree, null, new Ear());
    var threads = new List<Thread>();
    foreach (var id in ids.Split(',')) {
      var thread = new Thread(() => Watch(int.Parse(id), seconds));
      thread.Start(); threads.Add(thread);
    }
    foreach (var thread in threads) thread.Join();
  }
  static void Watch(int id, int seconds) {
    var mine = new PropertyCondition(AutomationElement.ProcessIdProperty, id);
    var end = DateTime.UtcNow.AddSeconds(seconds); var seen = new HashSet<string>();
    var cache = new CacheRequest { TreeScope = TreeScope.Element | TreeScope.Descendants, TreeFilter = Automation.ControlViewCondition };
    foreach (var p in new[] { AutomationElement.NameProperty, AutomationElement.ControlTypeProperty,
        AutomationElement.IsKeyboardFocusableProperty, AutomationElement.HasKeyboardFocusProperty }) cache.Add(p);
    while (DateTime.UtcNow < end) {
      try { System.Diagnostics.Process.GetProcessById(id); } catch (ArgumentException) { return; }
      try {
        var window = AutomationElement.RootElement.FindFirst(TreeScope.Children, mine);
        if (window != null) {
          string title = window.Current.Name;
          // A title read while it changes can be cut.
          Thread.Sleep(20);
          if (title != window.Current.Name) continue;
          if (System.Text.RegularExpressions.Regex.IsMatch(title, @"^Scene \d+ \w+ [\w-]+$") && seen.Add(title)) {
            Say(id, "view", title, "");
            Thread.Sleep(900);
            Walk(id, window.GetUpdatedCache(cache));
          }
        }
      } catch (ElementNotAvailableException) { }
      Thread.Sleep(60);
    }
  }
  static void Walk(int id, AutomationElement e) {
    var c = e.Cached;
    if (c.IsKeyboardFocusable) Say(id, c.HasKeyboardFocus ? "focus" : "stop", c.ControlType.ProgrammaticName.Substring(12), c.Name);
    foreach (AutomationElement child in e.CachedChildren) Walk(id, child);
  }
}
"""
SCRIPT = ("[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false); "
          "Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes; "
          "Add-Type -LiteralPath '{folder}\\uia.dll', '{folder}\\reader.dll'; 'ready'; [Reader]::Run([Console]::In.ReadLine(), 80)")
BUILD = ("Set-Location '{folder}'; [Environment]::CurrentDirectory = '{folder}'; "
         "Add-Type -TypeDefinition (Get-Content -Raw bridge.cs); [Bridge]::Make('uia.dll'); "
         "Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes; "
         "Add-Type -OutputAssembly reader.dll -ReferencedAssemblies UIAutomationClient, UIAutomationTypes, "
         "WindowsBase, '{folder}\\uia.dll' -TypeDefinition (Get-Content -Raw reader.cs)")
# What has to be heard when a view appears without the focus on a named control.
VIEWS = 55
# A page that asks for a permission waits while another window hides it, and only
# one window at a time has the keyboard.
ALONE = [[21], [31, 32, 33, 34]]
# Where the keyboard is after F6.
FOCUS = {"focus-address": "^Edit address", "focus-tabs": ", selected$"}
HEARD = {"menu": "Menu", "erase": "Erase", "quit": "download", "toast": "closed", "permission": "location",
         "passwords-remove": "Remove", "passwords-offer": "Save this password"}


def shell(command):
    run = subprocess.run(["powershell", "-Mta", "-NoProfile", "-Command", command], capture_output=True,
                         text=True, encoding="utf-8", errors="replace", timeout=100)
    assert not run.returncode, run.stderr
    return run.stdout


def read(exe, tools, url, parts):
    """Views with their controls and announcements. Each part has its browser."""
    # The reader takes seconds to start, so it is ready before the first view.
    reader = subprocess.Popen(["powershell", "-Mta", "-NoProfile", "-Command", SCRIPT.format(folder=tools)],
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8",
                              errors="replace")
    assert reader.stdout.readline().strip() == "ready"
    folder = Path(tempfile.mkdtemp(prefix="coeur-reader-"))
    apps = []
    try:
        for scenes in parts:
            home = folder / str(scenes[0])
            home.mkdir()
            env = dict(os.environ, COEUR_BROWSER_TAB_SMOKE="scenes", COEUR_BROWSER_PROFILE=str(home / "profile"),
                       COEUR_BROWSER_SCENES=",".join(map(str, scenes)), COEUR_BROWSER_SCENE_TIME="2600",
                       LOCALAPPDATA=str(home), APPDATA=str(home), COEUR_BROWSER_URL=url)
            apps.append(subprocess.Popen([exe], env=env))
        lines = reader.communicate(",".join(str(app.pid) for app in apps) + "\n", timeout=100)[0].splitlines()
    finally:
        reader.kill()
        for app in apps:
            subprocess.run(["taskkill", "/T", "/F", "/PID", str(app.pid)], capture_output=True)
        shutil.rmtree(folder, ignore_errors=True)
    views = {}
    for app in apps:
        view, early = None, []
        for line in lines:
            process, kind, role, name = (line.split("\t") + ["", "", ""])[:4]
            if process != str(app.pid):
                continue
            if kind == "view":
                view = views[role] = {"stops": [], "focus": [], "said": early}
                early = []
            elif kind == "said":
                # The title of a view changes last: after its controls were
                # read, words belong to the next one.
                (view["said"] if view and not view["stops"] else early).append(name)
            else:
                view["stops"].append((role, name))
                if kind == "focus":
                    view["focus"].append(name)
    return views


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", required=True)
    parser.add_argument("--show", action="store_true", help="print every control")
    args = parser.parse_args()
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    url = f"http://127.0.0.1:{server.server_port}/start"
    # The theme changes nothing here. Side by side, to stay under a minute.
    parts = [[index for index in range(VIEWS) if index not in sum(ALONE, [])][first::6] for first in range(6)]
    tools = Path(tempfile.mkdtemp(prefix="coeur-reader-"))
    (tools / "bridge.cs").write_text(BRIDGE)
    (tools / "reader.cs").write_text(READER)
    shell(BUILD.format(folder=tools))
    views = read(args.exe, tools, url, parts)
    for scenes in ALONE:
        views |= read(args.exe, tools, url, [scenes])
    server.shutdown()
    shutil.rmtree(tools, ignore_errors=True)
    problems = []
    for title, view in views.items():
        if args.show:
            print(title, json.dumps(view, ensure_ascii=False))
        name = title.split(" ", 3)[3]
        stops = [stop for stop in view["stops"] if stop[1] != title]
        # The panel itself holds the focus until a key chooses one of its buttons.
        unnamed = [role for role, text in stops if not text and role not in ("Group", "Pane")]
        twice = [stop for stop, count in collections.Counter(stops).items() if stop[1] and count > 1]
        said = " ".join(view["said"])
        if unnamed:
            problems.append(f"{title}: controls without a name {unnamed}")
        # The history can hold the same page twice.
        # The web page can keep saying that it has the keyboard.
        if name in FOCUS and not any(re.search(FOCUS[name], control) for control in view["focus"]):
            problems.append(f"{title}: the keyboard is on {view['focus']}")
        if twice and name != "history":
            problems.append(f"{title}: controls with the same name {twice}")
        if view["focus"] == [""] and not said:
            problems.append(f"{title}: nothing says what has appeared")
        if name in HEARD and HEARD[name] not in said:
            problems.append(f"{title}: heard {said!r} instead of {HEARD[name]!r}")
    if len(views) != VIEWS:
        problems.append(f"{len(views)} views read instead of {VIEWS}")
    print("\n".join(problems))
    print(f"{'FAIL' if problems else 'PASS'} {len(views)} views, {sum(len(v['stops']) for v in views.values())} controls")
    sys.exit(bool(problems))


if __name__ == "__main__":
    main()

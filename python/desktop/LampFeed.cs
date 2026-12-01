using System;
using System.Collections;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using Microsoft.Win32;

namespace EFishientDesktop
{
    internal sealed class LampSession
    {
        public string Id;
        public string Title;
        public string State;
        public string Observation, Turn, ToolKind;
        public double? AgeSeconds, StateAgeSeconds;
    }

    internal sealed class LampSnapshot : List<LampSession>
    {
        internal readonly HashSet<string> DeletedSessions = new HashSet<string>(StringComparer.Ordinal);
        internal bool Enhanced, IsEFishient, LiveCalls, SessionDeletes;
    }

    internal sealed class LampFeed : IDisposable
    {
        private const int PrimaryPort = 8765, CompanionPort = 8766;
        private const string FeatureHeader = "X-StackLamp-Tool-Kinds";
        private const string LiveCallsHeader = "X-StackLamp-Live-Calls";
        private const string SessionDeletesHeader = "X-StackLamp-Session-Deletes";
        private const int TimeoutMs = 3200;
        private const int MaxCharacters = 1024 * 1024;
        private static readonly object StartLock = new object();
        private static readonly Stopwatch StartupClock = Stopwatch.StartNew();
        private static readonly Dictionary<int, long> NextStart = new Dictionary<int, long>();
        private long nextCompanionProbe;
        private readonly LiveToolOverlay liveTools = new LiveToolOverlay(
            () => StartPython("observe-tools", true), line => Parse(line));

        public Task<LampSnapshot> ReadAsync()
        {
            return Task.Run((Func<LampSnapshot>)Read);
        }

        private LampSnapshot Read()
        {
            LampSnapshot primary;
            try { primary = Fetch(PrimaryPort, false); }
            catch (WebException error) {
                LampSnapshot companion = TryCompanion(false);
                if (companion != null) {
                    if (ConnectionRefused(error)) QueueStart(PrimaryPort);
                    return WithLiveTools(companion, companion);
                }
                if (!ConnectionRefused(error) || !ReserveStart(PrimaryPort) || !StartReceiver(PrimaryPort)) throw;
                Thread.Sleep(200);
                primary = Fetch(PrimaryPort, false);
            }
            if (primary.Enhanced || primary.LiveCalls || !primary.IsEFishient) return WithLiveTools(primary, primary);
            LampSnapshot enhanced = TryCompanion(true);
            return enhanced == null ? WithLiveTools(primary, primary) :
                WithLiveTools(MergeSnapshots(primary, enhanced), enhanced);
        }

        public void Dispose() { liveTools.Dispose(); }

        private LampSnapshot WithLiveTools(LampSnapshot rows, LampSnapshot receiver)
        {
            if (!receiver.IsEFishient || (receiver.LiveCalls && receiver.SessionDeletes)) {
                liveTools.Stop();
                return rows;
            }
            bool reused;
            LampSnapshot native = liveTools.Read(rows, out reused);
            if (native != null) rows.DeletedSessions.UnionWith(native.DeletedSessions);
            if (receiver.LiveCalls) return rows;
            if (native == null || native.Count == 0) return rows;
            var merged = rows.ToDictionary(row => row.Id, StringComparer.Ordinal);
            bool changed = false;
            foreach (LampSession tool in native) {
                bool recent = tool.Observation == "recent_tool";
                if (tool.State != "working" || (recent ? reused : tool.Observation != "running_tool")) continue;
                LampSession old;
                merged.TryGetValue(tool.Id, out old);
                if (old != null) {
                    if ((old.State != "waiting" && old.State != "working") ||
                        (!String.IsNullOrEmpty(tool.Turn) && !String.IsNullOrEmpty(old.Turn) && tool.Turn != old.Turn)) continue;
                    if (reused && old.Observation == "recent_tool") continue;
                    if (recent) {
                        // A closed call never displaces another call still running.
                        if (old.State == "working") {
                            if (old.Observation == "recent_tool" && old.ToolKind == null) old.ToolKind = tool.ToolKind;
                            continue;
                        }
                        // Earlier builds displayed the SQLite observer's open turn
                        // without serializing its ID. Hook-only waiting has no such evidence.
                        if (String.IsNullOrEmpty(tool.Turn) ||
                            (String.IsNullOrEmpty(old.Turn) && old.Observation != "open_turn")) continue;
                    }
                    old.ToolKind = (old.Observation == "recent_tool" ? null : old.ToolKind) ?? tool.ToolKind;
                    old.State = "working";
                    old.Observation = tool.Observation;
                    old.AgeSeconds = tool.AgeSeconds;
                    old.StateAgeSeconds = null;
                    if (!String.IsNullOrEmpty(tool.Turn)) old.Turn = tool.Turn;
                } else merged[tool.Id] = tool;
                changed = true;
            }
            if (changed) {
                var sorted = Ordered(merged.Values);
                rows.Clear();
                rows.AddRange(sorted);
            }
            return rows;
        }

        private LampSnapshot TryCompanion(bool mayStart)
        {
            long now = StartupClock.ElapsedMilliseconds;
            if (now < Interlocked.Read(ref nextCompanionProbe)) return null;
            int retry = 15000;
            try { return Fetch(CompanionPort, true); }
            catch (WebException error) {
                if (ConnectionRefused(error)) retry = mayStart && QueueStart(CompanionPort) ? 800 : 5000;
            }
            catch (IOException) { }
            catch (InvalidDataException) { }
            catch (ArgumentException) { }
            catch (InvalidOperationException) { }
            Interlocked.Exchange(ref nextCompanionProbe, StartupClock.ElapsedMilliseconds + retry);
            return null;
        }

        private static LampSnapshot MergeSnapshots(LampSnapshot primary, LampSnapshot enhanced)
        {
            var rows = enhanced.ToDictionary(row => row.Id, StringComparer.Ordinal);
            foreach (LampSession old in primary) {
                LampSession current;
                if (!rows.TryGetValue(old.Id, out current)) { rows[old.Id] = old; continue; }
                if (current.State == "attention") continue;
                bool knownTurns = !String.IsNullOrEmpty(old.Turn) && !String.IsNullOrEmpty(current.Turn);
                if (knownTurns && old.Turn != current.Turn) continue;
                bool terminal = old.State == "stopped" &&
                    (knownTurns || old.AgeSeconds.GetValueOrDefault() <= (current.AgeSeconds ?? Double.MaxValue));
                if (old.State == "attention" || terminal) rows[old.Id] = old;
            }
            // Approvals and completed turns can predate dual delivery.
            var merged = new LampSnapshot();
            merged.AddRange(Ordered(rows.Values));
            merged.DeletedSessions.UnionWith(primary.DeletedSessions);
            merged.DeletedSessions.UnionWith(enhanced.DeletedSessions);
            return merged;
        }

        private static List<LampSession> Ordered(IEnumerable<LampSession> rows)
        {
            return rows.OrderBy(row => row.State == "attention" ? 0 : row.State == "working" ? 1
                : row.State == "waiting" ? 2 : 3).ThenBy(row => row.AgeSeconds ?? Double.MaxValue)
                .ThenBy(row => row.Id, StringComparer.Ordinal).ToList();
        }

        private static LampSnapshot Fetch(int port, bool requireEnhanced)
        {
            var request = (HttpWebRequest)WebRequest.Create("http://127.0.0.1:" + port + "/api/state");
            request.Proxy = null;
            request.AllowAutoRedirect = false;
            request.Accept = "application/json";
            request.Timeout = TimeoutMs;
            request.ReadWriteTimeout = TimeoutMs;
            using (var deadline = new Timer(_ => request.Abort(), null, TimeoutMs, Timeout.Infinite))
            using (var response = GetResponse(request))
            {
                if (response.StatusCode != HttpStatusCode.OK)
                    throw new InvalidDataException("Unexpected receiver status: " + (int)response.StatusCode);
                bool enhanced = response.Headers[FeatureHeader] == "1";
                if (requireEnhanced && !enhanced) throw new InvalidDataException("Missing eFishient tool capability.");
                using (var reader = new StreamReader(response.GetResponseStream(), Encoding.UTF8))
                {
                    var json = new StringBuilder();
                    var buffer = new char[4096];
                    int read;
                    while ((read = reader.Read(buffer, 0, buffer.Length)) != 0)
                    {
                        if (json.Length + read > MaxCharacters)
                            throw new InvalidDataException("Receiver response too large.");
                        json.Append(buffer, 0, read);
                    }
                    LampSnapshot snapshot = Parse(json.ToString());
                    snapshot.Enhanced = enhanced;
                    snapshot.LiveCalls = response.Headers[LiveCallsHeader] == "1";
                    snapshot.SessionDeletes = response.Headers[SessionDeletesHeader] == "1";
                    return snapshot;
                }
            }
        }

        private static HttpWebResponse GetResponse(HttpWebRequest request)
        {
            try { return (HttpWebResponse)request.GetResponse(); }
            catch (WebException error)
            {
                if (error.Response != null) error.Response.Close();
                throw;
            }
        }

        private static LampSnapshot Parse(string json)
        {
            var parser = new JavaScriptSerializer { MaxJsonLength = MaxCharacters };
            var root = parser.DeserializeObject(json) as Dictionary<string, object>;
            object value;
            if (root == null || !root.TryGetValue("session_states", out value) || !(value is IList))
                throw new InvalidDataException("Receiver response has no session list.");

            string stateName = Field(root, "state");
            var sessions = new LampSnapshot { IsEFishient = root.ContainsKey("sessions") && root.ContainsKey("session") &&
                (stateName == "working" || stateName == "waiting" || stateName == "attention" ||
                 stateName == "stopped" || stateName == "offline") };
            object deleted;
            if (root.TryGetValue("deleted_sessions", out deleted) && deleted is IList) {
                sessions.SessionDeletes = true;
                foreach (object entry in (IList)deleted) {
                    string id = entry as string;
                    if (!String.IsNullOrWhiteSpace(id)) sessions.DeletedSessions.Add(id);
                }
            }
            var seen = new HashSet<string>(StringComparer.Ordinal);
            foreach (var entry in (IList)value)
            {
                var row = entry as Dictionary<string, object>;
                if (row == null || Field(row, "source") != "codex") continue;
                string id = Field(row, "session");
                if (id.Length == 0 || seen.Contains(id)) continue;
                string state = Field(row, "state");
                switch (state)
                {
                    case "working": case "waiting": case "attention": case "stopped": case "offline": break;
                    default: throw new InvalidDataException("Unknown Codex session state.");
                }
                string title = Field(row, "session_title");
                string kind = Field(row, "tool_kind");
                sessions.Add(new LampSession {
                    Id = id, Title = title.Length == 0 ? "未命名会话" : title,
                    State = state, Observation = Field(row, "observation"), Turn = Field(row, "turn"),
                    ToolKind = state == "working" && (kind == "local" || kind == "network") ? kind : null,
                    AgeSeconds = Age(row, "age"), StateAgeSeconds = Age(row, "state_age")
                });
                seen.Add(id);
            }
            return sessions;
        }

        private static string Field(Dictionary<string, object> row, string name)
        {
            object value;
            return row.TryGetValue(name, out value) && value is string ? ((string)value).Trim() : "";
        }

        private static double? Age(Dictionary<string, object> row, string name)
        {
            object value;
            if (!row.TryGetValue(name, out value) ||
                !(value is int || value is long || value is decimal || value is double)) return null;
            double seconds = Convert.ToDouble(value);
            return seconds >= 0 && !Double.IsInfinity(seconds) ? (double?)seconds : null;
        }

        private static bool ConnectionRefused(WebException error)
        {
            if (error.Status != WebExceptionStatus.ConnectFailure) return false;
            for (Exception cause = error.InnerException; cause != null; cause = cause.InnerException)
            {
                var socket = cause as SocketException;
                if (socket != null && socket.SocketErrorCode == SocketError.ConnectionRefused) return true;
            }
            return false;
        }

        private static bool ReserveStart(int port)
        {
            lock (StartLock)
            {
                long next, now = StartupClock.ElapsedMilliseconds;
                if (NextStart.TryGetValue(port, out next) && now < next) return false;
                NextStart[port] = now + 30000;
                return true;
            }
        }

        private static bool QueueStart(int port)
        {
            if (!ReserveStart(port)) return false;
            ThreadPool.QueueUserWorkItem(delegate {
                try { StartReceiver(port); }
                catch (Exception error) { Trace.WriteLine("eFishient receiver startup: " + error.Message); }
            });
            return true;
        }

        private static bool StartReceiver(int port)
        {
            string arguments = "serve --source codex --follow-codex" + (port == PrimaryPort ? "" : " --port " + port);
            using (var receiver = StartPython(arguments, false)) { return receiver != null; }
        }

        private static Process StartPython(string arguments, bool stdio)
        {
            string root = AppDomain.CurrentDomain.BaseDirectory;
            string script = Path.Combine(root, "efishient.py");
            if (!File.Exists(script)) script = Path.Combine(root, "stacklamp.py");
            if (!File.Exists(script)) throw new FileNotFoundException("Cannot find eFishient receiver.", script);

            string portable = Path.Combine(root, "runtime", stdio ? "python.exe" : "pythonw.exe");
            bool bundled = File.Exists(portable);
            IEnumerable<string> candidates = bundled ? new[] { portable } : PythonExecutables(stdio);
            foreach (string executable in candidates)
            {
                string name = Path.GetFileNameWithoutExtension(executable);
                string prefix = (name == "py" || name == "pyw") ? "-3 " : "";
                // The packaged ._pth includes its parent so this also verifies sibling imports.
                string modules = bundled ? "sqlite3, sys, codex_activity" : "sqlite3, sys";
                var start = new ProcessStartInfo {
                    FileName = executable, WorkingDirectory = root, UseShellExecute = false,
                    CreateNoWindow = true, WindowStyle = ProcessWindowStyle.Hidden,
                    Arguments = prefix + "-I -B -c \"import " + modules + "; sys.exit(sys.version_info < (3, 10))\""
                };
                try
                {
                    using (var probe = Process.Start(start))
                    {
                        if (!probe.WaitForExit(bundled ? 5000 : 1800))
                        {
                            try { probe.Kill(); } catch (InvalidOperationException) { }
                            continue;
                        }
                        if (probe.ExitCode != 0) continue;
                    }
                    // Keep the script directory importable for its sibling codex_activity.py.
                    start.Arguments = prefix + "-E -s -B " + (stdio ? "-X utf8 -u " : "") + "\"" + script + "\" " + arguments;
                    if (stdio) {
                        start.RedirectStandardInput = start.RedirectStandardOutput = true;
                        start.StandardOutputEncoding = new UTF8Encoding(false);
                    }
                    return Process.Start(start);
                }
                catch (Win32Exception error)
                {
                    if (bundled) throw new IOException("Cannot launch the bundled Python: " + portable, error);
                    // Try the next installed interpreter in a source checkout.
                }
            }
            if (bundled) throw new InvalidDataException("The bundled Python must load sqlite3 and codex_activity with Python 3.10+: " + portable);
            throw new FileNotFoundException("Cannot start a Python 3.10+ interpreter for eFishient.");
        }

        private static IEnumerable<string> PythonExecutables(bool stdio)
        {
            var dirs = new List<string>((Environment.GetEnvironmentVariable("PATH") ?? "").Split(Path.PathSeparator));
            dirs.Add(Environment.GetFolderPath(Environment.SpecialFolder.Windows));
            // python.org installations can register their real directory without adding it to PATH.
            foreach (RegistryKey hive in new[] { Registry.CurrentUser, Registry.LocalMachine })
            {
                try
                {
                    using (var core = hive.OpenSubKey(@"Software\Python\PythonCore"))
                    {
                        if (core == null) continue;
                        foreach (string version in core.GetSubKeyNames())
                        {
                            using (var install = core.OpenSubKey(version + @"\InstallPath"))
                            {
                                string location = install == null ? null : install.GetValue("") as string;
                                if (!String.IsNullOrWhiteSpace(location)) dirs.Add(location);
                            }
                        }
                    }
                }
                catch (System.Security.SecurityException) { /* PATH is still available. */ }
                catch (UnauthorizedAccessException) { /* PATH is still available. */ }
            }
            string aliases = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                "Microsoft", "WindowsApps");
            var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (string file in stdio ? new[] { "python.exe", "py.exe" } :
                new[] { "pythonw.exe", "pyw.exe", "python.exe", "py.exe" })
            {
                foreach (string raw in dirs)
                {
                    string dir = Environment.ExpandEnvironmentVariables(raw.Trim().Trim('"'));
                    if (!Path.IsPathRooted(dir)) continue;
                    // The Windows Store aliases can open the store instead of running Python.
                    if (String.Equals(dir.TrimEnd('\\', '/'), aliases, StringComparison.OrdinalIgnoreCase)) continue;
                    string path = Path.Combine(dir, file);
                    if (seen.Add(path) && File.Exists(path)) yield return path;
                }
            }
        }
    }
}

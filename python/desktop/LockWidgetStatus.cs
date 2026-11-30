using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Text;
using System.Web.Script.Serialization;

namespace EFishientDesktop
{
    // User-session data shared with the separately installed Windows widget.
    // Only the counts below can cross this boundary.
    internal sealed class LockWidgetStatus
    {
        internal struct Counts
        {
            internal bool Enabled, Online;
            internal int Attention, Working, Waiting, Stopped;
            internal string ToolKind;

            internal void Add(string state, string toolKind)
            {
                switch (state) {
                    case "attention": Attention++; break;
                    case "waiting": Waiting++; break;
                    case "stopped": Stopped++; break;
                    case "working":
                        string kind = toolKind == "local" || toolKind == "network" ? toolKind : null;
                        if (++Working == 1) ToolKind = kind;
                        else if (ToolKind != kind) ToolKind = null;
                        break;
                }
            }
        }

        private readonly string file;
        private readonly Stopwatch clock = Stopwatch.StartNew();
        private Counts? published;
        private long lastWrite;

        internal LockWidgetStatus(string file) { this.file = file; }

        internal void Publish(bool enabled, bool online, Counts counts)
        {
            if (!enabled && published.HasValue && !published.Value.Enabled) return;
            if (!enabled || !online) counts = new Counts();
            counts.Enabled = enabled;
            counts.Online = enabled && online;
            if (published.HasValue && published.Value.Equals(counts) && clock.ElapsedMilliseconds - lastWrite < 15000) return;
            // An installation which has never shared state needs no status file.
            // If a previous process left one, withdraw the counts even on startup.
            if (!enabled && !published.HasValue && !File.Exists(file)) { published = counts; return; }

            string temp = file + "." + Guid.NewGuid().ToString("N") + ".tmp";
            try {
                Directory.CreateDirectory(Path.GetDirectoryName(file));
                var snapshot = new Dictionary<string, object> {
                    { "v", 1 }, { "enabled", counts.Enabled }, { "online", counts.Online },
                    { "updatedUtc", (long)(DateTime.UtcNow - new DateTime(1970, 1, 1)).TotalSeconds },
                    { "attention", counts.Attention }, { "working", counts.Working },
                    { "waiting", counts.Waiting }, { "stopped", counts.Stopped }
                };
                if (counts.ToolKind != null) snapshot.Add("toolKind", counts.ToolKind);
                File.WriteAllText(temp, new JavaScriptSerializer().Serialize(snapshot), new UTF8Encoding(false));
                if (File.Exists(file)) File.Replace(temp, file, null); else File.Move(temp, file);
                published = counts;
                lastWrite = clock.ElapsedMilliseconds;
            }
            catch (IOException) { /* The next snapshot retries the latest state. */ }
            catch (UnauthorizedAccessException) { }
            finally {
                try { if (File.Exists(temp)) File.Delete(temp); }
                catch (IOException) { }
                catch (UnauthorizedAccessException) { }
            }
        }
    }
}

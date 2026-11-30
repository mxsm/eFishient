using System;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Web.Script.Serialization;

namespace EFishientDesktop
{
    // Older receivers still own their hook/approval history. A single, private
    // stdio child supplies live-call and deletion evidence while those receivers run.
    internal sealed class LiveToolOverlay : IDisposable
    {
        private readonly Func<Process> start;
        private readonly Func<string, LampSnapshot> parse;
        private readonly Stopwatch clock = Stopwatch.StartNew();
        private readonly object gate = new object();
        private Process child;
        private Task<LampSnapshot> pending;
        private long deadline, retryAt;
        private LampSnapshot previous;
        private long observedAt;
        private int generation;
        private bool disposed, acceptsSessionIds;

        internal LiveToolOverlay(Func<Process> start, Func<string, LampSnapshot> parse)
        {
            this.start = start;
            this.parse = parse;
        }

        internal LampSnapshot Read(LampSnapshot rows, out bool reused)
        {
            reused = false;
            Task<LampSnapshot> request;
            lock (gate) {
                if (disposed || clock.ElapsedMilliseconds < retryAt) return null;
                if (pending == null) {
                    int version = generation;
                    deadline = clock.ElapsedMilliseconds + (child == null ? 8000 : 3200);
                    // Older packaged helpers understand only the literal command.
                    string command = acceptsSessionIds ? "snapshot " +
                        new JavaScriptSerializer().Serialize(rows.Select(row => row.Id).ToArray()) : "snapshot";
                    pending = Task.Run(() => Request(version, command));
                }
                request = pending;
            }
            // An existing approval or a stopped row should not wait for a busy
            // database or for Python's first startup. Later polls can collect it.
            bool ready = request.Wait(100);
            lock (gate) {
                if (pending != request) return null;
                if (ready && clock.ElapsedMilliseconds < deadline && request.Result != null) {
                    pending = null;
                    observedAt = clock.ElapsedMilliseconds;
                    previous = request.Result;
                    acceptsSessionIds = previous.SessionDeletes;
                    return previous;
                }
                if (ready || clock.ElapsedMilliseconds >= deadline) {
                    StopLocked();
                    retryAt = clock.ElapsedMilliseconds + 30000;
                }
                else if (previous != null && clock.ElapsedMilliseconds - observedAt <= 1300) {
                    reused = true;
                    var last = previous;
                    previous = null;
                    return last;
                }
                return null;
            }
        }

        private LampSnapshot Request(int version, string command)
        {
            try {
                Process observer;
                lock (gate) {
                    if (version != generation || disposed) return null;
                    observer = child;
                }
                if (observer == null) {
                    observer = start();
                    lock (gate) {
                        if (version != generation || disposed) { Close(observer); return null; }
                        child = observer;
                    }
                }
                observer.StandardInput.WriteLine(command);
                observer.StandardInput.Flush();
                string line = observer.StandardOutput.ReadLine();
                return line == null ? null : parse(line);
            }
            catch (Exception error) {
                Trace.WriteLine("eFishient live tool observer: " + error.Message);
                return null;
            }
        }

        private static void Close(Process owned)
        {
            if (owned == null) return;
            using (owned) {
                try { owned.StandardInput.Close(); } catch (IOException) { } catch (InvalidOperationException) { }
                try { if (!owned.WaitForExit(50)) owned.Kill(); }
                catch (InvalidOperationException) { } catch (Win32Exception) { }
            }
        }

        private void StopLocked()
        {
            generation++;
            pending = null;
            previous = null;
            acceptsSessionIds = false;
            Close(child);
            child = null;
        }

        internal void Stop()
        {
            lock (gate) {
                if (child != null || pending != null) StopLocked();
                retryAt = 0;
            }
        }

        public void Dispose()
        {
            lock (gate) { disposed = true; StopLocked(); }
        }
    }
}

using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Web.Script.Serialization;
using System.Windows.Media.Imaging;

namespace EFishientDesktop
{
    internal static class SpritePainter
    {
        // Property names correspond to the embedded JSON produced from walklight-frames.js.
        public sealed class ClipSpec
        {
            public string Image { get; set; }
            public int[][] Frames { get; set; }
            public float[][] Anchors { get; set; }
            public float[][] BodyMarks { get; set; }
            public float[][] Lens { get; set; }
            public float StrideLength { get; set; }
            public int[][] TurnFrames { get; set; }
            public Dictionary<string, int[]> Actions { get; set; }
            public Dictionary<string, WaitCue[]> Cues { get; set; }
            public WaitChoice[] Thinking { get; set; }
            public float[][] TurnAnchors { get; set; }
            public double? TurnEntryPhase { get; set; }
            public float ReferenceHeight { get; set; }
            public float Scale { get; set; }
            public double Fps { get; set; }
            public bool? PingPong { get; set; }
            public int? Poster { get; set; }
        }

        private struct Frame
        {
            internal Rectangle Source;
            internal PointF Foot;
            internal RectangleF Lens;
        }

        private sealed class Clip
        {
            internal Bitmap Image;
            internal Frame[] Frames;
            internal BodyLine? BodyMarks;
            internal double Rate, StopTime;
            internal float Height, Scale, Reach, Above, Below;
            internal bool PingPong, CropBeforeScaling;
            internal int Poster;
            internal float StrideLength;
            internal double TurnEntryPhase;
            internal Clip Turn;
            internal Dictionary<string, int[]> Actions;
            internal Dictionary<string, WaitCue[]> Cues;
            internal readonly Dictionary<long, LinkedListNode<ScaledFrame>> Scaled =
                new Dictionary<long, LinkedListNode<ScaledFrame>>();
        }

        private sealed class ScaledFrame
        {
            internal Clip Clip;
            internal long Key, Bytes;
            internal Bitmap Bitmap;
        }

        private sealed class Catalog : IDisposable
        {
            internal readonly Dictionary<string, Bitmap> Images = new Dictionary<string, Bitmap>();
            internal readonly Dictionary<string, Clip> Clips = new Dictionary<string, Clip>();
            internal WaitChoice[] Thinking;
            internal double ThinkingPeriodMs;
            private readonly LinkedList<ScaledFrame> recent = new LinkedList<ScaledFrame>();
            private long bytes;
            private const long Budget = 48 * 1024 * 1024;
            internal BlendLayer From, To;

            internal void SizeBlendLayers(Size size)
            {
                if (From != null && To != null && From.Image.Width >= size.Width && From.Image.Height >= size.Height) return;
                if (From != null) From.Dispose();
                if (To != null) To.Dispose();
                From = To = null;
                From = new BlendLayer(size);
                To = new BlendLayer(size);
            }

            // Downsample once at slightly above the screen size. Pose transforms then
            // sample this small premultiplied tile, not the full illustration sheet.
            internal Bitmap FrameFor(Clip clip, int index, float scale)
            {
                int bucket = Math.Max(1, Math.Min(32, (int)Math.Ceiling(scale * 1.4 * 32)));
                long key = (long)bucket << 32 | (uint)index;
                LinkedListNode<ScaledFrame> node;
                if (clip.Scaled.TryGetValue(key, out node))
                {
                    if (recent.First != node) { recent.Remove(node); recent.AddFirst(node); }
                    return node.Value.Bitmap;
                }
                Rectangle src = clip.Frames[index].Source;
                int w = Math.Max(1, (int)Math.Ceiling(src.Width * bucket / 32.0));
                int h = Math.Max(1, (int)Math.Ceiling(src.Height * bucket / 32.0));
                long size = (long)(w + 2) * (h + 2) * 4;
                if (size > Budget) return null;
                while (bytes + size > Budget && recent.Last != null)
                {
                    ScaledFrame old = recent.Last.Value;
                    old.Clip.Scaled.Remove(old.Key); recent.RemoveLast();
                    bytes -= old.Bytes; old.Bitmap.Dispose();
                }
                Bitmap tile = new Bitmap(w + 2, h + 2, PixelFormat.Format32bppPArgb);
                try
                {
                    using (Graphics painter = Graphics.FromImage(tile))
                    {
                        painter.CompositingMode = CompositingMode.SourceCopy;
                        painter.InterpolationMode = InterpolationMode.HighQualityBicubic;
                        painter.PixelOffsetMode = PixelOffsetMode.HighQuality;
                        Rectangle dest = new Rectangle(1, 1, w, h);
                        if (clip.CropBeforeScaling && clip.Image.PixelFormat == PixelFormat.Format8bppIndexed) {
                            // GDI+ otherwise expands much more of the indexed
                            // atlas on every cache miss. Keep the filter's halo
                            // so the filter can sample past each frame's edge.
                            int padding = (int)Math.Ceiling(3 * 32.0 / bucket);
                            Rectangle crop = src;
                            crop.Inflate(padding, padding);
                            crop.Intersect(new Rectangle(0, 0, clip.Image.Width, clip.Image.Height));
                            using (Bitmap region = clip.Image.Clone(crop, clip.Image.PixelFormat)) {
                                src.Offset(-crop.X, -crop.Y);
                                painter.DrawImage(region, dest, src, GraphicsUnit.Pixel);
                            }
                        } else painter.DrawImage(clip.Image, dest, src, GraphicsUnit.Pixel);
                    }
                    ScaledFrame fresh = new ScaledFrame { Clip = clip, Key = key, Bytes = size, Bitmap = tile };
                    clip.Scaled.Add(key, recent.AddFirst(fresh));
                    bytes += size;
                    return tile;
                }
                catch { tile.Dispose(); throw; }
            }
            public void Dispose()
            {
                if (From != null) From.Dispose();
                if (To != null) To.Dispose();
                foreach (ScaledFrame frame in recent) frame.Bitmap.Dispose();
                recent.Clear();
                foreach (Bitmap image in Images.Values) image.Dispose();
                Images.Clear();
                Clips.Clear();
            }
        }

        private sealed class BlendLayer : IDisposable
        {
            internal readonly byte[] Pixels;
            internal readonly Bitmap Image;
            private GCHandle pin;
            internal BlendLayer(Size size)
            {
                int stride = checked(size.Width * 4);
                Pixels = new byte[checked(stride * size.Height)];
                pin = GCHandle.Alloc(Pixels, GCHandleType.Pinned);
                try { Image = new Bitmap(size.Width, size.Height, stride, PixelFormat.Format32bppPArgb, pin.AddrOfPinnedObject()); }
                catch { pin.Free(); throw; }
            }
            public void Dispose() { Image.Dispose(); pin.Free(); }
        }

        private struct Pose
        {
            internal int Index;
            internal Clip Thought;
            internal double X, Y, ScaleX, ScaleY, Angle, Dim, Signal;
        }

        private const double Tau = 2 * Math.PI;
        private static readonly object DrawLock = new object();
        private static readonly Lazy<Catalog> Art = new Lazy<Catalog>(LoadCatalog);

        static SpritePainter()
        {
            AppDomain.CurrentDomain.ProcessExit += delegate
            {
                lock (DrawLock) { if (Art.IsValueCreated) Art.Value.Dispose(); }
            };
        }

        private static Stream Resource(string name)
        {
            Stream stream = typeof(SpritePainter).Assembly.GetManifestResourceStream(name);
            if (stream == null) throw new InvalidDataException("Missing Walklight resource: " + name);
            return stream;
        }

        private static Bitmap DecodeImage(string name)
        {
            using (Stream stream = Resource(name))
            {
                // The atlases have an alpha palette. GDI+ expands these PNGs
                // to four bytes per pixel; WIC lets all sessions share the
                // original one-byte indices. Only visible tiles become PArgb.
                BitmapFrame frame = BitmapDecoder.Create(stream, BitmapCreateOptions.PreservePixelFormat,
                    BitmapCacheOption.None).Frames[0];
                bool indexed = frame.Format == System.Windows.Media.PixelFormats.Indexed8 && frame.Palette != null;
                BitmapSource source = frame;
                if (!indexed)
                    source = new FormatConvertedBitmap(frame, System.Windows.Media.PixelFormats.Pbgra32, null, 0);
                Bitmap texture = new Bitmap(frame.PixelWidth, frame.PixelHeight,
                    indexed ? PixelFormat.Format8bppIndexed : PixelFormat.Format32bppPArgb);
                try {
                    if (indexed) {
                        ColorPalette palette = texture.Palette;
                        var colors = frame.Palette.Colors;
                        for (int i = 0; i < colors.Count; i++) {
                            var c = colors[i];
                            palette.Entries[i] = Color.FromArgb(c.A, c.R, c.G, c.B);
                        }
                        texture.Palette = palette;
                    }
                    Rectangle bounds = new Rectangle(0, 0, texture.Width, texture.Height);
                    BitmapData pixels = texture.LockBits(bounds, ImageLockMode.WriteOnly, texture.PixelFormat);
                    try {
                        source.CopyPixels(System.Windows.Int32Rect.Empty, pixels.Scan0,
                            checked(pixels.Stride * texture.Height), pixels.Stride);
                    }
                    finally { texture.UnlockBits(pixels); }
                    return texture;
                }
                catch { texture.Dispose(); throw; }
            }
        }

        private static Catalog LoadCatalog()
        {
            Dictionary<string, ClipSpec> specs;
            using (StreamReader reader = new StreamReader(Resource("walklight-frames.json")))
                specs = new JavaScriptSerializer().Deserialize<Dictionary<string, ClipSpec>>(reader.ReadToEnd());

            Catalog result = new Catalog();
            try
            {
                foreach (string state in new[] { "working", "waiting", "attention", "stopped", "offline" })
                    LoadClip(result, state, specs[state]);
                foreach (string variant in new[] { "local_tool", "network_tool", "walk_patrol", "walk_brisk", "walk_scout",
                    "think_balance", "think_angle", "think_thread", "think_fold", "think_dual_revolvers" })
                {
                    ClipSpec spec;
                    if (!specs.TryGetValue(variant, out spec) || spec == null || String.IsNullOrEmpty(spec.Image)) continue;
                    try { LoadClip(result, variant, spec); }
                    catch (InvalidDataException) { } // An older package may only embed the five base poses.
                    catch (FileFormatException) { }
                    catch (NotSupportedException) { } // WIC could not decode this optional texture.
                    catch (ArgumentException) { }
                }
                var choices = new List<WaitChoice>();
                var names = new HashSet<string>();
                foreach (WaitChoice choice in specs["waiting"].Thinking ?? new WaitChoice[0]) {
                    if (choice == null || String.IsNullOrEmpty(choice.Action) || Double.IsNaN(choice.Duration) ||
                        Double.IsInfinity(choice.Duration) || Math.Round(choice.Duration * 1000) <= 0 ||
                        !(result.Clips.ContainsKey(choice.Action) || (specs["waiting"].Actions != null &&
                            specs["waiting"].Actions.ContainsKey(choice.Action))) || !names.Add(choice.Action)) continue;
                    choices.Add(choice);
                    result.ThinkingPeriodMs += Math.Round(choice.Duration * 1000);
                }
                result.Thinking = choices.ToArray();
                return result;
            }
            catch { result.Dispose(); throw; }
        }

        private static void LoadClip(Catalog catalog, string name, ClipSpec spec)
        {
            Bitmap image;
            if (!catalog.Images.TryGetValue(spec.Image, out image)) {
                image = DecodeImage(spec.Image);
                catalog.Images.Add(spec.Image, image);
            }
            catalog.Clips.Add(name, MakeClip(name, spec, image));
        }

        internal static string VisualFor(string state, string toolKind)
        {
            if (state != "working" || !Art.IsValueCreated) return state;
            string clip = ToolClip(toolKind);
            return clip != null && Art.Value.Clips.ContainsKey(clip) ? clip : state;
        }

        internal static string ToolClip(string kind)
        {
            return kind == "local" ? "local_tool" : kind == "network" ? "network_tool" : null;
        }

        internal static bool ToolTiming(string name, out double period, out double frameTime)
        {
            period = frameTime = 0;
            Clip clip;
            if (!Art.IsValueCreated || !Art.Value.Clips.TryGetValue(name, out clip)) return false;
            frameTime = 1 / clip.Rate;
            period = (clip.PingPong && clip.Frames.Length > 1 ? 2 * clip.Frames.Length - 2 : clip.Frames.Length) * frameTime;
            return true;
        }

        private static float[] At(float[][] values, int i, int count)
        {
            if (values == null || i >= values.Length || values[i] == null || values[i].Length != count)
                return null;
            return values[i];
        }

        private static bool IsWalkVariant(string name)
        {
            return name != null && name.StartsWith("walk_", StringComparison.Ordinal);
        }

        private static Clip MakeClip(string state, ClipSpec spec, Bitmap image)
        {
            if (spec.Frames == null || spec.Frames.Length == 0) throw new InvalidDataException("Missing sprite frames: " + state);
            int n = spec.Frames.Length;
            Clip clip = new Clip { Image = image, Frames = new Frame[n] };
            float[] crown = At(spec.BodyMarks, 0, 2), foot = At(spec.BodyMarks, 1, 2);
            if (crown != null && foot != null && foot[1] > crown[1])
                clip.BodyMarks = new BodyLine { Crown = new PointF(crown[0], crown[1]), Foot = new PointF(foot[0], foot[1]) };
            for (int i = 0; i < n; i++)
            {
                int[] r = spec.Frames[i];
                if (r == null || r.Length != 4 || r[0] < 0 || r[1] < 0 || r[2] <= 0 || r[3] <= 0 ||
                    r[2] > image.Width - r[0] || r[3] > image.Height - r[1])
                    throw new InvalidDataException("Sprite frame outside texture: " + state);
                Frame f = new Frame { Source = new Rectangle(r[0], r[1], r[2], r[3]) };
                float[] anchor = At(spec.Anchors, i, 2);
                float ax = anchor == null ? r[2] / 2f : Math.Max(0, Math.Min(r[2], anchor[0]));
                float ay = anchor == null ? r[3] : Math.Max(0, Math.Min(r[3], anchor[1]));
                f.Foot = new PointF(ax, ay);
                float[] lens = At(spec.Lens, i, 4);
                if (lens != null && lens[2] > 0 && lens[3] > 0)
                    f.Lens = new RectangleF(lens[0] - lens[2] - ax, lens[1] - lens[3] - ay, lens[2] * 2, lens[3] * 2);
                clip.Reach = Math.Max(clip.Reach, Math.Max(ax, r[2] - ax));
                clip.Above = Math.Max(clip.Above, ay);
                clip.Below = Math.Max(clip.Below, r[3] - ay);
                clip.Frames[i] = f;
            }
            clip.Height = spec.ReferenceHeight > 0 ? spec.ReferenceHeight : clip.Above + clip.Below;
            clip.Scale = spec.Scale > 0 ? spec.Scale : 1;
            bool isTool = state == "local_tool" || state == "network_tool";
            // Keep the original states' exact sampling registration; use
            // smaller source blits for the added high-frame-count walk sheets.
            clip.CropBeforeScaling = IsWalkVariant(state) || state.StartsWith("think_", StringComparison.Ordinal);
            bool walking = state == "working" || IsWalkVariant(state);
            clip.PingPong = spec.PingPong ?? (!walking && !isTool);
            clip.Poster = Math.Min(n - 1, Math.Max(0, spec.Poster ?? (state == "stopped" ? n - 1 : 0)));
            double defaultRate = isTool ? 24 : walking ? Math.Max(5, Math.Min(12, n * 1.65))
                               : state == "waiting" ? 1.25 : state == "attention" ? Math.Max(2, n * 2.1) : .7;
            clip.Rate = spec.Fps > 0 ? spec.Fps : defaultRate;
            clip.StopTime = Math.Max(.95, spec.Fps > 0 ? (n - 1) / spec.Fps : 0);
            if (state == "waiting" && spec.Actions != null && spec.Cues != null &&
                spec.Cues.ContainsKey("intro") && spec.Cues.ContainsKey("middle") && spec.Cues.ContainsKey("long")) {
                clip.Actions = spec.Actions;
                clip.Cues = spec.Cues;
            }
            if (walking) {
                clip.StrideLength = spec.StrideLength > 0 ? spec.StrideLength : clip.Height * .4f;
                clip.TurnEntryPhase = spec.TurnEntryPhase ?? .25;
                if (spec.TurnFrames != null && spec.TurnFrames.Length > 0) {
                    clip.Turn = MakeClip("turn", new ClipSpec { Frames = spec.TurnFrames, Anchors = spec.TurnAnchors,
                        ReferenceHeight = clip.Height, Scale = clip.Scale }, image);
                    clip.Turn.CropBeforeScaling = clip.CropBeforeScaling;
                }
            }
            return clip;
        }

        private static int FrameAt(Clip clip, double t)
        {
            int n = clip.Frames.Length;
            if (n == 1) return 0;
            int cycle = clip.PingPong ? 2 * n - 2 : n;
            int i = (int)(Math.Floor(t * clip.Rate) % cycle);
            return i < n ? i : cycle - i;
        }

        public class WaitChoice
        {
            public string Action { get; set; }
            public double Duration { get; set; }
        }

        // A card and its walker may paint the same session at different times.
        // Index each shuffled round by elapsed time, including after a rewind.
        internal sealed class ThoughtSequence
        {
            private uint seed;
            private long cachedRound;
            private WaitChoice[] order;

            internal void Begin()
            {
                seed = unchecked((uint)Guid.NewGuid().GetHashCode());
                order = null;
            }

            private WaitChoice[] Shuffle(WaitChoice[] pool, long round)
            {
                uint random = unchecked(seed + (uint)round * 0x9e3779b9u);
                WaitChoice[] shuffled = (WaitChoice[])pool.Clone();
                for (int i = shuffled.Length - 1; i > 0; i--) {
                    random = unchecked(random * 1664525u + 1013904223u);
                    int j = (int)(((ulong)random * (uint)(i + 1)) >> 32);
                    WaitChoice swap = shuffled[i]; shuffled[i] = shuffled[j]; shuffled[j] = swap;
                }
                return shuffled;
            }

            internal string At(WaitChoice[] pool, double periodMs, double elapsed, out double progress)
            {
                double ms = Math.Max(0, elapsed) * 1000, within = ms % periodMs;
                long round = pool.Length <= 2 ? 0 : (long)Math.Floor(ms / periodMs);
                if (order == null || round != cachedRound) {
                    order = Shuffle(pool, round);
                    if (round > 0 && order[0].Action == Shuffle(pool, round - 1)[pool.Length - 1].Action) {
                        WaitChoice swap = order[0]; order[0] = order[1]; order[1] = swap;
                    }
                    cachedRound = round;
                }
                foreach (WaitChoice item in order) {
                    double length = Math.Round(item.Duration * 1000);
                    if (within < length) {
                        progress = within / length;
                        return item.Action;
                    }
                    within -= length;
                }
                progress = 1;
                return order[order.Length - 1].Action;
            }
        }

        public sealed class WaitCue : WaitChoice
        {
            public double At { get; set; }
            public double Jitter { get; set; }
            public WaitChoice[] Choices { get; set; }
            public int Offset { get; set; }
            public WaitChoice Once { get; set; }
        }

        internal static double WaitingVariation(string sessionId)
        {
            if (String.IsNullOrEmpty(sessionId)) return 0;
            return (SessionFacing.Hash(sessionId) % 1021) / 1021.0;
        }

        private static string WaitAction(Clip clip, double elapsed, double variation, out double progress)
        {
            string stage = "intro";
            double local = elapsed;
            double lap = 0;
            if (elapsed >= 45) {
                stage = "long";
                local = (elapsed - 45) % 18;
                lap = Math.Floor((elapsed - 45) / 18);
            } else if (elapsed >= 15) {
                stage = "middle";
                local = elapsed - 15;
            }
            foreach (WaitCue cue in clip.Cues[stage]) {
                double time = local - cue.At - cue.Jitter * variation;
                if (time < 0) break; // Cues in each stage are ordered and never overlap.
                WaitChoice choice = cue;
                if (cue.Choices != null && cue.Choices.Length > 0) {
                    int count = cue.Choices.Length;
                    int index = (int)((Math.Floor(variation * count) + cue.Offset + lap) % count);
                    choice = cue.Once != null && lap == Math.Floor(variation * 3)
                        ? cue.Once : cue.Choices[index];
                }
                string action = choice.Action;
                double duration = choice.Duration;
                if (action == "alternate") {
                    if (lap % 3 == 2 && clip.Actions.ContainsKey("stretch")) { action = "stretch"; duration = 3.8; }
                    else if (lap % 2 == 1) { action = "glance"; duration = 3.15; }
                    else action = "tap";
                }
                if (time < duration) {
                    progress = time / duration;
                    return action;
                }
            }
            progress = 0;
            return null;
        }

        internal static bool WaitingIsMoving(double elapsed, double variation)
        {
            if (!Art.IsValueCreated) return false;
            if (Art.Value.Thinking.Length != 0) return true;
            Clip clip = Art.Value.Clips["waiting"];
            if (clip.Cues == null) return true;
            double progress;
            // Wake the fast timer in advance so the first part of an eyelid
            // movement is sampled even when the idle timer was running.
            return WaitAction(clip, elapsed, variation, out progress) != null ||
                WaitAction(clip, elapsed + .09, variation, out progress) != null;
        }

        private static double Smooth(double x) { return x * x * (3 - 2 * x); }
        private static int WaitingFrame(Clip clip, string action, double p)
        {
            int[] range;
            if (action == null || !clip.Actions.TryGetValue(action, out range) || range == null ||
                range.Length != 2 || range[0] < 0 || range[1] < range[0] || range[1] >= clip.Frames.Length) return 0;
            double rise = action == "blink" ? .44 : .31;
            double fall = action == "blink" ? .56 : .66;
            double amount = 1;
            if (p < rise) amount = Smooth(p / rise);
            else if (p > fall) amount = Smooth((1 - p) / (1 - fall));
            else if (action == "temple" || action == "tap") {
                double q = (p - rise) / (fall - rise);
                double wave = Math.Sin((action == "temple" ? Tau : Math.PI) * q);
                amount -= (action == "temple" ? .18 : .14) * wave * wave;
            }
            return range[0] + (int)Math.Floor((range[1] - range[0]) * amount + .5);
        }

        private static Pose AtTime(string state, Clip clip, double t, bool still, double waitVariation, ThoughtSequence thoughts = null)
        {
            Pose p = new Pose { Index = clip.Poster, ScaleX = 1, ScaleY = 1 };
            if (still) return p;
            switch (state)
            {
                case "working":
                    // Distance integration can land a few ulps below the exact
                    // turning keyframe after many laps.
                    p.Index = FrameAt(clip, t + 1e-8 / clip.Rate);
                    break;
                case "local_tool":
                case "network_tool":
                    p.Index = FrameAt(clip, t);
                    break;
                case "waiting":
                    if (clip.Cues != null) {
                        double progress;
                        string action = thoughts != null && Art.Value.Thinking.Length != 0
                            ? thoughts.At(Art.Value.Thinking, Art.Value.ThinkingPeriodMs, t, out progress)
                            : WaitAction(clip, t, waitVariation, out progress);
                        if (action != null && action.StartsWith("think_", StringComparison.Ordinal) &&
                            Art.Value.Clips.TryGetValue(action, out p.Thought)) {
                            // These complete performances include their own asymmetric landing.
                            p.Index = (int)Math.Floor(progress * (p.Thought.Frames.Length - 1) + .5);
                        } else p.Index = WaitingFrame(clip, action, progress);
                        p.ScaleY += .004 * (1 - Math.Cos(Tau * (t / 4.7 + waitVariation))) / 2;
                    } else {
                        double sway = Math.Sin(t * Tau / 4.2);
                        p.Index = FrameAt(clip, t);
                        p.X = .075 * sway;
                        p.Angle = .013 * sway;
                        p.ScaleY += .005 * Math.Sin(t * Tau / 3.4);
                    }
                    break;
                case "attention":
                    p.Dim = .58 * (1 - Math.Cos(t * Tau / 2.15)) / 2;
                    double beat = t % 3.8;
                    if (beat < 1.45)
                    {
                        double envelope = Math.Sin(Math.PI * beat / 1.45);
                        double wave = Math.Sin(beat * Tau * 1.45);
                        double gesture = .5 - .5 * Math.Cos(Tau * beat / 1.45);
                        int otherEnd = clip.Poster <= (clip.Frames.Length - 1) / 2 ? clip.Frames.Length - 1 : 0;
                        p.Index = (int)Math.Floor(clip.Poster + (otherEnd - clip.Poster) * gesture + .5);
                        p.Angle = -.023 * envelope * wave;
                        p.Y = -.007 * envelope;
                        p.Signal = envelope * (.45 + .55 * Math.Abs(wave));
                    }
                    break;
                case "stopped":
                    double phase = Math.Min(1, t / clip.StopTime);
                    if (phase < 1)
                    {
                        double nod = Math.Pow(Math.Sin(Math.PI * phase), 2);
                        p.Index = Math.Min(clip.Frames.Length - 1, (int)(phase * clip.Frames.Length));
                        p.ScaleX += nod * .008;
                        p.ScaleY -= nod * .024;
                        p.Angle = nod * .012;
                    }
                    break;
                default:
                    double breath = (1 - Math.Cos(t * Tau / 5.3)) / 2;
                    p.Index = FrameAt(clip, t);
                    p.ScaleX -= .003 * breath;
                    p.ScaleY += .008 * breath;
                    break;
            }
            return p;
        }

        internal static bool IsFinalPose(string state, double seconds)
        {
            return state == "stopped" && seconds >= (Art.IsValueCreated ? Art.Value.Clips["stopped"].StopTime : 1.0);
        }

        private static float ScaleFor(Clip clip, float w, float h)
        {
            return Math.Min(h * .865f / clip.Height * clip.Scale,
                Math.Min(h * .89f / (clip.Above + clip.Below), w * .445f / clip.Reach));
        }

        internal static void WalkMetrics(Size size, out double stride, out double cycle, out double turnEntry)
        {
            WalkMetrics(size, "working", out stride, out cycle, out turnEntry);
        }

        private static Clip WalkClip(string gait)
        {
            Clip clip;
            return IsWalkVariant(gait) && Art.Value.Clips.TryGetValue(gait, out clip) ? clip : Art.Value.Clips["working"];
        }

        private static float FootLine(float height, Clip clip, float scale)
        {
            return height * .948f - clip.Below * scale;
        }

        internal static PointF WalkRegistration(Size size, string gait, out float scale)
        {
            Clip clip = WalkClip(gait);
            scale = ScaleFor(clip, size.Width, size.Height);
            return new PointF(size.Width * .5f, FootLine(size.Height, clip, scale));
        }

        internal static void WalkMetrics(Size size, string gait, out double stride, out double cycle, out double turnEntry)
        {
            Clip clip = WalkClip(gait);
            stride = clip.StrideLength * ScaleFor(clip, size.Width, size.Height);
            cycle = clip.Frames.Length / clip.Rate;
            turnEntry = clip.TurnEntryPhase;
        }

        internal static bool IsFrontTurn(double amount)
        {
            return IsFrontTurn(amount, "working");
        }

        internal static bool IsFrontTurn(double amount, string gait)
        {
            if (amount <= 0 || !Art.IsValueCreated) return false;
            Clip pivot = WalkClip(gait).Turn ?? Art.Value.Clips["working"].Turn;
            if (pivot == null || pivot.Frames.Length < 2) return false;
            int last = pivot.Frames.Length - 1;
            return (int)Math.Round(amount * last) == last;
        }

        internal static void ApplyFacing(Graphics g, Rectangle artwork, double direction)
        {
            if (direction >= 0) return;
            g.TranslateTransform(2 * artwork.Left + artwork.Width, 0);
            g.ScaleTransform(-1, 1);
        }

        internal static void Prepare(Size size)
        {
            lock (DrawLock)
            {
                Catalog catalog = Art.Value;
                foreach (Clip clip in catalog.Clips.Values)
                    catalog.FrameFor(clip, clip.Poster, ScaleFor(clip, size.Width, size.Height));
            }
        }

        private static void ShadeLens(Graphics g, RectangleF lens, double dim)
        {
            if (dim <= .001 || lens.IsEmpty) return;
            using (GraphicsPath path = new GraphicsPath())
            {
                path.AddEllipse(lens);
                using (PathGradientBrush brush = new PathGradientBrush(path))
                {
                    // A feathered black wash lowers the original RGB values
                    // without lifting the dark facial features or hiding the ring.
                    brush.CenterColor = Color.FromArgb((int)(dim * 255), Color.Black);
                    brush.SurroundColors = new[] { Color.FromArgb(0, Color.Black) };
                    brush.FocusScales = new PointF(.8f, .8f);
                    g.FillPath(brush, path);
                }
            }
        }

        internal static void Draw(Graphics g, Rectangle bounds, string state, double seconds, bool still)
        {
            DrawWalker(g, bounds, state, seconds, still, 0);
        }

        internal static void DrawWalker(Graphics g, Rectangle bounds, string state, double seconds, bool still, double turn)
        {
            DrawSession(g, bounds, state, seconds, still, turn, 0);
        }

        private struct BodyLine
        {
            internal PointF Foot, Crown;
            internal static PointF Between(PointF a, PointF b, float mix)
            {
                return new PointF(a.X + (b.X - a.X) * mix, a.Y + (b.Y - a.Y) * mix);
            }
        }

        // The tool anchor centers the character plus its equipment. The two
        // painted registration points are measured relative to that anchor in
        // atlas pixels, and are projected using the actual per-view layout.
        private static BodyLine BodyFor(Clip clip, string name, Size size, float stretchY)
        {
            bool wait = name == "waiting";
            BodyLine marks = clip.BodyMarks ?? new BodyLine {
                Crown = new PointF(wait ? -15 : name == "local_tool" ? -55 : -50, wait ? -458 : -320),
                Foot = new PointF(wait ? 11 : -44, -1)
            };
            float scale = ScaleFor(clip, size.Width, size.Height);
            float x = size.Width * .5f, y = FootLine(size.Height, clip, scale);
            return new BodyLine {
                Foot = new PointF(x + marks.Foot.X * scale, y + marks.Foot.Y * scale * stretchY),
                Crown = new PointF(x + marks.Crown.X * scale, y + marks.Crown.Y * scale * stretchY)
            };
        }

        private static void RegisterBody(Graphics g, BodyLine source, BodyLine target)
        {
            float sourceHeight = source.Crown.Y - source.Foot.Y;
            float scale = (target.Crown.Y - target.Foot.Y) / sourceHeight;
            // A slight horizontal shear aligns the crown without tilting the
            // soles. Both layers then share the same stance throughout the mix.
            float shear = (target.Crown.X - target.Foot.X - scale * (source.Crown.X - source.Foot.X)) / sourceHeight;
            using (Matrix registration = new Matrix(scale, 0, shear, scale,
                target.Foot.X - scale * source.Foot.X - shear * source.Foot.Y, target.Foot.Y - scale * source.Foot.Y))
                g.Transform = registration;
        }

        internal static void DrawToolFrame(Graphics g, Rectangle bounds, ToolFrame frame, double waitingSeconds, double waitVariation,
                                           ThoughtSequence thoughts = null)
        {
            if (bounds.Width <= 0 || bounds.Height <= 0) return;
            if (frame.WaitingMix <= 0) {
                DrawSession(g, bounds, frame.Clip, frame.Seconds, false, 0, waitVariation);
                return;
            }
            lock (DrawLock) {
                Catalog art = Art.Value;
                art.SizeBlendLayers(bounds.Size);
                Rectangle local = new Rectangle(Point.Empty, bounds.Size);
                Clip waiting = art.Clips["waiting"];
                float waitY = (float)AtTime("waiting", waiting, waitingSeconds, false, waitVariation, thoughts).ScaleY;
                BodyLine green = BodyFor(art.Clips[frame.Clip], frame.Clip, bounds.Size, 1);
                BodyLine yellow = BodyFor(waiting, "waiting", bounds.Size, waitY);
                float progress = (float)frame.WaitingMix;
                BodyLine shared = new BodyLine { Foot = BodyLine.Between(green.Foot, yellow.Foot, progress),
                    Crown = BodyLine.Between(green.Crown, yellow.Crown, progress) };
                using (Graphics from = Graphics.FromImage(art.From.Image)) {
                    from.Clear(Color.Transparent);
                    RegisterBody(from, green, shared);
                    DrawSession(from, local, frame.Clip, frame.Seconds, false, 0, waitVariation);
                }
                using (Graphics to = Graphics.FromImage(art.To.Image)) {
                    to.Clear(Color.Transparent);
                    RegisterBody(to, yellow, shared);
                    DrawSession(to, local, "waiting", waitingSeconds, false, 0, waitVariation, thoughts);
                }
                // Interpolate premultiplied RGB and alpha together. Two ordinary
                // half-opacity draws would make even the overlapping body translucent.
                byte[] first = art.From.Pixels, last = art.To.Pixels;
                int mix = (int)Math.Round(256 * frame.WaitingMix), inverse = 256 - mix;
                int stride = art.From.Image.Width * 4;
                for (int y = 0; y < bounds.Height; y++) {
                    int offset = y * stride, end = offset + bounds.Width * 4;
                    for (int i = offset; i < end; i++)
                        first[i] = (byte)((first[i] * inverse + last[i] * mix + 128) >> 8);
                }
                g.DrawImageUnscaled(art.From.Image, bounds.X, bounds.Y, bounds.Width, bounds.Height);
            }
        }

        internal static void DrawSession(Graphics g, Rectangle bounds, string state, double seconds, bool still,
                                         double turn, double waitVariation, ThoughtSequence thoughts = null)
        {
            if (bounds.Width <= 0 || bounds.Height <= 0) return;
            lock (DrawLock)
            {
                Clip clip;
                if (IsWalkVariant(state)) {
                    clip = WalkClip(state);
                    state = "working";
                } else if (state == null || !Art.Value.Clips.TryGetValue(state, out clip))
                {
                    state = state == "local_tool" || state == "network_tool" ? "working" : "offline";
                    clip = Art.Value.Clips[state];
                }
                double t = double.IsNaN(seconds) || double.IsInfinity(seconds) ? 0 : Math.Min(1e12, Math.Max(0, seconds));
                if (!still && turn > 0 && state == "working" && clip.Turn == null)
                    clip = Art.Value.Clips["working"];
                Pose p = AtTime(state, clip, t, still, waitVariation, thoughts);
                Clip frames = p.Thought ?? clip;
                if (!still && turn > 0 && clip.Turn != null) {
                    frames = clip.Turn;
                    p.Index = (int)Math.Round(Math.Min(1, turn) * (frames.Frames.Length - 1));
                }
                Frame f = frames.Frames[p.Index];
                float w = bounds.Width, h = bounds.Height;
                float scale = ScaleFor(clip, w, h);
                // Every thought uses the yellow body's foot and camera. Its own
                // tighter crops or smaller source pixels must not move the boots.
                float frameScale = p.Thought == null ? scale : scale * clip.Height / frames.Height;
                Bitmap tile = Art.Value.FrameFor(frames, p.Index, frameScale);
                float size = clip.Height * scale;
                float travel = Math.Min(w * .11f, Math.Max(0, w * .455f - clip.Reach * scale));
                float x = bounds.X + w / 2 + (float)p.X * travel;
                float y = bounds.Y + FootLine(h, clip, scale) + (float)p.Y * size;
                GraphicsState original = g.Save();
                try
                {
                    g.SetClip(bounds, CombineMode.Intersect);
                    g.SmoothingMode = SmoothingMode.AntiAlias;
                    g.InterpolationMode = tile == null ? InterpolationMode.HighQualityBicubic : InterpolationMode.Bilinear;
                    g.PixelOffsetMode = PixelOffsetMode.HighQuality;
                    g.CompositingMode = CompositingMode.SourceOver;
                    GraphicsState local = g.Save();
                    try
                    {
                        g.TranslateTransform(x, y);
                        g.RotateTransform((float)(p.Angle * 180 / Math.PI));
                        g.ScaleTransform(frameScale * (float)p.ScaleX, frameScale * (float)p.ScaleY);
                        RectangleF dest = new RectangleF(-f.Foot.X, -f.Foot.Y, f.Source.Width, f.Source.Height);
                        if (tile == null) g.DrawImage(frames.Image, dest, f.Source, GraphicsUnit.Pixel);
                        else g.DrawImage(tile, dest, new Rectangle(1, 1, tile.Width - 2, tile.Height - 2), GraphicsUnit.Pixel);
                        ShadeLens(g, f.Lens, p.Dim);
                    }
                    finally { g.Restore(local); }
                    if (p.Signal > .02)
                    {
                        float rayX = Math.Min(bounds.Right - w * .07f - size * .043f, x + (f.Source.Width - f.Foot.X) * scale * .78f);
                        float rayY = Math.Max(bounds.Top + h * .065f, y - clip.Above * scale * .80f);
                        using (Pen pen = new Pen(Color.FromArgb((int)(p.Signal * 190), 196, 81, 66), size * .009f))
                        {
                            pen.StartCap = pen.EndCap = LineCap.Round;
                            g.DrawLine(pen, rayX, rayY, rayX + size * .018f, rayY - size * .025f);
                            g.DrawLine(pen, rayX + size * .015f, rayY + size * .024f, rayX + size * .043f, rayY + size * .014f);
                        }
                    }
                }
                finally { g.Restore(original); }
            }
        }
    }
}

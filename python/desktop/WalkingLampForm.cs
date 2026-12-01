using System;
using System.ComponentModel;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace EFishientDesktop
{
    internal sealed class WalkingLampForm : Form
    {
        private readonly Action<Point> openMenu;
        private readonly Action showPanel;
        private readonly ToolTip tip = new ToolTip { ShowAlways = true, InitialDelay = 400, AutoPopDelay = 20000 };
        private readonly FontFamily family = new FontFamily("Microsoft YaHei UI");
        private readonly double cadence, pathSeed;
        internal double WaitVariation { get; set; }
        internal SpritePainter.ThoughtSequence Thoughts { get; set; }
        private readonly SessionFacing heading;
        private readonly WalkGaits gaits;
        private string walkClip;
        private readonly WalkAxis horizontal = new WalkAxis();
        private readonly DepthPath depth;
        private Rectangle work;
        private double x, y, facing, turn, stride, cycle, turnEntry, walkPose, walkSpeed;
        private bool resetPath = true, stepInPlace;
        private int directionX;
        private float scale = 1;
        private string caption = "", state = "offline", visual = "offline";
        private ToolFrame displayedTool;
        private bool dirty = true, newPose = true, poster, paused, settled, spriteFailed;
        private double lastHostTime = Double.NaN, pose;
        private bool pressed, dragged;
        private Point grab, pressPoint;
        private GraphicsPath letters;
        private Bitmap surface;
        private DeletionBloom deletion;
        private IntPtr memoryDC, dib, previousBitmap, pixels;

        internal WalkingLampForm(string sessionId, Rectangle workingArea, Point start,
                                 Action<Point> openMenu, Action showPanel)
            : this(sessionId, workingArea, start, openMenu, showPanel, new SessionFacing(sessionId)) { }

        internal WalkingLampForm(string sessionId, Rectangle workingArea, Point start,
                                 Action<Point> openMenu, Action showPanel, SessionFacing heading)
            : this(sessionId, workingArea, start, openMenu, showPanel, heading, new WalkGaits()) { }

        internal WalkingLampForm(string sessionId, Rectangle workingArea, Point start,
                                 Action<Point> openMenu, Action showPanel, SessionFacing heading, WalkGaits gaits)
        {
            this.gaits = gaits;
            this.heading = heading;
            this.openMenu = openMenu;
            this.showPanel = showPanel;
            Tag = sessionId;
            WaitVariation = SpritePainter.WaitingVariation(sessionId);
            PosterWhilePaused = true;
            uint seed = heading.Seed;
            directionX = heading.Direction;
            depth = new DepthPath(seed);
            facing = directionX;
            cadence = .86 + ((seed >> 2) % 29) / 100.0;
            pathSeed = ((seed >> 12) % 1000) / 1000.0;
            AutoScaleMode = AutoScaleMode.None;
            FormBorderStyle = FormBorderStyle.None;
            StartPosition = FormStartPosition.Manual;
            ShowInTaskbar = false;
            TopMost = true;
            SetStyle(ControlStyles.StandardDoubleClick | ControlStyles.StandardClick, true);
            x = start.X; y = start.Y;
            SetWorkingArea(workingArea);
        }

        protected override bool ShowWithoutActivation { get { return true; } }
        protected override CreateParams CreateParams
        {
            get {
                CreateParams cp = base.CreateParams;
                cp.ExStyle |= 0x00080000 | 0x08000000 | 0x00000080; // layered, noactivate, toolwindow
                return cp;
            }
        }

        private static float ScaleAt(Rectangle area)
        {
            try {
                Point center = new Point(area.Left + area.Width / 2, area.Top + area.Height / 2);
                uint dx, dy;
                if (GetDpiForMonitor(MonitorFromPoint(center, 2), 0, out dx, out dy) == 0 && dx > 0)
                    return dx / 96f;
            }
            catch (DllNotFoundException) { }
            catch (EntryPointNotFoundException) { }
            return 1;
        }
        private static Size Dimensions(Rectangle area, float dpi)
        {
            return new Size(Math.Max(1, Math.Min(area.Width, (int)Math.Round(176 * dpi))),
                            Math.Max(1, Math.Min(area.Height, (int)Math.Round(150 * dpi))));
        }
        internal static Size SizeFor(Rectangle workingArea) { return Dimensions(workingArea, ScaleAt(workingArea)); }
        internal void SetWorkingArea(Rectangle area)
        {
            if (area.Width <= 0 || area.Height <= 0 || area == work) return;
            work = area;
            scale = ScaleAt(area);
            Size newSize = Dimensions(area, scale);
            if (newSize != Size) { ReleaseSurface(); Size = newSize; }
            ClampLocation();
            PositionWindow();
            resetPath = true;
            stride = 0;
            dirty = true;
        }
        private void ClampLocation()
        {
            x = Math.Max(work.Left, Math.Min(x, work.Right - Width));
            y = Math.Max(work.Top, Math.Min(y, work.Bottom - Height));
        }
        private void PositionWindow()
        {
            Point location = new Point((int)Math.Round(x), (int)Math.Round(y));
            if (Location != location) Location = location;
        }
        internal void UpdateSession(string fullTitle, string nextState)
        {
            UpdateToolSession(fullTitle, nextState, null);
        }
        internal void UpdateToolSession(string fullTitle, string nextState, string toolKind)
        {
            if (deletion != null) return;
            string title = String.IsNullOrWhiteSpace(fullTitle) ? "未命名会话" : fullTitle;
            if (title != Text) {
                Text = AccessibleName = title;
                caption = String.Join(" ", title.Split((char[])null, StringSplitOptions.RemoveEmptyEntries));
                tip.SetToolTip(this, title);
                ClearLetters();
                dirty = true;
            }
            string nextVisual = SpritePainter.VisualFor(nextState, toolKind);
            if (nextState != "working" || toolKind != null) gaits.EndWalk();
            if (nextState == state && nextVisual == visual) return;
            state = nextState;
            visual = nextVisual;
            walkSpeed = 0;
            turn = 0;
            facing = heading.Direction;
            lastHostTime = Double.NaN;
            newPose = dirty = true;
            settled = false;
        }
        internal bool NeedsTick { get { return Visible && (dirty || (!paused && !settled)); } }
        internal bool PosterWhilePaused { get; set; }
        internal void RestartWait() { if (state == "waiting") newPose = dirty = true; }

        internal void Tick(double poseSeconds, double deltaSeconds, bool hold)
        {
            TickPresentation(poseSeconds, deltaSeconds, hold, new ToolFrame(), false);
        }

        internal void TickPresentation(double poseSeconds, double deltaSeconds, bool hold, ToolFrame tool, bool waitingAfterTool)
        {
            if (!Visible || !IsHandleCreated || IsDisposed || deletion != null) return;
            double dt = Math.Max(0, Math.Min(.10, deltaSeconds));
            Point mouse = PointToClient(Cursor.Position);
            bool hover = pressed || SolidAt(mouse);
            bool fresh = newPose;
            bool frozen = hold || hover;
            bool oldPoster = poster;
            bool toolChanged = false;
            double before = pose;
            double oldX = x, oldY = y, oldTurn = turn;
            if (!frozen || fresh) {
                toolChanged = displayedTool.Clip != tool.Clip || displayedTool.Seconds != tool.Seconds ||
                    displayedTool.WaitingMix != tool.WaitingMix;
                displayedTool = tool;
            }
            if (state == "waiting" && waitingAfterTool) facing = heading.Direction;
            bool walking = visual == "working" && displayedTool.Clip == null;
            if (frozen) walkSpeed = 0;
            if (fresh) {
                if (walking) {
                    PrepareWalk();
                    pose = walkPose;
                    if (!stepInPlace) UpdateHeading();
                }
                else pose = Math.Max(0, poseSeconds);
                bool hasSharedPose = state == "waiting" || state != visual;
                poster = hold && (!hasSharedPose || PosterWhilePaused);
                newPose = false;
            } else if (!frozen) {
                poster = false;
                if (state == "waiting" || state != visual) pose = Math.Max(0, poseSeconds);
                else if (visual != "working" && !Double.IsNaN(lastHostTime)) pose += Math.Max(0, poseSeconds - lastHostTime);
            }
            paused = hold;
            lastHostTime = poseSeconds;
            if (!frozen && walking && dt > 0) Walk(dt);
            if (!dirty && !toolChanged && oldPoster == poster && (settled || (before == pose && x == oldX && y == oldY && turn == oldTurn && !fresh))) return;
            PaintLayer();
            settled = !poster && SpritePainter.IsFinalPose(state, pose);
            dirty = false;
        }

        // A sweep is straight through its middle. A quarter sine rounds each
        // end so velocity passes continuously through zero and reverses.
        private sealed class WalkAxis
        {
            private double low, span, bend, half, phase;
            private double outerLow, unit, radius;
            private int fullSteps, legNumber;
            internal double Position, FromLastTurn, Speed;
            internal int Direction;

            private void SetLeg(double at, double lower, double upper, int sign)
            {
                low = lower;
                span = upper - lower;
                Direction = sign;
                bend = Math.Min(radius, span * .5);
                half = span + (Math.PI - 2) * bend;
                Position = at;
                if (half <= .001) { FromLastTurn = Speed = phase = 0; return; }
                double d = Math.Max(0, Math.Min(span, sign > 0 ? at - low : upper - at));
                if (d < bend) phase = bend * Math.Acos(1 - d / bend);
                else if (d > span - bend) phase = half - bend * Math.Acos(Math.Max(0, 1 - (span - d) / bend));
                else phase = d + (Math.PI / 2 - 1) * bend;
                Sample();
            }

            internal void ResetPatrol(double at, double min, double max, double margin, double step,
                                      int sign, int seed, double phaseToEntry)
            {
                unit = step;
                radius = .42 * step;
                legNumber = seed;
                margin = Math.Min(margin, (max - min) * .12);
                // Place the next pivot on the current gait's stride grid.
                double need = phaseToEntry * step;
                double free = sign > 0 ? max - at : at - min;
                if (free < need) {
                    sign = -sign;
                    free = sign > 0 ? max - at : at - min;
                }
                double wanted = sign > 0 ? max - margin - at : at - min - margin;
                double steps = Math.Max(0, Math.Min(Math.Floor((free - need) / step), Math.Round((wanted - need) / step)));
                double first = need + steps * step;
                double end = at + sign * first;
                double available = sign > 0 ? end - min : max - end;
                fullSteps = Math.Max(1, (int)Math.Min(Math.Floor(available / step), Math.Round((available - margin) / step)));
                outerLow = sign > 0 ? end - fullSteps * step : end;
                double outerHigh = outerLow + fullSteps * step;
                // A freshly dragged character may start just outside its next
                // complete patrol. Only its first leg needs the extra distance.
                SetLeg(at, Math.Min(outerLow, at), Math.Max(outerHigh, at), sign);
            }

            private void NextLeg()
            {
                double at = Direction > 0 ? low + span : low;
                int sign = -Direction;
                int slot = (int)Math.Round((at - outerLow) / unit);
                int available = sign > 0 ? fullSteps - slot : slot;
                // Occasionally pivot at an interior step mark. On other
                // legs the very same point passes at full walking speed.
                legNumber++;
                bool earlyTurn = fullSteps >= 8 && available >= 6 && legNumber % 3 == 0;
                int count = earlyTurn ? (available + 1) / 2 : available;
                double target = outerLow + (slot + sign * count) * unit;
                SetLeg(at, Math.Min(at, target), Math.Max(at, target), sign);
            }

            private void Sample()
            {
                double edge = Math.Min(phase, half - phase);
                double offset;
                if (edge < Math.PI * .5 * bend) {
                    double theta = Math.Max(0, edge) / bend;
                    Speed = Math.Sin(theta);
                    offset = bend * (1 - Math.Cos(theta));
                } else {
                    Speed = 1;
                    offset = edge - (Math.PI * .5 - 1) * bend;
                }
                FromLastTurn = phase <= half * .5 ? offset : span - offset;
                Position = low + (Direction > 0 ? FromLastTurn : span - FromLastTurn);
            }

            internal double Advance(double distance)
            {
                if (half <= .001 || distance <= 0) return 0;
                double travelled = 0;
                while (distance >= half - phase) {
                    distance -= half - phase;
                    travelled += span - FromLastTurn;
                    NextLeg();
                    if (half <= .001) return travelled;
                }
                double previous = FromLastTurn;
                phase += distance;
                Sample();
                return travelled + Math.Max(0, FromLastTurn - previous);
            }
        }

        // Depth is a function of footsteps already travelled on the horizontal
        // axis. At a left/right pivot both components therefore slow together.
        private sealed class DepthPath
        {
            private const double Bend = .24;
            private uint seed;
            private int direction;
            private double top, bottom, step, start, rise, length, progress;

            internal DepthPath(uint seed)
            {
                this.seed = seed;
                direction = (seed & 2) == 0 ? 1 : -1;
            }

            private double NextFraction()
            {
                seed = unchecked(seed * 1664525u + 1013904223u);
                return (seed >> 8) / 16777216.0;
            }

            internal void Reset(double at, double min, double max, double margin, double strideLength)
            {
                margin = Math.Min(margin, (max - min) * .12);
                top = min + margin;
                bottom = max - margin;
                step = strideLength;
                // A character dropped close to an edge steps back into the room.
                double room = Math.Min(1.4 * step, (bottom - top) * .35);
                if (at <= top + room) direction = 1;
                else if (at >= bottom - room) direction = -1;
                BeginLeg(at);
            }

            private void BeginLeg(double at)
            {
                start = at;
                progress = 0;
                double run = step * (5 + 3 * NextFraction());
                double slope = .49 + .34 * NextFraction();
                double room = direction > 0 ? bottom - at : at - top;
                double amount = Math.Min(Math.Max(0, room), run * slope * (1 - Bend));
                rise = direction * amount;
                length = Math.Max(3.5 * step, amount / (slope * (1 - Bend)));
            }

            // Integrate a half-cosine speed ramp at each end. Position, slope
            // and curvature join continuously, with a steady diagonal in between.
            private static double EasedEnd(double t)
            {
                return .5 * (t - Bend / Math.PI * Math.Sin(Math.PI * t / Bend));
            }

            internal double SlopeAhead(double distance)
            {
                double t = Math.Min(1, (progress + distance) / length);
                double end = Math.Min(t, 1 - t);
                double weight = end >= Bend ? 1 : .5 * (1 - Math.Cos(Math.PI * end / Bend));
                return rise / (length * (1 - Bend)) * weight;
            }

            internal double Advance(double distance)
            {
                progress += distance;
                while (progress >= length) {
                    double remaining = progress - length;
                    direction = -direction;
                    BeginLeg(start + rise);
                    progress = remaining;
                }
                double t = progress / length;
                double offset = t < Bend ? EasedEnd(t) : t > 1 - Bend ?
                    1 - Bend - EasedEnd(1 - t) : t - .5 * Bend;
                return start + rise * offset / (1 - Bend);
            }
        }

        private Rectangle ArtBox()
        {
            int top = Math.Min(Height-1, (int)Math.Round(14*scale));
            return new Rectangle(0, top, Width, Math.Max(1, Height-top-1));
        }

        private void PrepareWalk()
        {
            string nextClip = gaits.Current;
            bool changed = nextClip != walkClip;
            if (changed) {
                walkClip = nextClip;
                stride = 0;
                resetPath = true;
                walkSpeed = 0;
            }
            if (stride <= 0) {
                try { SpritePainter.WalkMetrics(ArtBox().Size, walkClip, out stride, out cycle, out turnEntry); }
                catch (Exception) { spriteFailed = true; stride = 46*scale; cycle = 1; turnEntry = .25; }
            }
            if (changed) walkPose = turnEntry * cycle;
            if (!resetPath) return;
            resetPath = false;
            stepInPlace = work.Width-Width < 2*stride;
            if (stepInPlace) {
                facing = directionX; turn = 0; heading.Remember(directionX);
                return;
            }
            double fraction = turnEntry-walkPose/cycle;
            fraction -= Math.Floor(fraction);
            horizontal.ResetPatrol(x, work.Left, work.Right-Width,
                (25+40*pathSeed)*scale, stride, directionX, (int)(pathSeed*1000), fraction);
            depth.Reset(y, work.Top, work.Bottom-Height, (16+28*pathSeed)*scale, stride);
            directionX = horizontal.Direction;
            UpdateHeading();
        }
        private void UpdateHeading()
        {
            facing = directionX*horizontal.Speed;
            turn = Math.Max(0, 1-horizontal.Speed/.52);
            turn = turn*turn*(3-2*turn);
            // The last pivot drawing faces straight out of the screen. A
            // stationary tool started during that drawing keeps the most
            // recent side we actually showed until the turn visibly finishes.
            if (horizontal.Speed > 0 && !SpritePainter.IsFrontTurn(turn, walkClip)) heading.Remember(directionX);
        }
        private double ArtworkTime()
        {
            if (visual != "working" || stepInPlace || horizontal.Speed >= .80) return pose;
            // Close onto the exact first turning drawing before we enter it,
            // then ease back onto the ground-locked phase after leaving. The
            // distance clock keeps advancing underneath this short handoff.
            // Hold the shared frame briefly on both sides of the .52 seam.
            double blend = Math.Min(1, (.80-horizontal.Speed)/(.80-.59));
            blend = blend*blend*(3-2*blend);
            double correction = turnEntry-pose/cycle;
            correction -= Math.Round(correction);
            return Math.Max(0, pose+correction*cycle*blend);
        }
        private void Walk(double dt)
        {
            PrepareWalk();
            // Integrate the ease out of a standstill. Position and feet use the
            // same distance even on the first few frames after a tool or hover.
            const double easeTime = .17;
            double gain = (1 - walkSpeed) * (1 - Math.Exp(-dt / easeTime));
            double movingSeconds = dt - easeTime * gain;
            walkSpeed += gain;
            // Less than two strides of horizontal room is too short for a
            // complete approach and turn. March in place as in the list view.
            if (stepInPlace) { walkPose += movingSeconds*cadence; pose = walkPose; return; }
            double cruise = cadence*stride/cycle;
            double distance = cruise * movingSeconds;
            double slope = depth.SlopeAhead(.5 * distance * horizontal.Speed);
            double dx = horizontal.Advance(distance / Math.Sqrt(1 + slope*slope));
            x = horizontal.Position;
            y = depth.Advance(dx);
            directionX = horizontal.Direction;
            UpdateHeading();
            walkPose += dx*cycle/stride;
            pose = walkPose;
        }

        private void ClearLetters()
        {
            if (letters != null) { letters.Dispose(); letters = null; }
        }
        private void BuildLetters(Graphics g)
        {
            float em = 13.5f * scale, limit = Math.Max(1, Width - 10 * scale);
            using (StringFormat format = (StringFormat)StringFormat.GenericTypographic.Clone())
            using (Font font = new Font(family, em, FontStyle.Bold, GraphicsUnit.Pixel)) {
                format.FormatFlags |= StringFormatFlags.NoWrap;
                string line = caption;
                if (g.MeasureString(line, font, PointF.Empty, format).Width > limit) {
                    int[] starts = StringInfo.ParseCombiningCharacters(line);
                    int lo = 0, hi = starts.Length - 1;
                    while (lo < hi) {
                        int mid = (lo + hi + 1) / 2;
                        string part = line.Substring(0, starts[mid]) + "…";
                        if (g.MeasureString(part, font, PointF.Empty, format).Width <= limit) lo = mid; else hi = mid - 1;
                    }
                    line = line.Substring(0, starts[lo]) + "…";
                }
                letters = new GraphicsPath();
                if (line.Length == 0) return;
                letters.AddString(line, family, (int)FontStyle.Bold, em, PointF.Empty, format);
                RectangleF bounds = letters.GetBounds();
                using (Matrix m = new Matrix()) {
                    m.Translate((Width - bounds.Width) / 2 - bounds.Left, -bounds.Top);
                    letters.Transform(m);
                }
            }
        }
        internal bool BeginDeletion(bool reducedMotion)
        {
            if (deletion != null) return true;
            if (surface == null || IsDisposed || !IsHandleCreated) return false;
            bool walking = visual == "working" && displayedTool.Clip == null &&
                           !poster && !paused && !pressed && !SolidAt(PointToClient(Cursor.Position)) && turn == 0;
            deletion = DeletionBloom.Capture(ArtBox().Size, state, heading.Direction, walking, reducedMotion,
                delegate(Graphics g, Rectangle art) { DrawBody(g, art, 0); });
            if (walking && !reducedMotion) deletion.SetLandingPose(DrawBody);
            pressed = false; Capture = false;
            tip.Hide(this); tip.Active = false;
            return true;
        }

        internal void PaintDeletion(double elapsedSeconds)
        {
            if (deletion != null && Visible && IsHandleCreated && !IsDisposed) PaintLayer(elapsedSeconds);
        }

        private void DrawBody(Graphics g, Rectangle art, double stepOffset)
        {
            GraphicsState saved = g.Save();
            try {
                // A layered HWND occupies whole pixels; keep subpixel movement within the artwork.
                if (visual == "working") g.TranslateTransform((float)(x - Math.Round(x)), (float)(y - Math.Round(y)));
                SpritePainter.ApplyFacing(g, art, facing);
                if (!spriteFailed) {
                    try {
                        if (!poster && displayedTool.Clip != null) SpritePainter.DrawToolFrame(g, art, displayedTool, pose, WaitVariation, Thoughts);
                        else SpritePainter.DrawSession(g, art, visual == "working" ? walkClip ?? "working" : visual,
                            ArtworkTime() + stepOffset, poster, turn, WaitVariation, Thoughts);
                    }
                    catch (Exception) { spriteFailed = true; }
                }
                if (spriteFailed) DrawFallback(g, art);
            } finally { g.Restore(saved); }
        }

        private void DrawLabel(Graphics g, float opacity)
        {
            if (opacity <= 0) return;
            if (letters == null) BuildLetters(g);
            float labelTop = state == "offline" ? 27 : state == "stopped" ? 19 : 6;
            g.TranslateTransform(0, labelTop * scale);
            using (Pen edge = new Pen(Color.FromArgb((int)(245 * opacity), 32, 38, 51), 2.85f * scale))
            using (Brush fill = new SolidBrush(Color.FromArgb((int)(255 * opacity), Color.White))) {
                edge.LineJoin = LineJoin.Round;
                g.DrawPath(edge, letters);
                g.FillPath(fill, letters);
            }
        }

        private void PaintLayer(double deletionSeconds = 0)
        {
            EnsureSurface();
            Point dst = new Point((int)Math.Round(x), (int)Math.Round(y)), src = Point.Empty;
            using (Graphics g = Graphics.FromImage(surface)) {
                g.Clear(Color.Transparent);
                g.SmoothingMode = SmoothingMode.AntiAlias;
                Rectangle art = ArtBox();
                if (deletion == null) DrawBody(g, art, 0);
                else deletion.Draw(g, art, deletionSeconds);
                DrawLabel(g, deletion == null ? 1 : deletion.TitleOpacity(deletionSeconds));
            }
            Size size = surface.Size;
            Blend blend = new Blend { Alpha = 255, Format = 1 };
            if (!UpdateLayeredWindow(Handle, IntPtr.Zero, ref dst, ref size, memoryDC, ref src, 0, ref blend, 2))
                throw new Win32Exception(Marshal.GetLastWin32Error());
            // Present the new position and pixels together; synchronize the
            // managed bounds without requesting a second native window move.
            if (Location != dst) UpdateBounds(dst.X, dst.Y, size.Width, size.Height);
        }
        private void DrawFallback(Graphics g, Rectangle art)
        {
            float d = Math.Min(art.Width / 5f, art.Height / 4.5f);
            float left = (art.Width - d) / 2f, top = art.Top + (art.Height - 3.4f * d) / 2f;
            for (int i = 0; i < 3; i++) {
                Color color = Color.FromArgb(255, 62, 68, 77);
                if (i == 0 && (state == "stopped" || state == "attention" && (poster || pose % 2.15 < 1.1))) color = Color.Tomato;
                if (i == 1 && state == "waiting") color = Color.Gold;
                if (i == 2 && state == "working") color = Color.LimeGreen;
                using (Brush b = new SolidBrush(color)) g.FillEllipse(b, left, top + i * d * 1.15f, d, d);
            }
        }

        private void EnsureSurface()
        {
            if (surface != null) return;
            try {
                memoryDC = CreateCompatibleDC(IntPtr.Zero);
                if (memoryDC == IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error());
                BitmapHeader info = new BitmapHeader { HeaderSize = 40, Width = Width, Height = -Height, Planes = 1, Bits = 32 };
                dib = CreateDIBSection(memoryDC, ref info, 0, out pixels, IntPtr.Zero, 0);
                if (dib == IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error());
                previousBitmap = SelectObject(memoryDC, dib);
                if (previousBitmap == IntPtr.Zero || previousBitmap == new IntPtr(-1))
                    throw new Win32Exception(Marshal.GetLastWin32Error());
                surface = new Bitmap(Width, Height, Width * 4, PixelFormat.Format32bppPArgb, pixels);
            }
            catch { ReleaseSurface(); throw; }
        }
        private void ReleaseSurface()
        {
            ClearLetters();
            if (surface != null) { surface.Dispose(); surface = null; }
            if (previousBitmap != IntPtr.Zero && previousBitmap != new IntPtr(-1)) SelectObject(memoryDC, previousBitmap);
            if (dib != IntPtr.Zero) DeleteObject(dib);
            if (memoryDC != IntPtr.Zero) DeleteDC(memoryDC);
            previousBitmap = dib = pixels = memoryDC = IntPtr.Zero;
        }
        private bool SolidAt(Point point)
        {
            return surface != null && point.X >= 0 && point.X < surface.Width && point.Y >= 0 && point.Y < surface.Height &&
                Marshal.ReadByte(pixels, (point.Y * surface.Width + point.X) * 4 + 3) != 0;
        }
        protected override void WndProc(ref Message m)
        {
            if (m.Msg == 0x84) { // WM_NCHITTEST: only the actual painted pixels accept pointer input.
                long packed = m.LParam.ToInt64();
                Point p = new Point(unchecked((short)packed), unchecked((short)(packed >> 16)));
                m.Result = deletion == null && SolidAt(PointToClient(p)) ? new IntPtr(1) : new IntPtr(-1);
                return;
            }
            if (m.Msg == 0x21) { m.Result = new IntPtr(3); return; } // MA_NOACTIVATE
            base.WndProc(ref m);
        }
        protected override void OnMouseDown(MouseEventArgs e)
        {
            base.OnMouseDown(e);
            if (e.Button != MouseButtons.Left) return;
            pressed = true; dragged = false; grab = e.Location; pressPoint = Cursor.Position; Capture = true;
        }
        protected override void OnMouseMove(MouseEventArgs e)
        {
            base.OnMouseMove(e);
            if (!pressed || !Capture) return;
            Point p = Cursor.Position;
            if (!dragged && Math.Abs(p.X - pressPoint.X) < SystemInformation.DragSize.Width / 2 &&
                Math.Abs(p.Y - pressPoint.Y) < SystemInformation.DragSize.Height / 2) return;
            dragged = true;
            SetWorkingArea(Screen.FromPoint(p).WorkingArea);
            x = p.X - grab.X; y = p.Y - grab.Y; ClampLocation(); PositionWindow(); resetPath = true;
        }
        protected override void OnMouseUp(MouseEventArgs e)
        {
            base.OnMouseUp(e);
            if (e.Button == MouseButtons.Left) { pressed = false; Capture = false; }
            else if (e.Button == MouseButtons.Right && openMenu != null) openMenu(Cursor.Position);
        }
        protected override void OnMouseCaptureChanged(EventArgs e)
        {
            base.OnMouseCaptureChanged(e);
            if (!Capture) pressed = false;
        }
        protected override void OnMouseDoubleClick(MouseEventArgs e)
        {
            base.OnMouseDoubleClick(e);
            if (e.Button == MouseButtons.Left && !dragged && showPanel != null) showPanel();
        }
        protected override void OnVisibleChanged(EventArgs e)
        {
            base.OnVisibleChanged(e);
            lastHostTime = Double.NaN;
            dirty = true;
        }
        protected override void Dispose(bool disposing)
        {
            if (disposing && !IsDisposed) {
                if (deletion != null) { deletion.Dispose(); deletion = null; }
                tip.Dispose(); family.Dispose(); ReleaseSurface();
            }
            base.Dispose(disposing);
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct BitmapHeader {
            public uint HeaderSize; public int Width, Height; public ushort Planes, Bits;
            public uint Compression, ImageSize; public int XPels, YPels; public uint Used, Important;
        }
        [StructLayout(LayoutKind.Sequential)]
        private struct Blend { public byte Operation, Flags, Alpha, Format; }
        [DllImport("user32.dll")] private static extern IntPtr MonitorFromPoint(Point p, uint flags);
        [DllImport("shcore.dll")] private static extern int GetDpiForMonitor(IntPtr monitor, int mode, out uint dx, out uint dy);
        [DllImport("user32.dll", SetLastError = true)] private static extern bool UpdateLayeredWindow(IntPtr window, IntPtr screen,
            ref Point dst, ref Size size, IntPtr sourceDC, ref Point src, uint key, ref Blend blend, uint flags);
        [DllImport("gdi32.dll", SetLastError = true)] private static extern IntPtr CreateCompatibleDC(IntPtr dc);
        [DllImport("gdi32.dll", SetLastError = true)] private static extern IntPtr CreateDIBSection(IntPtr dc, ref BitmapHeader info,
            uint usage, out IntPtr bits, IntPtr section, uint offset);
        [DllImport("gdi32.dll", SetLastError = true)] private static extern IntPtr SelectObject(IntPtr dc, IntPtr obj);
        [DllImport("gdi32.dll")] private static extern bool DeleteObject(IntPtr obj);
        [DllImport("gdi32.dll")] private static extern bool DeleteDC(IntPtr dc);
    }
}

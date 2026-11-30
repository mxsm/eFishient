using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;

namespace EFishientDesktop
{
    // The source is the actual pose on screen, including its facing and any tool.
    // The title is on a separate layer so that it can fade without shrinking.
    internal sealed class DeletionBloom : IDisposable
    {
        private readonly Bitmap pose;
        private readonly bool reduced, walking;
        private readonly int facing;
        private readonly Rectangle ink;
        private readonly PointF lens;
        private readonly float unit;
        private Action<Graphics, Rectangle, double> landingPose;
        private double lastLanding;

        internal static DeletionBloom Capture(Size size, string state, int facing, bool walking,
                                                bool reducedMotion, Action<Graphics, Rectangle> drawPose)
        {
            Bitmap image = new Bitmap(size.Width, size.Height, PixelFormat.Format32bppPArgb);
            try {
                using (Graphics g = Graphics.FromImage(image)) {
                    g.SmoothingMode = SmoothingMode.AntiAlias;
                    drawPose(g, new Rectangle(Point.Empty, size));
                }
                return new DeletionBloom(image, state, facing, walking, reducedMotion);
            } catch { image.Dispose(); throw; }
        }

        private DeletionBloom(Bitmap image, string state, int direction, bool isWalking, bool reduce)
        {
            pose = image;
            facing = direction < 0 ? -1 : 1;
            walking = isWalking;
            reduced = reduce;
            if (reduce) return;
            LocateLens(image, state, out ink, out lens);
            unit = Math.Max(.08f, Math.Min(ink.Height / 96f,
                                  Math.Min(image.Width / 135f, image.Height / 103f)));
        }

        // A walker can still advance its current gait during the braking step.
        // Seated, hovering, tool and turning poses keep their captured silhouette.
        internal void SetLandingPose(Action<Graphics, Rectangle, double> draw) { landingPose = draw; }

        internal static bool ReduceMotionRequested()
        {
            int enabled;
            return SystemParametersInfo(0x1042, 0, out enabled, 0) && enabled == 0;
        }

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern bool SystemParametersInfo(uint action, uint param, out int value, uint flags);

        internal static double DurationFor(bool reducedMotion) { return reducedMotion ? .160 : .900; }
        internal double Duration { get { return DurationFor(reduced); } }
        internal float TitleOpacity(double time)
        {
            return 1 - Ease(time, reduced ? 0 : .038, reduced ? .160 : .180);
        }

        // Scan the small, premultiplied capture once. The lit lens changes position
        // substantially between a seated pose, anvil work and a high step.
        private static void LocateLens(Bitmap image, string state, out Rectangle bounds, out PointF center)
        {
            int width = image.Width, height = image.Height;
            Rectangle area = new Rectangle(0, 0, width, height);
            BitmapData data = image.LockBits(area, ImageLockMode.ReadOnly, PixelFormat.Format32bppPArgb);
            byte[] bytes = new byte[data.Stride * height];
            try { Marshal.Copy(data.Scan0, bytes, 0, bytes.Length); }
            finally { image.UnlockBits(data); }
            int stride = bytes.Length / height;
            int left = width, right = -1, top = height, bottom = -1;
            for (int y = 0; y < height; ++y) {
                for (int x = 0, p = y * stride; x < width; ++x, p += 4) {
                    if (bytes[p + 3] < 96) continue;
                    left = Math.Min(left, x); right = Math.Max(right, x);
                    top = Math.Min(top, y); bottom = Math.Max(bottom, y);
                }
            }
            bounds = right < left ? area : Rectangle.FromLTRB(left, top, right + 1, bottom + 1);
            float level = state == "working" ? .62f : state == "waiting" ? .48f :
                          state == "offline" ? .52f : .34f;
            center = new PointF(bounds.Left + bounds.Width * .5f, bounds.Top + bounds.Height * level);
            if (state == "offline") return;
            double total = 0, sx = 0, sy = 0;
            for (int y = bounds.Top; y < bounds.Bottom; ++y) {
                for (int x = bounds.Left; x < bounds.Right; ++x) {
                    int p = y * stride + x * 4;
                    if (bytes[p + 3] < 170) continue;
                    int b = bytes[p], g = bytes[p + 1], r = bytes[p + 2];
                    int color = state == "working" ? g - Math.Max(b, r) :
                                state == "waiting" ? Math.Min(r, g) - b :
                                r - Math.Max(g, b);
                    if (color <= 36) continue;
                    double dx = (x - center.X) / bounds.Width, dy = (y - center.Y) / bounds.Height;
                    double nearby = 1 - dx * dx * 11 - dy * dy * 25;
                    if (nearby <= 0) continue;
                    double weight = (color - 36) * nearby * nearby;
                    total += weight; sx += x * weight; sy += y * weight;
                }
            }
            if (total > 32) center = new PointF((float)(sx / total), (float)(sy / total));
        }

        private static float Phase(double time, double start, double end)
        {
            return (float)Math.Max(0, Math.Min(1, (time - start) / (end - start)));
        }
        private static float Ease(double time, double start, double end)
        {
            float p = Phase(time, start, end);
            return p * p * (3 - 2 * p);
        }
        private static float Out(float p) { return 1 - (1 - p) * (1 - p) * (1 - p); }
        private static Color Tint(int rgb, float opacity)
        {
            return Color.FromArgb((int)(255 * Math.Max(0, Math.Min(1, opacity)) + .5f),
                                  (rgb >> 16) & 255, (rgb >> 8) & 255, rgb & 255);
        }

        internal void Draw(Graphics g, Rectangle art, double elapsed)
        {
            if (elapsed >= Duration || art.Width < 1 || art.Height < 1) return;
            GraphicsState before = g.Save();
            try {
                g.SetClip(art, CombineMode.Intersect);
                g.TranslateTransform(art.X, art.Y);
                g.ScaleTransform((float)art.Width / pose.Width, (float)art.Height / pose.Height);
                g.SmoothingMode = SmoothingMode.AntiAlias;
                if (reduced) { DrawPose(g, TitleOpacity(elapsed)); return; }
                float step = Out(Phase(elapsed, 0, .100));
                if (landingPose != null && walking && elapsed < .307) {
                    double offset = step * .080;
                    if (offset != lastLanding) {
                        using (Graphics frame = Graphics.FromImage(pose)) {
                            frame.Clear(Color.Transparent);
                            frame.SmoothingMode = SmoothingMode.AntiAlias;
                            landingPose(frame, new Rectangle(Point.Empty, pose.Size), offset);
                        }
                        lastLanding = offset;
                    }
                }
                float drift = walking ? facing * unit * 3.6f * step : 0;
                float crouch = Ease(elapsed, .100, .207) * (1 - Ease(elapsed, .210, .280));
                float squeeze = 1 - .052f * crouch;
                float cx = lens.X + drift, cy = ink.Bottom + (lens.Y - ink.Bottom) * squeeze;
                if (elapsed < .307) {
                    GraphicsState actor = g.Save();
                    try {
                        float tuck = 1 - .58f * Ease(elapsed, .217, .301);
                        g.TranslateTransform(cx, cy);
                        g.ScaleTransform(tuck, tuck);
                        g.TranslateTransform(-cx, -cy);
                        g.TranslateTransform(ink.Left + ink.Width * .5f + drift, ink.Bottom);
                        g.ScaleTransform(1 + .024f * crouch, squeeze);
                        g.TranslateTransform(-ink.Left - ink.Width * .5f, -ink.Bottom);
                        DrawPose(g, 1 - Ease(elapsed, .239, .307));
                    } finally { g.Restore(actor); }
                }
                DrawLight(g, cx, cy, elapsed);
                for (int i = 0; i < 4; ++i) DrawCloud(g, cx, cy, elapsed, i);
                for (int i = 0; i < 6; ++i) DrawStar(g, cx, cy, elapsed, i);
                DrawHandle(g, cx, elapsed);
                float ember = Phase(elapsed, .535, .900);
                if (ember > 0 && ember < 1) {
                    float a = Ease(ember, 0, .22) * (1 - Ease(ember, .46, 1));
                    float r = (2.1f - .8f * ember) * unit;
                    using (Brush b = new SolidBrush(Tint(0xd5a544, a))) {
                        g.FillEllipse(b, cx - facing * (16 - 7 * ember) * unit - r,
                                      cy + (-18 + 30 * ember * ember) * unit - r, 2 * r, 2 * r);
                    }
                }
            } finally { g.Restore(before); }
        }

        private void DrawPose(Graphics g, float opacity)
        {
            if (opacity <= 0) return;
            if (opacity >= .9999f) { g.DrawImage(pose, new Rectangle(Point.Empty, pose.Size)); return; }
            using (ImageAttributes alpha = new ImageAttributes()) {
                alpha.SetColorMatrix(new ColorMatrix { Matrix33 = opacity });
                g.DrawImage(pose, new Rectangle(Point.Empty, pose.Size), 0, 0, pose.Width, pose.Height,
                            GraphicsUnit.Pixel, alpha);
            }
        }

        private void DrawLight(Graphics g, float x, float y, double time)
        {
            if (time > .125 && time < .340) {
                float a = Ease(time, .125, .206) * (1 - Ease(time, .225, .340));
                float r = (3 + 12 * (1 - Ease(time, .125, .210)) + 15 * Ease(time, .210, .300)) * unit;
                using (GraphicsPath circle = new GraphicsPath()) {
                    circle.AddEllipse(x - r, y - r, 2 * r, 2 * r);
                    using (PathGradientBrush glow = new PathGradientBrush(circle)) {
                        glow.CenterColor = Tint(0xffefaa, a);
                        glow.SurroundColors = new[] { Tint(0xffd56b, 0) };
                        g.FillPath(glow, circle);
                    }
                }
            }
            float ripple = Phase(time, .211, .429);
            if (ripple <= 0 || ripple >= 1) return;
            float rx = (4 + 34 * Out(ripple)) * unit, ry = rx * .72f;
            using (Pen rim = new Pen(Tint(0xc09a54, .82f * (1 - ripple)), unit * (1.7f - .8f * ripple))) {
                rim.StartCap = rim.EndCap = LineCap.Round;
                g.DrawArc(rim, x - rx, y - ry, 2 * rx, 2 * ry, 16, 167);
                g.DrawArc(rim, x - rx, y - ry, 2 * rx, 2 * ry, 197, 145);
            }
        }

        private static readonly float[,] Clouds = { { -19,-15,16,0 }, { 18,-13,18,16 },
                                                    { -16,10,16,24 }, { 15,11,17,32 } };
        private static readonly int[] Cream = { 0xecd8b0, 0xffefc7, 0xf4e4c3, 0xffe9ae };

        private void DrawCloud(Graphics g, float cx, float cy, double time, int i)
        {
            double delay = Clouds[i,3] / 1000.0;
            float p = Out(Phase(time, .210 + delay, .359 + delay));
            float fade = 1 - Ease(time, .443 + delay, .744 + delay);
            if (p <= 0 || fade <= 0) return;
            float drift = Phase(time, .326, .780);
            float r = Clouds[i,2] * unit * (.27f + .73f * p + .12f * drift);
            float x = cx + facing * Clouds[i,0] * unit * (p + .53f * drift);
            float y = cy + unit * (Clouds[i,1] * p - (12 + i) * drift);
            GraphicsState saved = g.Save();
            try {
                g.TranslateTransform(x, y); g.RotateTransform(facing * ((i % 2 == 0 ? -17 : 16) + 7 * drift));
                g.ScaleTransform(r, r);
                using (GraphicsPath lobe = new GraphicsPath()) {
                    lobe.AddBezier(-.92f,.21f,-1.24f,-.22f,-.82f,-.71f,-.48f,-.62f);
                    lobe.AddBezier(-.48f,-.62f,-.42f,-1.08f,.12f,-1.03f,.32f,-.79f);
                    lobe.AddBezier(.32f,-.79f,.81f,-1.01f,1.07f,-.50f,.92f,-.23f);
                    lobe.AddBezier(.92f,-.23f,1.28f,.08f,1.01f,.62f,.60f,.66f);
                    lobe.AddBezier(.60f,.66f,.39f,1.01f,-.18f,.93f,-.33f,.74f);
                    lobe.AddBezier(-.33f,.74f,-.77f,.87f,-1.14f,.58f,-.92f,.21f);
                    lobe.CloseFigure();
                    using (Brush fill = new SolidBrush(Tint(Cream[i], fade)))
                    using (Pen line = new Pen(Tint(0xa58d67, .80f * fade), .87f * unit / r))
                    using (Pen shine = new Pen(Tint(0xfff6d9, fade), 1.45f * unit / r)) {
                        g.FillPath(fill, lobe); g.DrawPath(line, lobe);
                        shine.StartCap = shine.EndCap = LineCap.Round;
                        g.DrawBezier(shine, -.56f,-.19f, -.51f,-.34f, -.43f,-.44f, -.29f,-.45f);
                    }
                }
            } finally { g.Restore(saved); }
        }

        // Horizontal impulse, upward impulse, gravity, start delay and point radius.
        private static readonly float[,] Stars = { {-57,-33,39,0,4.2f}, {-26,-61,55,15,3.3f},
            {46,-54,52,28,3.9f}, {66,-19,36,0,3.4f}, {-41,13,21,44,2.9f}, {34,10,27,57,2.7f} };
        private static readonly int[] Foil = { 0xf1bb4d, 0xa8c7a1, 0xe8a94c, 0xebc463, 0x95b990, 0xe2a452 };

        private void DrawStar(Graphics g, float cx, float cy, double time, int i)
        {
            double delay = Stars[i,3] / 1000.0;
            float p = Phase(time, .259 + delay, .686 + delay);
            if (p <= 0 || p >= 1) return;
            float a = Ease(p, 0, .12) * (1 - Ease(p, .50, 1));
            float r = Stars[i,4] * unit * (1 - .40f * p);
            float flight = 1 - (float)Math.Pow(1 - p, 1.65);
            float dx = facing * Stars[i,0] * unit;
            float room = dx < 0 ? cx : pose.Width - cx;
            dx = Math.Sign(dx) * Math.Min(Math.Abs(dx), Math.Max(0, room - 5 * unit));
            float x = cx + dx * flight;
            float y = cy + unit * (Stars[i,1] * flight + Stars[i,2] * p * p);
            y = Math.Max(r, Math.Min(pose.Height - r, y));
            double angle = (p * 2.4 + .38) * Math.Sign(dx);
            PointF[] points = new PointF[8];
            for (int n = 0; n < 8; ++n) {
                double phi = angle + n * Math.PI / 4;
                float radius = (n % 2 == 0 ? 1 : .33f) * r;
                points[n] = new PointF(x + radius * (float)Math.Cos(phi), y + radius * (float)Math.Sin(phi));
            }
            using (Brush b = new SolidBrush(Tint(Foil[i], a)))
            using (Pen edge = new Pen(Tint(0x7d725d, a * .8f), unit * .72f)) {
                g.FillPolygon(b, points); g.DrawPolygon(edge, points);
            }
        }

        private void DrawHandle(Graphics g, float cx, double time)
        {
            float p = Phase(time, .294, .757);
            if (p <= 0 || p >= 1) return;
            float a = Ease(p, 0, .095) * (1 - Ease(p, .61, 1));
            float roofY = ink.Top + ink.Height * .07f;
            float rise = Math.Max(0, Math.Min(30 * unit, roofY - 6 * unit));
            GraphicsState saved = g.Save();
            try {
                g.TranslateTransform(cx + facing * unit * (30 * p - 3),
                    roofY - rise * (float)Math.Sin(Math.PI * p) + 39 * unit * p * p);
                g.RotateTransform(facing * (-22 + 202 * p));
                g.ScaleTransform(unit, unit * (.38f + .62f * Math.Abs((float)Math.Cos(Math.PI * p))));
                using (Pen edge = new Pen(Tint(0x504747, a), 3.4f))
                using (Pen brass = new Pen(Tint(0xecc16a, a), 1.8f))
                using (Pen glint = new Pen(Tint(0xfff0bb, a), .8f)) {
                    g.DrawEllipse(edge, -5.1f, -3.9f, 10.2f, 7.8f);
                    g.DrawEllipse(brass, -5.1f, -3.9f, 10.2f, 7.8f);
                    g.DrawArc(glint, -5.1f, -3.9f, 10.2f, 7.8f, 205, 92);
                }
            } finally { g.Restore(saved); }
        }

        public void Dispose() { landingPose = null; pose.Dispose(); }
    }
}

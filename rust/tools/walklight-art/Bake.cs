// Development-only exporter. The legacy painter and its embedded sheets are compiled
// into this temporary tool. The distributed player consumes ordinary PNGs and JSON.
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Web.Script.Serialization;

namespace EFishientDesktop
{
    public sealed class Take {
        public string Name, Source, Mode, State;
        public int Count;
        public double Start, Span, Fps;
    }

    internal static class Bake {
        static readonly Rectangle Stage = new Rectangle(0, 0, 220, 198);

        static double Clock(Take take, int index) {
            // Performances include the neutral landing. A loop instead samples [0, duration).
            return take.Start + (take.Span > 0
                ? take.Span * index / Math.Max(1, take.Count - 1) : index / take.Fps);
        }

        static void Paint(Graphics g, Take take, int i, DeletionBloom bloom) {
            if (bloom != null) {
                bloom.Draw(g, Stage, i * bloom.Duration / (take.Count - 1));
            } else if (take.Mode == "turn") {
                double p = (double)i / (take.Count-1);
                SpritePainter.DrawSession(g, Stage, take.Source, take.Start, false, p, 0);
            } else if (take.Mode == "settle") {
                double p = (double)i / (take.Count-1);
                var tool = new ToolFrame { Clip = take.Source, Seconds = take.Start,
                                          WaitingMix = p*p*(3-2*p) };
                SpritePainter.DrawToolFrame(g, Stage, tool, .18*p, 0);
            } else {
                double clock = Clock(take,i);
                // Bring the independent lens pulse back to full brightness in the
                // final hand-rest interval without interrupting either painted wave.
                if (take.Source == "attention" && clock > 5.25)
                    clock = 5.25 + (clock-5.25)*(6.45-5.25)/(7.6-5.25);
                SpritePainter.DrawSession(g, Stage, take.Source, clock, false, 0, 0);
            }
        }

        static DeletionBloom Capture(Take take, string output) {
            if (take.Source == "stopped") {
                using (var seated = new Bitmap(Path.Combine(output, "seated-bloom-source.png"))) {
                    return DeletionBloom.Capture(Stage.Size,take.State,1,false,false,
                        delegate(Graphics g,Rectangle art) { g.DrawImageUnscaled(seated,art.Location); });
                }
            }
            bool walking = take.State == "working" && take.Source == "working";
            Action<Graphics,Rectangle,double> pose = delegate(Graphics g,Rectangle art,double offset) {
                SpritePainter.DrawSession(g, art, take.Source, take.Start+offset, false, 0, 0);
            };
            var bloom = DeletionBloom.Capture(Stage.Size,take.State,1,walking,false,
                delegate(Graphics g,Rectangle art) { pose(g,art,0); });
            if (walking) bloom.SetLandingPose(pose);
            return bloom;
        }

        static string Key(Bitmap frame, byte[] pixels, HashAlgorithm hash) {
            var data = frame.LockBits(Stage, ImageLockMode.ReadOnly, PixelFormat.Format32bppPArgb);
            try { Marshal.Copy(data.Scan0,pixels,0,pixels.Length); }
            finally { frame.UnlockBits(data); }
            return Convert.ToBase64String(hash.ComputeHash(pixels));
        }

        static object Export(Take take, string output) {
            var images = new List<Bitmap>();
            var seen = new Dictionary<string,int>();
            var frames = new List<int>();
            try {
                using (var hash = SHA256.Create())
                using (var bloom = take.Mode == "delete" ? Capture(take,output) : null) {
                    var pixels = new byte[Stage.Width*Stage.Height*4];
                    for (int i=0; i<take.Count; i++) {
                        var frame = new Bitmap(Stage.Width,Stage.Height,PixelFormat.Format32bppPArgb);
                        using (var g = Graphics.FromImage(frame)) Paint(g,take,i,bloom);
                        string key = Key(frame,pixels,hash);
                        int index;
                        if (seen.TryGetValue(key,out index)) frame.Dispose();
                        else {
                            index = images.Count;
                            seen.Add(key,index);
                            images.Add(frame);
                        }
                        frames.Add(index);
                    }
                }
                // Keep rows within one GPU texture and avoid large empty trailing pages.
                int columns = Math.Min(images.Count,Math.Max(1,(int)Math.Ceiling(Math.Sqrt(images.Count*Stage.Height/(double)Stage.Width))));
                int rows = (images.Count+columns-1)/columns;
                var file = take.Name+".png";
                using (var atlas = new Bitmap(columns*Stage.Width,rows*Stage.Height,PixelFormat.Format32bppArgb)) {
                    using (var g = Graphics.FromImage(atlas)) {
                        g.CompositingMode = CompositingMode.SourceCopy;
                        for (int i=0; i<images.Count; i++)
                            g.DrawImageUnscaled(images[i],(i%columns)*Stage.Width,(i/columns)*Stage.Height);
                    }
                    atlas.Save(Path.Combine(output,file),ImageFormat.Png);
                }
                float scale = 0;
                PointF foot = new PointF();
                if (take.Mode == "act" && (take.Source == "working" || take.Source.StartsWith("walk_")))
                    foot = SpritePainter.WalkRegistration(Stage.Size, take.Source, out scale);
                return new { name=take.Name, atlas=file, frameSize=new[]{Stage.Width,Stage.Height}, columns=columns,
                             frames=frames, registration=new[]{foot.X,foot.Y,scale} };
            } finally { foreach (var frame in images) frame.Dispose(); }
        }

        static void Main(string[] args) {
            var json = new JavaScriptSerializer { MaxJsonLength=4000000 };
            var takes = json.Deserialize<Take[]>(File.ReadAllText(args[0]));
            var result = new List<object>();
            // Opening the WPF/WIC catalog can initialize process DPI awareness.
            // Allocate even the very first GDI frame after that initialization.
            SpritePainter.Prepare(Stage.Size);
            foreach (var take in takes) result.Add(Export(take,args[1]));
            File.WriteAllText(args[2],json.Serialize(result));
        }
    }
}

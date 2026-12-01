using System;

namespace EFishientDesktop
{
    internal struct ToolFrame
    {
        internal string Clip;
        internal double Seconds, WaitingMix;
    }

    // Per-session presentation time. The receiver's state, labels and priority
    // are independent of the last illustrated tool cycle.
    internal sealed class ToolPlayback
    {
        private const double BlendSeconds = .18;
        private string clip;
        private double started, finishing = Double.NaN, waiting = Double.NaN;
        private bool resumeWalkAtEnd;

        internal bool WaitingAfterTool {
            get {
                double period, step;
                return !Double.IsNaN(waiting) && clip != null && SpritePainter.ToolTiming(clip, out period, out step);
            }
        }

        internal void Observe(string state, string toolKind, string observation, double animationTime)
        {
            if (state == "waiting") {
                if (clip != null && Double.IsNaN(waiting)) {
                    waiting = animationTime;
                    if (Double.IsNaN(finishing)) finishing = animationTime;
                }
                return;
            }
            string next = state == "working" ? SpritePainter.ToolClip(toolKind) : null;
            bool recent = state == "working" && observation == "recent_tool";
            if (next == null) {
                // A completion can lose its category. Finish the illustration
                // already underway without starting one for an untyped call.
                if (recent && clip != null && Double.IsNaN(waiting)) {
                    if (Double.IsNaN(finishing)) finishing = animationTime;
                    resumeWalkAtEnd = true;
                } else Clear();
                return;
            }
            resumeWalkAtEnd = false;
            // A live call after completion (or another observed wait) is a
            // new episode, even if both tools use the same illustration.
            if (clip != next || !Double.IsNaN(waiting) || (!recent && !Double.IsNaN(finishing))) {
                clip = next;
                started = animationTime;
                finishing = waiting = Double.NaN;
            }
            if (recent && Double.IsNaN(finishing)) finishing = animationTime;
        }

        internal void Clear()
        {
            clip = null;
            resumeWalkAtEnd = false;
            finishing = waiting = Double.NaN;
        }

        internal ToolFrame Sample(double animationTime)
        {
            double period, frameTime;
            if (clip == null || !SpritePainter.ToolTiming(clip, out period, out frameTime)) return new ToolFrame();
            double elapsed = Math.Max(0, animationTime - started);
            var frame = new ToolFrame { Clip = clip, Seconds = elapsed };
            if (Double.IsNaN(finishing)) return frame;
            // At an exact cycle boundary the completed cycle is sufficient.
            // A tool first discovered through a completion gets one full cycle.
            double laps = Math.Max(1, Math.Ceiling((finishing - started) / period - 1e-9));
            double end = laps * period;
            // Yellow arriving during this last cycle gets the usual blend.
            // If walking already resumed, a later yellow cannot revive the tool.
            if (resumeWalkAtEnd && elapsed >= end && (Double.IsNaN(waiting) || waiting >= started + end))
                return new ToolFrame();
            frame.Seconds = Math.Min(elapsed, end - frameTime * .5);
            if (Double.IsNaN(waiting)) return frame;
            double blend = (animationTime - Math.Max(started + end, waiting)) / BlendSeconds;
            if (blend >= 1) return new ToolFrame();
            if (blend > 0) frame.WaitingMix = blend * blend * (3 - 2 * blend);
            return frame;
        }
    }
}

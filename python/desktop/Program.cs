using System;
using System.Reflection;
using System.Threading;
using System.Windows.Forms;

[assembly: AssemblyTitle("eFishient 经典版")]
[assembly: AssemblyProduct("eFishient")]
[assembly: AssemblyDescription("Codex 会话桌面悬浮窗")]
[assembly: AssemblyVersion("1.0.0.0")]

namespace EFishientDesktop
{
    internal static class Program
    {
        [STAThread]
        private static void Main()
        {
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);

            bool first;
            using (var activate = new EventWaitHandle(false, EventResetMode.AutoReset,
                @"Local\StackLamp.Walklight.Activate", out first))
            {
                if (!first)
                {
                    activate.Set();
                    return;
                }
                using (var form = new FloatingLampForm())
                {
                    RegisteredWaitHandle listener = null;
                    form.Load += delegate
                    {
                        listener = ThreadPool.RegisterWaitForSingleObject(activate, delegate
                        {
                            try
                            {
                                form.BeginInvoke(new Action(delegate
                                {
                                    if (!form.IsDisposed) form.ShowWidget();
                                }));
                            }
                            catch (InvalidOperationException) { /* Window closed during activation. */ }
                        }, null, Timeout.Infinite, false);
                    };
                    try { Application.Run(form); }
                    finally { if (listener != null) listener.Unregister(null); }
                }
            }
        }
    }
}

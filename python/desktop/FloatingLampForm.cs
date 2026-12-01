using System;
using System.ComponentModel;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading.Tasks;
using System.Windows.Forms;

namespace EFishientDesktop
{
    internal sealed class FloatingLampForm : Form
    {
        private static readonly Color Ink = Color.FromArgb(30, 41, 63);
        private static readonly Color Paper = Color.FromArgb(255, 249, 233);
        private static readonly Color Trim = Color.FromArgb(207, 196, 172);
        private static readonly Color Muted = Color.FromArgb(80, 87, 91);
        private static readonly Color HeaderColor = Color.FromArgb(247, 239, 218);
        // On the standard Windows message timer, 16 ms can round up to two ticks.
        private const int ActiveInterval = 15, IdleInterval = 65;
        private const double FinishedRetentionSeconds = 60;
        // A detach snapshot can precede a separately delivered deletion notification.
        private const double MissingGraceSeconds = 2.5;

        private readonly LampFeed feed = new LampFeed();
        private readonly Dictionary<string, SessionView> known = new Dictionary<string, SessionView>(StringComparer.Ordinal);
        private readonly List<SessionView> ordered = new List<SessionView>();
        private readonly List<SessionView> shown = new List<SessionView>();
        private readonly List<SessionView> departures = new List<SessionView>();
        private readonly HashSet<string> deleted = new HashSet<string>(StringComparer.Ordinal);
        private readonly HashSet<string> hidden = new HashSet<string>(StringComparer.Ordinal);
        private readonly Stopwatch clock = Stopwatch.StartNew();
        private readonly Timer pollTimer = new Timer();
        private readonly Timer animationTimer = new Timer();
        private readonly Panel header = new Panel(), viewport = new Panel();
        private readonly Label title = new Label(), footer = new Label();
        private readonly Button choose = new Button(), more = new Button();
        private readonly VScrollBar scroll = new VScrollBar();
        private readonly ContextMenuStrip picker = new ContextMenuStrip(), menu = new ContextMenuStrip();
        private readonly ToolStripMenuItem pauseItem = new ToolStripMenuItem(), roamItem = new ToolStripMenuItem();
        private readonly ToolStripMenuItem modeItem = new ToolStripMenuItem();
        private readonly ToolStripMenuItem publishLockItem = new ToolStripMenuItem("发布所选会话数量");
        private readonly NotifyIcon tray = new NotifyIcon();
        private readonly ToolTip tips = new ToolTip();
        private readonly string settingsFile;
        private readonly LockWidgetStatus lockStatus;
        private bool lockWidget;
        private readonly Font titleFont = new Font("Microsoft YaHei UI", 11.5f, FontStyle.Bold);
        private readonly Font cardFont = new Font("Microsoft YaHei UI", 10.5f, FontStyle.Bold);
        private readonly Font statusFont = new Font("Microsoft YaHei UI", 9f);
        private readonly Font fineFont = new Font("Microsoft YaHei UI", 8f);
        private readonly SessionCard emptyCard;
        private Icon ownedIcon;
        private bool busy, closing, seen, online, paused, roam, dragging, layingOut, keyboardHold;
        private bool animationStarted, hasMobileSession, hasAttention, walkers, hiddenToTray;
        private bool artLoading = true, artUnavailable;
        private float scale = 1;
        private Point? anchor;
        private Point grab;
        private double time, lastTick, lastAnimationTick, roamX, roamY;
        private int horizontal = -1, vertical = 1;

        [DllImport("user32.dll")]
        private static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int cx, int cy, uint flags);
        [DllImport("user32.dll", EntryPoint = "SystemParametersInfoW")]
        private static extern bool ReadSystemAnimation(uint action, uint unused, out int value, uint flags);

        internal FloatingLampForm()
        {
            settingsFile = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                "StackLamp", "desktop.settings");
            lockStatus = new LockWidgetStatus(Path.Combine(Path.GetDirectoryName(settingsFile), "lock-widget.json"));
            int motion;
            paused = ReadSystemAnimation(0x1042, 0, out motion, 0) && motion == 0;
            LoadSettings();
            if (walkers) Opacity = 0;
            Text = "eFishient 经典版";
            Font = statusFont;
            BackColor = Ink;
            FormBorderStyle = FormBorderStyle.None;
            ShowInTaskbar = false;
            StartPosition = FormStartPosition.Manual;
            AutoScaleMode = AutoScaleMode.None;
            TopMost = true;
            DoubleBuffered = true;
            KeyPreview = true;
            AccessibleName = "eFishient 经典版桌面悬浮窗";
            header.BackColor = HeaderColor;
            title.Text = "eFishient";
            title.Font = titleFont;
            title.ForeColor = Ink;
            title.TextAlign = ContentAlignment.MiddleLeft;
            header.Controls.AddRange(new Control[] { title, choose, more });
            ConfigureButton(choose, "选择会话", "选择显示的会话");
            ConfigureButton(more, "更多", "设置、隐藏与退出");
            tips.ShowAlways = true;
            tips.AutoPopDelay = 30000;
            tips.SetToolTip(title, "拖动标题栏移动悬浮窗");
            EnableDragging(header);
            EnableDragging(title);
            viewport.BackColor = Paper;
            viewport.AccessibleName = "已选择的会话";
            footer.BackColor = HeaderColor;
            footer.ForeColor = Muted;
            footer.Font = fineFont;
            footer.TextAlign = ContentAlignment.MiddleLeft;
            emptyCard = new SessionCard(this);
            viewport.Controls.Add(emptyCard);
            Controls.AddRange(new Control[] { header, viewport, scroll, footer });
            scroll.ValueChanged += delegate { if (!layingOut) PositionCards(); };
            viewport.MouseWheel += Wheel;
            emptyCard.MouseWheel += Wheel;
            choose.Click += delegate { ShowDropDown(picker, choose); };
            more.Click += delegate { ShowDropDown(menu, more); };
            BuildMenus();
            try { ownedIcon = Icon.ExtractAssociatedIcon(Application.ExecutablePath); } catch { }
            Icon = ownedIcon ?? SystemIcons.Application;
            tray.Icon = Icon;
            tray.Text = "eFishient 经典版";
            tray.ContextMenuStrip = menu;
            tray.DoubleClick += delegate { ShowWidget(); };
            animationTimer.Interval = ActiveInterval;
            animationTimer.Tick += Animate;
            pollTimer.Interval = 1000;
            pollTimer.Tick += Poll;
            Deactivate += delegate { keyboardHold = false; };
            RefreshEmpty();
            RefreshFooter();
        }

        protected override bool ShowWithoutActivation { get { return true; } }
        protected override void OnLoad(EventArgs e)
        {
            base.OnLoad(e);
            using (Graphics g = CreateGraphics()) scale = Math.Max(0.8f, g.DpiX / 96f);
            Screen screen = anchor.HasValue ? Screen.FromPoint(anchor.Value) : Screen.PrimaryScreen;
            SizeFor(screen.WorkingArea);
            Location = ClampPoint(anchor ?? Corner(screen.WorkingArea), screen.WorkingArea);
            ResetDrift();
            LayoutWidget();
            tray.Visible = true;
        }

        protected override void OnShown(EventArgs e)
        {
            base.OnShown(e);
            lastTick = clock.Elapsed.TotalSeconds;
            animationStarted = true;
            if (walkers) { Hide(); Opacity = 1; }
            PrepareArtwork();
            ScheduleAnimation(false);
            pollTimer.Start();
            PublishLockStatus();
            Poll(this, EventArgs.Empty);
        }

        private async void PrepareArtwork()
        {
            Size size = new Size(D(90), RowHeight - D(6));
            try { await Task.Run(delegate { SpritePainter.Prepare(size); }); }
            catch (Exception) { artUnavailable = true; }
            if (closing || IsDisposed) return;
            artLoading = false;
            viewport.Invalidate(true);
            SyncWalkers();
            ScheduleAnimation(false);
        }

        internal void ShowWidget()
        {
            if (closing || IsDisposed) return;
            if (InvokeRequired) { BeginInvoke(new Action(ShowWidget)); return; }
            hiddenToTray = false;
            if (walkers) {
                SyncWalkers();
                ScheduleAnimation(false);
                if (shown.Count == 0) menu.Show(Cursor.Position);
                else foreach (SessionView view in shown) if (view.Walker != null) view.Walker.BringToFront();
                return;
            }
            Rectangle work = Screen.FromRectangle(Bounds).WorkingArea;
            SizeFor(work);
            Location = ClampPoint(Location, work);
            WindowState = FormWindowState.Normal;
            LayoutWidget();
            Show();
            BringToFront();
            Activate();
            ResetDrift();
        }

        private void SetWalkers(bool value)
        {
            ClearDepartures();
            walkers = value;
            hiddenToTray = false;
            if (walkers) Hide();
            else ShowWidget();
            RebuildView();
            if (!walkers) viewport.Invalidate(true);
            SaveSettings();
        }

        private void HideToTray()
        {
            hiddenToTray = true;
            Hide();
            ClearDepartures();
            RebuildView();
            ScheduleAnimation(false);
        }

        private int D(int units) { return Math.Max(1, (int)Math.Round(units * scale)); }
        private int RowHeight { get { return D(113); } }
        private Point Corner(Rectangle work)
        {
            return new Point(work.Right - Width - D(16), work.Top + D(16));
        }
        private Point ClampPoint(Point p, Rectangle work)
        {
            return new Point(Math.Max(work.Left, Math.Min(p.X, work.Right - Width)),
                Math.Max(work.Top, Math.Min(p.Y, work.Bottom - Height)));
        }
        private void SizeFor(Rectangle work)
        {
            int rows = Math.Max(1, Math.Min(3, shown.Count));
            int content = D(44) + RowHeight * rows + D(25) + 2;
            int max = Math.Max(D(44) + RowHeight + D(25) + 2, (int)(work.Height * .64));
            Size desired = new Size(Math.Min(D(310), work.Width), Math.Min(work.Height, Math.Min(content, max)));
            if (Size != desired) Size = desired;
        }
        protected override void OnResize(EventArgs e)
        {
            base.OnResize(e);
            if (emptyCard != null && !closing) LayoutWidget();
            if (animationStarted) ScheduleAnimation(false);
        }
        protected override void OnVisibleChanged(EventArgs e)
        {
            base.OnVisibleChanged(e);
            if (animationStarted) ScheduleAnimation(false);
        }
        private void LayoutWidget()
        {
            if (layingOut || ClientSize.Width < 3 || ClientSize.Height < 3) return;
            layingOut = true;
            try
            {
                int w = ClientSize.Width - 2, h = ClientSize.Height - 2;
                int head = Math.Min(h, D(44)), foot = Math.Min(Math.Max(0, h - head), D(25));
                int view = Math.Max(1, h - head - foot);
                header.SetBounds(1, 1, w, head);
                int gap = D(6), btn = Math.Min(D(31), head), moreWidth = Math.Min(D(47), w / 4);
                more.SetBounds(Math.Max(0, w - moreWidth - gap), (head - btn) / 2, moreWidth, btn);
                int chooseWidth = Math.Min(D(77), Math.Max(1, w / 3));
                choose.SetBounds(Math.Max(0, more.Left - chooseWidth - gap), more.Top, chooseWidth, btn);
                title.SetBounds(D(12), 0, Math.Max(1, choose.Left - D(17)), head);
                footer.SetBounds(1, head + view + 1, w, foot);
                footer.Padding = new Padding(D(11), 0, 0, 0);
                int content = Math.Max(1, shown.Count) * RowHeight;
                bool needsScroll = content > view;
                int bar = needsScroll ? Math.Min(w, SystemInformation.VerticalScrollBarWidth) : 0;
                viewport.SetBounds(1, head + 1, Math.Max(1, w - bar), view);
                scroll.SetBounds(viewport.Right, viewport.Top, bar, view);
                scroll.Minimum = 0;
                int maxOffset = Math.Max(0, content - view);
                if (scroll.Value > maxOffset) scroll.Value = maxOffset;
                scroll.Maximum = Math.Max(0, content - 1);
                scroll.LargeChange = view;
                scroll.SmallChange = Math.Max(1, RowHeight / 3);
                scroll.Visible = needsScroll;
                PositionCards();
            }
            finally { layingOut = false; }
        }
        private void PositionCards()
        {
            int offset = scroll.Visible ? scroll.Value : 0;
            emptyCard.SetBounds(0, 0, viewport.ClientSize.Width, viewport.ClientSize.Height);
            for (int i = 0; i < shown.Count; i++)
                shown[i].Card.SetBounds(0, i * RowHeight - offset, viewport.ClientSize.Width, RowHeight);
            if (animationStarted) ScheduleAnimation(false);
        }
        private void Wheel(object sender, MouseEventArgs e)
        {
            if (!scroll.Visible || e.Delta == 0) return;
            int max = Math.Max(0, scroll.Maximum - scroll.LargeChange + 1);
            scroll.Value = Math.Max(0, Math.Min(max, scroll.Value - Math.Sign(e.Delta) * RowHeight / 2));
            HandledMouseEventArgs handled = e as HandledMouseEventArgs;
            if (handled != null) handled.Handled = true;
        }
        private void RevealCard(SessionCard card)
        {
            if (!scroll.Visible) return;
            int delta = card.Top < 0 ? card.Top : Math.Max(0, card.Bottom - viewport.ClientSize.Height);
            if (delta != 0) scroll.Value = Math.Max(0, Math.Min(scroll.Maximum - scroll.LargeChange + 1, scroll.Value + delta));
        }

        private void ConfigureButton(Button button, string caption, string accessible)
        {
            button.Text = caption;
            button.AccessibleName = accessible;
            button.Font = fineFont;
            button.FlatStyle = FlatStyle.Flat;
            button.FlatAppearance.BorderColor = Trim;
            button.BackColor = Paper;
            button.ForeColor = Ink;
            button.UseMnemonic = false;
        }
        private void ShowDropDown(ContextMenuStrip strip, Control owner)
        {
            if (strip.Visible) { strip.Close(); return; }
            strip.Show(owner, new Point(owner.Width, owner.Height), ToolStripDropDownDirection.BelowLeft);
        }
        private void BuildMenus()
        {
            picker.Font = statusFont;
            picker.ShowImageMargin = false;
            picker.ShowCheckMargin = true;
            picker.ShowItemToolTips = true;
            picker.Items.Add("等待会话");
            picker.Opening += delegate { FillPicker(); };
            picker.Closing += delegate(object sender, ToolStripDropDownClosingEventArgs e) {
                if (e.CloseReason == ToolStripDropDownCloseReason.ItemClicked) e.Cancel = true;
            };
            menu.Font = statusFont;
            menu.Items.Add("显示 eFishient", null, delegate { ShowWidget(); });
            modeItem.Click += delegate { SetWalkers(!walkers); };
            menu.Items.Add(modeItem);
            var selectItem = new ToolStripMenuItem("选择会话…");
            selectItem.Click += delegate {
                Point point = menu.PointToScreen(new Point(selectItem.Bounds.Left, selectItem.Bounds.Bottom));
                BeginInvoke(new Action(delegate { if (!closing) picker.Show(point); }));
            };
            menu.Items.Add(selectItem);
            ToolStripItem cornerItem = menu.Items.Add("移回屏幕右上角", null, delegate {
                Rectangle work = Screen.FromRectangle(Bounds).WorkingArea;
                Location = ClampPoint(Corner(work), work);
                anchor = Location; ResetDrift(); SaveSettings(); ShowWidget();
            });
            menu.Items.Add(new ToolStripSeparator());
            pauseItem.Text = "暂停动作";
            roamItem.Text = "桌面漫游";
            menu.Items.Add(pauseItem);
            menu.Items.Add(roamItem);
            pauseItem.Click += delegate {
                UpdateClock();
                if (!paused) foreach (SessionView view in ordered) {
                    if (view.State == "waiting") view.FrozenWait = ElapsedFor(view);
                }
                paused = !paused;
                if (!paused) foreach (SessionView view in ordered) view.PosterWhilePaused = false;
                SyncWalkers();
                ScheduleAnimation(false);
                RefreshFooter(); viewport.Invalidate(true); SaveSettings();
            };
            roamItem.Click += delegate { roam = !roam; ResetDrift(); ScheduleAnimation(false); RefreshFooter(); SaveSettings(); };
            var lockMenu = new ToolStripMenuItem("锁屏状态卡");
            publishLockItem.ToolTipText = "按状态汇总勾选的会话。标题和会话 ID 仅在桌面显示。";
            publishLockItem.Click += delegate {
                lockWidget = !lockWidget;
                PublishLockStatus();
                SaveSettings();
            };
            lockMenu.DropDownItems.Add(publishLockItem);
            var installWidget = new ToolStripMenuItem("安装锁屏小组件…");
            installWidget.Click += async delegate {
                installWidget.Enabled = false;
                try { await InstallLockWidget(); }
                finally { if (!closing) installWidget.Enabled = true; }
            };
            lockMenu.DropDownItems.Add(installWidget);
            lockMenu.DropDownItems.Add("打开 Windows 锁屏设置…", null, delegate {
                try { Process.Start(new ProcessStartInfo("ms-settings:lockscreen") { UseShellExecute = true }); }
                catch (Win32Exception error) { MessageBox.Show("无法打开锁屏设置。" + Environment.NewLine + error.Message, "锁屏状态卡"); }
            });
            menu.Items.Add(lockMenu);
            menu.Items.Add(new ToolStripSeparator());
            menu.Items.Add("隐藏到托盘", null, delegate { HideToTray(); });
            menu.Items.Add("退出 eFishient", null, delegate { Close(); });
            menu.Opening += delegate {
                modeItem.Text = walkers ? "切回会话列表" : "桌面散步（仅角色）";
                pauseItem.Checked = paused;
                roamItem.Checked = roam;
                publishLockItem.Checked = lockWidget;
                roamItem.Visible = cornerItem.Visible = !walkers;
            };
        }
        private async Task InstallLockWidget()
        {
            string root = AppDomain.CurrentDomain.BaseDirectory;
            string relative = Path.Combine("lock-widget", "Install-LockWidget.ps1");
            string script = Path.Combine(root, relative);
            if (!File.Exists(script) && File.Exists(Path.Combine(root, "desktop", "build.py"))) {
                string dist = Path.Combine(root, "..", "dist");
                script = Path.Combine(dist, "eFishient-Classic-Windows-x64", relative);
                if (!File.Exists(script)) script = Path.Combine(dist, "StackLamp-Windows-x64", relative);
            }
            if (!File.Exists(script)) {
                MessageBox.Show("请完整解压桌面便携包，保留 lock-widget 文件夹，再从菜单安装。", "缺少锁屏小组件");
                return;
            }
            string shell = Path.Combine(Environment.SystemDirectory, @"WindowsPowerShell\v1.0\powershell.exe");
            try {
                using (Process installer = Process.Start(new ProcessStartInfo {
                    FileName = shell, WorkingDirectory = Path.GetDirectoryName(script), UseShellExecute = true,
                    WindowStyle = ProcessWindowStyle.Hidden,
                    Arguments = "-NoLogo -NoProfile -ExecutionPolicy RemoteSigned -File \"" + script + "\""
                })) {
                    await Task.Run(() => installer.WaitForExit());
                    if (closing) return;
                    // The helper displays its specific success or installation error itself.
                    if (installer.ExitCode != 0 && installer.ExitCode != 2) {
                        MessageBox.Show("安装程序已退出（" + installer.ExitCode + "）。可在 lock-widget 文件夹运行 Install-LockWidget.ps1 查看详细信息。", "锁屏小组件安装未完成");
                    }
                }
            }
            catch (Win32Exception error) { MessageBox.Show(error.Message, "无法打开锁屏小组件安装程序"); }
        }
        private void PublishLockStatus()
        {
            LockWidgetStatus.Counts counts = new LockWidgetStatus.Counts();
            if (lockWidget && online)
                foreach (SessionView view in shown) if (!view.Departing) counts.Add(view.State, view.ToolKind);
            lockStatus.Publish(lockWidget, online, counts);
        }
        private void FillPicker()
        {
            while (picker.Items.Count > 0) {
                ToolStripItem item = picker.Items[0];
                picker.Items.RemoveAt(0); item.Dispose();
            }
            if (ordered.Count == 0) {
                picker.Items.Add(new ToolStripMenuItem(online ? "暂无可选会话" : "正在等待会话数据") { Enabled = false });
                return;
            }
            foreach (SessionView view in ordered)
            {
                string id = view.Id;
                StringInfo label = new StringInfo(view.Caption);
                string caption = label.LengthInTextElements > 32 ? label.SubstringByTextElements(0, 31) + "…" : view.Caption;
                ToolStripMenuItem option = new ToolStripMenuItem((caption + "  ·  " + view.ShortId).Replace("&", "&&"));
                option.Checked = !hidden.Contains(id);
                option.Tag = view;
                option.ShortcutKeyDisplayString = view.Retired ? "已收起" : "";
                option.CheckOnClick = true;
                option.ToolTipText = view.Title + Environment.NewLine + id;
                option.AccessibleName = view.Caption + "，" + view.ShortId;
                option.AccessibleDescription = "会话 ID " + id;
                option.Click += delegate {
                    if (option.Checked) hidden.Remove(id); else hidden.Add(id);
                    RebuildView(); SaveSettings();
                };
                picker.Items.Add(option);
            }
        }
        private void EnableDragging(Control handle)
        {
            handle.MouseDown += delegate(object sender, MouseEventArgs e) {
                if (e.Button != MouseButtons.Left) return;
                keyboardHold = false; dragging = true;
                Point p = Cursor.Position;
                grab = new Point(p.X - Left, p.Y - Top);
                handle.Capture = true;
            };
            handle.MouseMove += delegate {
                if (!dragging || !handle.Capture) return;
                Point p = Cursor.Position;
                Rectangle work = Screen.FromPoint(p).WorkingArea;
                MoveQuietly(ClampPoint(new Point(p.X - grab.X, p.Y - grab.Y), work));
            };
            handle.MouseUp += delegate(object sender, MouseEventArgs e) {
                if (e.Button == MouseButtons.Left && dragging) { FinishDrag(); handle.Capture = false; }
            };
            handle.MouseCaptureChanged += delegate { if (dragging && !handle.Capture) FinishDrag(); };
        }
        private void FinishDrag() { dragging = false; anchor = Location; ResetDrift(); SaveSettings(); }
        private void MoveQuietly(Point point)
        {
            if (point != Location && IsHandleCreated)
                SetWindowPos(Handle, IntPtr.Zero, point.X, point.Y, 0, 0, 0x0001 | 0x0004 | 0x0010);
        }
        private void ResetDrift() { roamX = Left; roamY = Top; }
        protected override bool ProcessCmdKey(ref Message msg, Keys keyData)
        {
            if ((keyData & Keys.KeyCode) == Keys.Tab) keyboardHold = true;
            if (keyData == Keys.Escape && !picker.Visible && !menu.Visible) keyboardHold = false;
            return base.ProcessCmdKey(ref msg, keyData);
        }

        private async void Poll(object sender, EventArgs e)
        {
            if (busy || closing) return;
            busy = true;
            try
            {
                LampSnapshot result = await feed.ReadAsync();
                if (closing || IsDisposed) return;
                Apply(result);
            }
            catch (Exception)
            {
                if (closing || IsDisposed) return;
                seen = true; online = false;
                foreach (SessionView view in ordered) SetState(view, "offline", "", true);
                RebuildView();
            }
            finally { busy = false; }
        }
        private void Apply(LampSnapshot rows)
        {
            seen = online = true;
            UpdateClock();
            double now = clock.Elapsed.TotalSeconds;
            bool settingsChanged = false;
            foreach (string id in rows.DeletedSessions) {
                if (!deleted.Add(id)) continue;
                SessionView view;
                if (known.TryGetValue(id, out view)) BeginDeparture(view, now);
                settingsChanged |= hidden.Remove(id);
            }
            if (settingsChanged) SaveSettings();
            HashSet<string> retained = new HashSet<string>(StringComparer.Ordinal);
            ordered.Clear();
            foreach (LampSession row in rows)
            {
                if (row == null || String.IsNullOrEmpty(row.Id) || deleted.Contains(row.Id) || !retained.Add(row.Id)) continue;
                SessionView view;
                if (!known.TryGetValue(row.Id, out view))
                {
                    view = new SessionView { Id = row.Id, WaitVariation = SpritePainter.WaitingVariation(row.Id),
                        Card = new SessionCard(this) };
                    known.Add(view.Id, view);
                    view.Card.View = view;
                    view.Card.MouseWheel += Wheel;
                    SessionCard card = view.Card;
                    card.Enter += delegate { RevealCard(card); card.Invalidate(); };
                    card.Leave += delegate { card.Invalidate(); };
                    viewport.Controls.Add(card);
                }
                string fullTitle = String.IsNullOrWhiteSpace(row.Title) ? "未命名会话" : row.Title.Trim();
                if (view.Title != fullTitle) {
                    view.Title = fullTitle;
                    view.Caption = String.Join(" ", fullTitle.Split((char[])null, StringSplitOptions.RemoveEmptyEntries));
                    tips.SetToolTip(view.Card, fullTitle + Environment.NewLine + view.Id);
                    view.Dirty = true;
                }
                if (row.State == "waiting") ObserveWaiting(view, row, now);
                SetState(view, row.State, row.Observation, toolKind: row.ToolKind);
                view.Missing = false;
                view.MissingUntil = null;
                if (row.State == "stopped") {
                    if (row.AgeSeconds.HasValue || !view.RetireAt.HasValue)
                        view.RetireAt = now + FinishedRetentionSeconds - row.AgeSeconds.GetValueOrDefault();
                } else if (row.State == "working" || row.State == "waiting" || row.State == "attention") {
                    view.RetireAt = null;
                }
                ordered.Add(view);
            }
            foreach (string id in new List<string>(known.Keys))
            {
                if (retained.Contains(id)) continue;
                SessionView view = known[id];
                // A detach can immediately follow the end event. Finish its original
                // grace period even though the receiver has already removed the row.
                if (view.RetireAt.HasValue && now < view.RetireAt.Value) {
                    view.Missing = true;
                    SetState(view, "stopped", "");
                    ordered.Add(view);
                } else {
                    if (!view.RetireAt.HasValue && IsPresented(view)) {
                        if (!view.MissingUntil.HasValue) view.MissingUntil = now + MissingGraceSeconds;
                        if (now < view.MissingUntil.Value) { ordered.Add(view); continue; }
                    }
                    RemoveCard(view);
                }
            }
            Dictionary<string, int> shortCounts = new Dictionary<string, int>(StringComparer.Ordinal);
            foreach (SessionView view in ordered)
            {
                view.ShortId = view.Id.Length <= 8 ? view.Id : view.Id.Substring(view.Id.Length - 8);
                int n; shortCounts.TryGetValue(view.ShortId, out n); shortCounts[view.ShortId] = n + 1;
            }
            foreach (SessionView view in ordered)
            {
                if (shortCounts[view.ShortId] > 1) view.ShortId = view.Id;
            }
            RebuildView();
        }
        private void RemoveCard(SessionView view)
        {
            ReleaseWalker(view);
            if (view.Bloom != null) { view.Bloom.Dispose(); view.Bloom = null; }
            tips.SetToolTip(view.Card, null);
            view.Card.Dispose();
            known.Remove(view.Id);
        }
        private bool IsPresented(SessionView view)
        {
            if (hiddenToTray || hidden.Contains(view.Id) || !shown.Contains(view)) return false;
            if (walkers) return view.Walker != null && view.Walker.Visible;
            return Visible && WindowState != FormWindowState.Minimized && view.Card.Visible &&
                viewport.ClientRectangle.IntersectsWith(view.Card.Bounds);
        }
        private void BeginDeparture(SessionView view, double now)
        {
            bool visible = IsPresented(view) && !(now >= view.RetireAt);
            if (visible) {
                bool reduced = paused || DeletionBloom.ReduceMotionRequested();
                // A display/DPI change can invalidate a drawing surface mid-poll.
                try {
                    if (walkers) visible = view.Walker.BeginDeletion(reduced);
                    else view.Bloom = view.Card.CaptureBloom(reduced);
                }
                catch (ExternalException) { visible = false; }
                catch (ArgumentException) { visible = false; }
                if (visible) {
                    view.Departing = true;
                    view.DepartSlot = shown.IndexOf(view);
                    view.DepartSince = now;
                    view.DepartDuration = DeletionBloom.DurationFor(reduced);
                    view.Tool.Clear();
                    tips.SetToolTip(view.Card, null);
                    known.Remove(view.Id);
                    departures.Add(view);
                    return;
                }
            }
            RemoveCard(view);
        }
        private void ClearDepartures()
        {
            foreach (SessionView view in departures) { shown.Remove(view); RemoveCard(view); }
            departures.Clear();
        }
        private static void ReleaseWalker(SessionView view)
        {
            if (view.Walker == null) return;
            view.Walker.Dispose();
            view.Walker = null;
        }

        private Point WalkerStart(Rectangle work, Size size)
        {
            int gap = D(12);
            int columns = Math.Max(1, work.Width / (size.Width + gap));
            int rows = Math.Max(1, work.Height / (size.Height + gap));
            int rangeX = Math.Max(0, work.Width - size.Width), rangeY = Math.Max(0, work.Height - size.Height);
            int marginX = Math.Min(gap, rangeX / 2), marginY = Math.Min(gap, rangeY / 2);
            Point best = work.Location;
            double bestDistance = -1;
            // Try the bottom-right slot first, then maximize distance from the
            // nearest visible character. New sessions do not displace existing ones.
            for (int row = rows - 1; row >= 0; row--) {
                for (int column = columns - 1; column >= 0; column--) {
                    int x = work.Left + (columns == 1 ? rangeX / 2 : marginX + column * (rangeX - 2 * marginX) / (columns - 1));
                    int y = work.Top + (rows == 1 ? rangeY / 2 : marginY + row * (rangeY - 2 * marginY) / (rows - 1));
                    double nearest = Double.MaxValue;
                    foreach (SessionView other in shown) {
                        if (other.Walker == null || !other.Walker.Visible) continue;
                        double dx = (other.Walker.Left - x) / (double)size.Width;
                        double dy = (other.Walker.Top - y) / (double)size.Height;
                        nearest = Math.Min(nearest, Math.Max(Math.Abs(dx), Math.Abs(dy)));
                    }
                    if (nearest > bestDistance) { bestDistance = nearest; best = new Point(x, y); }
                    if (nearest == Double.MaxValue) return best;
                }
            }
            return best;
        }

        private void SyncWalkers()
        {
            if (!animationStarted || closing) return;
            foreach (SessionView view in shown) {
                if (view.Departing) continue;
                if (!walkers) { ReleaseWalker(view); continue; }
                if (hiddenToTray) { if (view.Walker != null) view.Walker.Hide(); continue; }
                if (artLoading) continue;
                if (view.Walker == null) {
                    Rectangle work = Screen.FromRectangle(Bounds).WorkingArea;
                    Point start = WalkerStart(work, WalkingLampForm.SizeFor(work));
                    view.Walker = new WalkingLampForm(view.Id, work, start,
                        point => menu.Show(point), () => SetWalkers(false), view.Facing, view.Gaits);
                } else {
                    view.Walker.SetWorkingArea(Screen.FromRectangle(view.Walker.Bounds).WorkingArea);
                }
                view.Walker.WaitVariation = view.WaitVariation;
                view.Walker.Thoughts = view.Thoughts;
                view.Walker.UpdateToolSession(view.Title, view.State, view.ToolKind);
                view.Walker.PosterWhilePaused = view.PosterWhilePaused;
                if (!view.Walker.Visible) view.Walker.Show();
                view.Walker.TickPresentation(ElapsedFor(view), 0, paused, view.Tool.Sample(AnimationTime), view.Tool.WaitingAfterTool);
            }
        }
        private void ObserveWaiting(SessionView view, LampSession row, double now)
        {
            bool newTurn = !String.IsNullOrEmpty(row.Turn) && !String.IsNullOrEmpty(view.WaitTurn) && row.Turn != view.WaitTurn;
            if (!view.WaitSince.HasValue || newTurn) {
                view.Thoughts.Begin();
                // Older atlases rotate three cue phases on actual yellow entries.
                view.WaitBout = (view.WaitBout + 1) % 3;
                view.WaitVariation = (SpritePainter.WaitingVariation(view.Id) + view.WaitBout / 3.0) % 1;
                // "age" measures the last activity, not the start of yellow.
                // Only first discovery can use it as a lower bound. A directly
                // observed transition starts here; later heartbeats do not move it.
                bool discovering = view.State == null || view.State == "offline";
                double elapsed = row.StateAgeSeconds ?? (discovering ? row.AgeSeconds.GetValueOrDefault() : 0);
                view.WaitSince = now - elapsed;
                view.FrozenWait = elapsed;
                if (newTurn) {
                    view.PosterWhilePaused = paused;
                    view.Dirty = true;
                    if (view.Walker != null) view.Walker.RestartWait();
                }
            }
            if (!String.IsNullOrEmpty(row.Turn)) view.WaitTurn = row.Turn;
        }
        private double ElapsedFor(SessionView view)
        {
            if (view.State == "waiting" && view.WaitSince.HasValue)
                return Math.Max(0, paused ? view.FrozenWait : clock.Elapsed.TotalSeconds - view.WaitSince.Value);
            return Math.Max(0, AnimationTime - view.Since);
        }
        private int WaitingInterval(SessionView view)
        {
            if (view.Tool.Sample(AnimationTime).Clip != null) return ActiveInterval;
            return SpritePainter.WaitingIsMoving(ElapsedFor(view), view.WaitVariation) ? ActiveInterval : IdleInterval;
        }
        private void SetState(SessionView view, string state, string observation, bool disconnected = false,
                              string toolKind = null)
        {
            if (state != "working" && state != "waiting" && state != "attention" && state != "stopped") state = "offline";
            if (state != "waiting" && !disconnected) {
                view.WaitSince = null;
                view.WaitTurn = null;
            }
            if (state != "working") toolKind = null;
            if (state != "working" || toolKind != null) view.Gaits.EndWalk();
            if (paused && state == "waiting" && view.State != "waiting") view.Tool.Clear();
            view.Tool.Observe(state, toolKind, observation, AnimationTime);
            bool kindChanged = toolKind != view.ToolKind;
            if (view.State != state || kindChanged) {
                view.State = state; view.Since = AnimationTime;
                view.FinalPoseDrawn = false; view.PosterWhilePaused = paused;
                view.Dirty = true;
            }
            view.ToolKind = toolKind;
            view.Observation = observation ?? "";
        }
        private void RebuildView()
        {
            shown.Clear();
            hasMobileSession = hasAttention = false;
            double now = clock.Elapsed.TotalSeconds;
            for (int i = ordered.Count - 1; i >= 0; i--) {
                SessionView view = ordered[i];
                if (view.Missing && now >= view.RetireAt) {
                    ordered.RemoveAt(i);
                    RemoveCard(view);
                }
            }
            foreach (SessionView view in ordered)
            {
                view.Retired = now >= view.RetireAt;
                bool visible = !view.Retired && !hidden.Contains(view.Id);
                if (visible) {
                    view.Card.TabIndex = shown.Count; shown.Add(view);
                    if (view.State == "working" || view.State == "waiting") hasMobileSession = true;
                    if (view.State == "attention") hasAttention = true;
                } else ReleaseWalker(view);
                view.Card.Visible = visible;
                string accessible = view.Title + "，" + StateName(view.State, view.Observation, view.ToolKind) + "，" + view.Id;
                if (view.Card.AccessibleName != accessible) {
                    view.Card.AccessibleName = accessible;
                    view.Dirty = true;
                }
                if (visible && (view.Dirty || view.Card.DrawnId != view.ShortId)) {
                    view.Card.Invalidate(); view.Dirty = false; view.Card.DrawnId = view.ShortId;
                }
            }
            departures.Sort((a, b) => a.DepartSlot.CompareTo(b.DepartSlot));
            foreach (SessionView view in departures)
                shown.Insert(Math.Min(shown.Count, view.DepartSlot), view);
            emptyCard.Visible = shown.Count == 0;
            PublishLockStatus();
            if (picker.Visible) RefreshOpenPicker();
            RefreshEmpty();
            SyncWalkers();
            if (walkers || hiddenToTray) {
                ScheduleAnimation(false);
                RefreshFooter();
                return;
            }
            Rectangle work = Screen.FromRectangle(Bounds).WorkingArea;
            SizeFor(work);
            Point safe = ClampPoint(Location, work);
            if (safe != Location) { MoveQuietly(safe); ResetDrift(); }
            LayoutWidget();
            RefreshFooter();
        }
        private void RefreshOpenPicker()
        {
            if (ordered.Count == 0 && picker.Items.Count == 1 && picker.Items[0].Tag == null) return;
            if (picker.Items.Count != Math.Max(1, ordered.Count)) { FillPicker(); return; }
            foreach (ToolStripMenuItem item in picker.Items) {
                SessionView view = item.Tag as SessionView;
                if (view == null || !known.ContainsKey(view.Id)) { FillPicker(); return; }
                string badge = view.Retired ? "已收起" : "";
                if (item.ShortcutKeyDisplayString != badge) item.ShortcutKeyDisplayString = badge;
            }
        }
        private void RefreshEmpty()
        {
            string name, hint;
            if (ordered.Count > 0 && ordered.TrueForAll(view => hidden.Contains(view.Id))) {
                name = "会话都已隐藏"; hint = "打开“选择会话”恢复显示。";
            }
            else if (!seen) { name = "正在连接"; hint = "读取本机的会话状态。"; }
            else if (!online) { name = "接收器未连接"; hint = "恢复连接后会自动更新。"; }
            else if (ordered.Count > 0) { name = "已结束的会话已收起"; hint = "已选会话再次活动时会自动显示。"; }
            else { name = "等待会话"; hint = "有会话活动时，这里会亮灯。"; }
            if (name == emptyCard.EmptyTitle && hint == emptyCard.EmptyHint) return;
            emptyCard.EmptyTitle = name; emptyCard.EmptyHint = hint;
            emptyCard.AccessibleName = name + "。" + hint;
            emptyCard.Invalidate();
        }
        private void RefreshFooter()
        {
            string connection = !seen ? "连接中" : online ? "本机实时" : "离线重连中";
            string text = connection + "    ·    显示 " + (shown.Count - departures.Count) + " / " + ordered.Count +
                (paused ? "    ·    动作已暂停" : roam ? "    ·    桌面漫游" : "");
            if (footer.Text != text) footer.Text = text;
        }
        private double AnimationTime { get { return time + (paused ? 0 : Math.Max(0, clock.Elapsed.TotalSeconds - lastTick)); } }
        private void UpdateClock()
        {
            double now = clock.Elapsed.TotalSeconds;
            double delta = Math.Max(0, now - lastTick);
            lastTick = now;
            if (!paused) time += delta;
        }
        private void ScheduleAnimation(bool paint)
        {
            if (!animationStarted || closing) return;
            int bloomInterval = departures.Count == 0 ? 0 : ActiveInterval;
            if (hiddenToTray || paused) {
                SetAnimationInterval(bloomInterval); return;
            }
            if (walkers) {
                int delay = bloomInterval;
                foreach (SessionView view in shown) {
                    if (view.Departing) continue;
                    if (view.Walker == null || !view.Walker.Visible || !view.Walker.NeedsTick) continue;
                    int wanted = view.State == "waiting" ? WaitingInterval(view)
                        : view.State == "working" ? ActiveInterval : view.State == "offline" ? IdleInterval : 32;
                    if (delay == 0 || wanted < delay) delay = wanted;
                }
                SetAnimationInterval(delay);
                return;
            }
            if (!Visible || WindowState == FormWindowState.Minimized) { SetAnimationInterval(bloomInterval); return; }
            int interval = roam && hasMobileSession && !hasAttention ? ActiveInterval : bloomInterval;
            int row = RowHeight, offset = scroll.Visible ? scroll.Value : 0;
            int end = Math.Min(shown.Count, (offset + viewport.ClientSize.Height + row - 1) / row);
            for (int i = offset / row; i < end; i++)
            {
                SessionView view = shown[i];
                if (view.Departing || view.FinalPoseDrawn || artLoading || (artUnavailable && view.State != "attention")) continue;
                int wanted = view.State == "waiting" ? WaitingInterval(view)
                    : view.State == "offline" || artUnavailable ? IdleInterval : ActiveInterval;
                if (interval == 0 || wanted < interval) interval = wanted;
                if (paint) view.Card.Invalidate(new Rectangle(0, 0, D(101), view.Card.Height));
            }
            SetAnimationInterval(interval);
        }
        private void SetAnimationInterval(int interval)
        {
            if (interval == 0) { animationTimer.Stop(); return; }
            if (animationTimer.Interval != interval) animationTimer.Interval = interval;
            if (!animationTimer.Enabled) {
                lastAnimationTick = clock.Elapsed.TotalSeconds;
                animationTimer.Start();
            }
        }
        private void Animate(object sender, EventArgs e)
        {
            if (closing) return;
            UpdateClock();
            // Polls and pause changes also update the pose clock. Only a paint
            // tick consumes movement time, so polling cannot drop half a stride.
            double dt = Math.Max(0, Math.Min(.10, lastTick - lastAnimationTick));
            lastAnimationTick = lastTick;
            bool finished = false;
            for (int i = departures.Count - 1; i >= 0; i--) {
                SessionView view = departures[i];
                double elapsed = lastTick - view.DepartSince;
                if (elapsed >= view.DepartDuration) {
                    departures.RemoveAt(i);
                    RemoveCard(view);
                    finished = true;
                } else if (view.Walker != null) view.Walker.PaintDeletion(elapsed);
                else view.Card.Invalidate();
            }
            if (finished) RebuildView();
            if (walkers) {
                double delta = menu.Visible || picker.Visible ? 0 : dt;
                if (!hiddenToTray && !paused) {
                    foreach (SessionView view in shown) {
                        if (view.Departing) continue;
                        if (view.Walker != null && view.Walker.Visible && view.Walker.NeedsTick) {
                            double elapsed = view.State == "waiting" ? ElapsedFor(view) : Math.Max(0, time - view.Since);
                            view.Walker.TickPresentation(elapsed, delta, false, view.Tool.Sample(time), view.Tool.WaitingAfterTool);
                        }
                    }
                }
                ScheduleAnimation(false);
                return;
            }
            ScheduleAnimation(true);
            if (paused || departures.Count != 0 || !animationTimer.Enabled || !roam || !hasMobileSession || hasAttention || dragging || keyboardHold || picker.Visible || menu.Visible ||
                Bounds.Contains(Cursor.Position)) return;
            Rectangle work = Screen.FromRectangle(Bounds).WorkingArea;
            double nextX = roamX + horizontal * D(21) * dt, nextY = roamY + vertical * D(13) * dt;
            if (nextX < work.Left || nextX > work.Right - Width) horizontal = -horizontal;
            if (nextY < work.Top || nextY > work.Bottom - Height) vertical = -vertical;
            roamX = Math.Max(work.Left, Math.Min(nextX, work.Right - Width));
            roamY = Math.Max(work.Top, Math.Min(nextY, work.Bottom - Height));
            MoveQuietly(new Point((int)Math.Round(roamX), (int)Math.Round(roamY)));
        }
        private static string StateName(string state, string observation, string toolKind)
        {
            if (state == "working") {
                bool toolObserved = observation == "running_tool" || observation == "recent_tool";
                string tool = toolKind == "local" ? "本地工具" : toolKind == "network" ? "联网工具" :
                    toolObserved ? "工具" : "";
                return tool + (observation == "recent_tool" ? "刚完成" : "执行中");
            }
            if (state == "waiting") return "等待中";
            if (state == "attention") return "待确认";
            if (state == "stopped") return "已结束";
            return "离线 · 进度未知";
        }
        private static Color LampColor(string state)
        {
            if (state == "working") return Color.FromArgb(67, 147, 88);
            if (state == "waiting") return Color.FromArgb(231, 167, 35);
            if (state == "attention" || state == "stopped") return Color.FromArgb(207, 82, 60);
            return Color.FromArgb(132, 137, 132);
        }
        private sealed class SessionView
        {
            internal readonly WalkGaits Gaits = new WalkGaits();
            internal readonly SpritePainter.ThoughtSequence Thoughts = new SpritePainter.ThoughtSequence();
            internal readonly ToolPlayback Tool = new ToolPlayback();
            private SessionFacing facing;
            internal SessionFacing Facing { get { return facing ?? (facing = new SessionFacing(Id)); } }
            internal string Id, Title, Caption, State, Observation, ShortId, WaitTurn, ToolKind;
            internal double Since, FrozenWait, WaitVariation;
            internal int WaitBout = -1;
            internal double? WaitSince;
            // Seconds on the monotonic clock, independent of the animation pause setting.
            internal double? RetireAt, MissingUntil;
            internal bool Retired, Missing;
            internal bool Dirty, FinalPoseDrawn, PosterWhilePaused;
            internal bool Departing;
            internal int DepartSlot;
            internal double DepartSince, DepartDuration;
            internal DeletionBloom Bloom;
            internal SessionCard Card;
            internal WalkingLampForm Walker;
        }
        private sealed class SessionCard : Control
        {
            private readonly FloatingLampForm host;
            private string paintedState;
            private double paintedTime;
            private ToolFrame paintedTool;
            internal SessionView View;
            internal string EmptyTitle, EmptyHint, DrawnId;
            internal SessionCard(FloatingLampForm owner)
            {
                host = owner;
                BackColor = Paper;
                TabStop = true;
                AccessibleRole = AccessibleRole.ListItem;
                SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint |
                    ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw | ControlStyles.Selectable, true);
            }
            private Rectangle ArtBounds()
            {
                int gap = host.D(8), artWidth = Math.Min(host.D(90), Math.Max(1, Width / 3));
                return new Rectangle(gap, host.D(3), artWidth, Math.Max(1, Math.Min(host.RowHeight, Height) - host.D(6)));
            }
            internal DeletionBloom CaptureBloom(bool reduced)
            {
                if (paintedState != View.State) SamplePose();
                bool walking = View.State == "working" && View.ToolKind == null && paintedTool.Clip == null;
                Action<Graphics, Rectangle, double> pose = (g, box, step) => DrawPose(g, box, paintedTime + step, paintedTool);
                var bloom = DeletionBloom.Capture(ArtBounds().Size, View.State, View.Facing.Direction, walking,
                    reduced, (g, box) => pose(g, box, 0));
                if (walking && !reduced) bloom.SetLandingPose(pose);
                return bloom;
            }
            private void SamplePose()
            {
                paintedState = View == null ? "offline" : View.State;
                paintedTime = View == null ? 0 : host.ElapsedFor(View);
                paintedTool = View == null || (host.paused && View.PosterWhilePaused) ? new ToolFrame() : View.Tool.Sample(host.AnimationTime);
            }
            private void DrawPose(Graphics g, Rectangle art, double elapsed, ToolFrame tool)
            {
                string state = View == null ? "offline" : View.State;
                bool still = View == null || (host.paused && View.PosterWhilePaused);
                if (host.artLoading || host.artUnavailable) { DrawFallback(g, art, state, elapsed, still); return; }
                string visual = View == null ? state : SpritePainter.VisualFor(state, View.ToolKind);
                var saved = g.Save();
                try {
                    if (View != null && (state == "working" || state == "waiting"))
                        SpritePainter.ApplyFacing(g, art, View.Facing.Direction);
                    if (tool.Clip != null) SpritePainter.DrawToolFrame(g, art, tool, elapsed, View.WaitVariation, View.Thoughts);
                    else {
                        if (visual == "working" && View != null) visual = View.Gaits.Current;
                        SpritePainter.DrawSession(g, art, visual, elapsed, still, 0, View == null ? 0 : View.WaitVariation,
                                                  View == null ? null : View.Thoughts);
                    }
                }
                catch (Exception) { DrawFallback(g, art, state, elapsed, still); }
                finally { g.Restore(saved); }
                if (View != null && SpritePainter.IsFinalPose(state, elapsed)) View.FinalPoseDrawn = true;
            }
            protected override void OnPaint(PaintEventArgs e)
            {
                base.OnPaint(e);
                int gap = host.D(8);
                Rectangle art = ArtBounds();
                string state = View == null ? "offline" : View.State;
                DeletionBloom bloom = View == null ? null : View.Bloom;
                double elapsed = bloom == null ? 0 : host.clock.Elapsed.TotalSeconds - View.DepartSince;
                if (e.ClipRectangle.IntersectsWith(art)) {
                    if (bloom != null) bloom.Draw(e.Graphics, art, elapsed);
                    else { SamplePose(); DrawPose(e.Graphics, art, paintedTime, paintedTool); }
                }
                int x = art.Right + gap, width = Width - x - gap;
                if (width > 0 && e.ClipRectangle.Right > x)
                {
                    int titleHeight = host.D(24);
                    int top = Math.Max(gap, (Height - titleHeight - host.D(40)) / 2);
                    string caption = View == null ? EmptyTitle : View.Caption;
                    Rectangle titleBox = new Rectangle(x, top, width, titleHeight);
                    TextRenderer.DrawText(e.Graphics, caption ?? "", host.cardFont, titleBox, Ink,
                        TextFormatFlags.NoPrefix | TextFormatFlags.SingleLine | TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis);
                    int y = top + titleHeight, dot = host.D(8);
                    if (View == null) {
                        TextRenderer.DrawText(e.Graphics, EmptyHint ?? "", host.statusFont,
                            new Rectangle(x, y, width, host.D(34)), Muted,
                            TextFormatFlags.NoPrefix | TextFormatFlags.WordBreak | TextFormatFlags.EndEllipsis);
                    } else {
                        using (Brush brush = new SolidBrush(LampColor(state)))
                            e.Graphics.FillEllipse(brush, x + host.D(2), y + host.D(6), dot, dot);
                        TextRenderer.DrawText(e.Graphics, StateName(state, View.Observation, View.ToolKind), host.statusFont,
                            new Rectangle(x + dot + host.D(5), y, Math.Max(1, width - dot - host.D(5)), host.D(22)), Ink,
                            TextFormatFlags.NoPrefix | TextFormatFlags.SingleLine | TextFormatFlags.EndEllipsis);
                        TextRenderer.DrawText(e.Graphics, "ID  " + (View.ShortId ?? ""), host.fineFont,
                            new Rectangle(x, y + host.D(22), width, host.D(18)), Muted,
                            TextFormatFlags.NoPrefix | TextFormatFlags.SingleLine | TextFormatFlags.EndEllipsis);
                    }
                }
                if (bloom != null && width > 0) {
                    int alpha = (int)Math.Round(255 * (1 - bloom.TitleOpacity(elapsed)));
                    using (Brush fade = new SolidBrush(Color.FromArgb(alpha, Paper)))
                        e.Graphics.FillRectangle(fade, x, 0, Width - x, Height);
                }
                using (Pen pen = new Pen(Trim)) e.Graphics.DrawLine(pen, 0, Height - 1, Width, Height - 1);
                if (Focused && ShowFocusCues) ControlPaint.DrawFocusRectangle(e.Graphics, Rectangle.Inflate(ClientRectangle, -2, -2));
            }
            private static void DrawFallback(Graphics g, Rectangle box, string state, double elapsed, bool still)
            {
                int d = Math.Max(4, Math.Min(box.Width / 3, box.Height / 5)), pad = Math.Max(2, d / 5);
                int w = d + 2 * pad, h = d * 3 + 4 * pad, x = box.Left + (box.Width - w) / 2, y = box.Top + (box.Height - h) / 2;
                using (Brush body = new SolidBrush(Ink)) g.FillRectangle(body, x, y, w, h);
                for (int i = 0; i < 3; i++) {
                    bool lit = i == 0 && (state == "stopped" || state == "attention" && (still || elapsed % 1 < .5)) ||
                        i == 1 && state == "waiting" || i == 2 && state == "working";
                    Color color = lit ? LampColor(state) : Color.FromArgb(78, 82, 83);
                    using (Brush brush = new SolidBrush(color)) g.FillEllipse(brush, x + pad, y + pad + i * (d + pad), d, d);
                }
            }
        }

        private void LoadSettings()
        {
            try {
                FileInfo info = new FileInfo(settingsFile);
                if (!info.Exists || info.Length > 2 * 1024 * 1024) return;
                foreach (string line in File.ReadAllLines(settingsFile, Encoding.UTF8)) {
                    if (line.StartsWith("position=", StringComparison.Ordinal)) {
                        string[] parts = line.Substring(9).Split(',');
                        int x, y;
                        if (parts.Length == 2 && Int32.TryParse(parts[0], NumberStyles.Integer, CultureInfo.InvariantCulture, out x)
                            && Int32.TryParse(parts[1], NumberStyles.Integer, CultureInfo.InvariantCulture, out y))
                            anchor = new Point(x, y);
                    }
                    else if (line == "paused=1" || line == "paused=0") paused = line.EndsWith("1", StringComparison.Ordinal);
                    else if (line == "roam=1" || line == "roam=0") roam = line.EndsWith("1", StringComparison.Ordinal);
                    else if (line == "walkers=1" || line == "walkers=0") walkers = line.EndsWith("1", StringComparison.Ordinal);
                    else if (line == "lockwidget=1" || line == "lockwidget=0") lockWidget = line.EndsWith("1", StringComparison.Ordinal);
                    else if (line.StartsWith("hidden=", StringComparison.Ordinal)) {
                        try { hidden.Add(Encoding.UTF8.GetString(Convert.FromBase64String(line.Substring(7)))); }
                        catch (FormatException) { }
                    }
                }
            }
            catch (IOException) { } catch (UnauthorizedAccessException) { }
        }
        private void SaveSettings()
        {
            string temp = settingsFile + "." + Guid.NewGuid().ToString("N") + ".tmp";
            try {
                Directory.CreateDirectory(Path.GetDirectoryName(settingsFile));
                List<string> lines = new List<string>();
                if (anchor.HasValue) lines.Add(String.Format(CultureInfo.InvariantCulture, "position={0},{1}", anchor.Value.X, anchor.Value.Y));
                lines.Add(paused ? "paused=1" : "paused=0"); lines.Add(roam ? "roam=1" : "roam=0");
                lines.Add(walkers ? "walkers=1" : "walkers=0");
                if (lockWidget) lines.Add("lockwidget=1");
                foreach (string id in hidden) lines.Add("hidden=" + Convert.ToBase64String(Encoding.UTF8.GetBytes(id)));
                File.WriteAllLines(temp, lines.ToArray(), new UTF8Encoding(false));
                if (File.Exists(settingsFile)) File.Replace(temp, settingsFile, null); else File.Move(temp, settingsFile);
            }
            catch (IOException) { } catch (UnauthorizedAccessException) { }
            finally { try { if (File.Exists(temp)) File.Delete(temp); } catch (IOException) { } catch (UnauthorizedAccessException) { } }
        }
        protected override void OnFormClosing(FormClosingEventArgs e)
        {
            base.OnFormClosing(e);
            if (e.Cancel) return;
            lockStatus.Publish(lockWidget, false, new LockWidgetStatus.Counts());
            closing = true; pollTimer.Stop(); animationTimer.Stop(); tray.Visible = false;
        }
        protected override void Dispose(bool disposing)
        {
            if (disposing && !IsDisposed) {
                closing = true; pollTimer.Dispose(); animationTimer.Dispose(); feed.Dispose(); tray.Visible = false;
                foreach (SessionView view in known.Values) ReleaseWalker(view);
                ClearDepartures();
                tray.Dispose(); picker.Dispose(); menu.Dispose(); tips.Dispose();
            }
            base.Dispose(disposing);
            if (disposing) {
                if (ownedIcon != null) { ownedIcon.Dispose(); ownedIcon = null; }
                titleFont.Dispose(); cardFont.Dispose(); statusFont.Dispose(); fineFont.Dispose();
            }
        }
    }
}

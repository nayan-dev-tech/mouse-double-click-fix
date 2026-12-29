using System;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;
using Microsoft.Win32;

namespace MouseDebouncerApp
{
    /// <summary>
    /// Lock-free, monotonic-clock state machine for left mouse button debouncing.
    /// Safe to run inside a WH_MOUSE_LL callback (no allocations, no I/O).
    /// </summary>
    public sealed class DebounceEngine
    {
        private readonly long _ticksPerSecond;
        private readonly Func<long> _clock;

        private bool _enabled;
        private int _debounceMs;
        private bool _hasAllowedEvent;
        private bool _hasAllowedUp;
        private bool _isDown;
        private bool _suppressingDown;
        private long _lastAllowedDownTicks;
        private long _lastAllowedUpTicks;
        private long _blockedCount;

        public DebounceEngine(int debounceMs, bool enabled, Func<long> clock, long ticksPerSecond)
        {
            if (ticksPerSecond <= 0)
            {
                throw new ArgumentOutOfRangeException("ticksPerSecond");
            }
            _ticksPerSecond = ticksPerSecond;
            _clock = clock;
            _debounceMs = ClampMs(debounceMs);
            _enabled = enabled;
        }

        public bool Enabled
        {
            get { return _enabled; }
            set
            {
                _enabled = value;
                if (!value)
                {
                    _suppressingDown = false;
                }
            }
        }

        public int DebounceMs
        {
            get { return _debounceMs; }
            set { _debounceMs = ClampMs(value); }
        }

        public long BlockedCount
        {
            get { return Interlocked.Read(ref _blockedCount); }
        }

        public void ResetCounter()
        {
            Interlocked.Exchange(ref _blockedCount, 0);
        }

        public static int ClampMs(int ms)
        {
            if (ms < 10) return 10;
            if (ms > 5000) return 5000;
            return ms;
        }

        /// <summary>
        /// Returns true if the event should be suppressed (blocked), false to pass through.
        /// </summary>
        public bool ShouldBlock(bool isDownEvent)
        {
            long now = _clock();

            if (!_enabled)
            {
                if (isDownEvent)
                {
                    _isDown = true;
                    _suppressingDown = false;
                    _lastAllowedDownTicks = now;
                    _hasAllowedEvent = true;
                }
                else
                {
                    _isDown = false;
                    _suppressingDown = false;
                    _lastAllowedUpTicks = now;
                    _hasAllowedUp = true;
                    _hasAllowedEvent = true;
                }
                return false;
            }

            if (isDownEvent)
            {
                if (_hasAllowedEvent)
                {
                    double sinceDownMs = ((double)(now - _lastAllowedDownTicks) * 1000.0) / _ticksPerSecond;
                    double sinceUpMs = _hasAllowedUp
                        ? ((double)(now - _lastAllowedUpTicks) * 1000.0) / _ticksPerSecond
                        : double.MaxValue;

                    if (sinceDownMs >= 0.0 && (sinceDownMs < _debounceMs || (sinceUpMs >= 0.0 && sinceUpMs < _debounceMs)))
                    {
                        if (!_isDown)
                        {
                            _suppressingDown = true;
                        }
                        Interlocked.Increment(ref _blockedCount);
                        return true;
                    }
                }

                _isDown = true;
                _suppressingDown = false;
                _lastAllowedDownTicks = now;
                _hasAllowedEvent = true;
                return false;
            }
            else
            {
                if (_suppressingDown)
                {
                    _suppressingDown = false;
                    return true;
                }

                _isDown = false;
                _lastAllowedUpTicks = now;
                _hasAllowedUp = true;
                _hasAllowedEvent = true;
                return false;
            }
        }
    }

    internal static class AppConfig
    {
        private static readonly string ConfigPath = Path.Combine(
            AppDomain.CurrentDomain.BaseDirectory,
            "config.txt"
        );

        public static int LoadDebounceMs(int defaultMs)
        {
            try
            {
                if (!File.Exists(ConfigPath)) return defaultMs;
                string[] lines = File.ReadAllLines(ConfigPath);
                for (int i = 0; i < lines.Length; i++)
                {
                    string line = lines[i].Trim();
                    if (line.StartsWith("debounce_ms=", StringComparison.OrdinalIgnoreCase))
                    {
                        int parsed;
                        if (int.TryParse(line.Substring("debounce_ms=".Length).Trim(), out parsed))
                        {
                            return DebounceEngine.ClampMs(parsed);
                        }
                    }
                }
            }
            catch
            {
                // Fall back to default if config cannot be read.
            }
            return defaultMs;
        }

        public static bool LoadEnabled(bool defaultEnabled)
        {
            try
            {
                if (!File.Exists(ConfigPath)) return defaultEnabled;
                string[] lines = File.ReadAllLines(ConfigPath);
                for (int i = 0; i < lines.Length; i++)
                {
                    string line = lines[i].Trim();
                    if (line.StartsWith("enabled=", StringComparison.OrdinalIgnoreCase))
                    {
                        bool parsed;
                        if (bool.TryParse(line.Substring("enabled=".Length).Trim(), out parsed))
                        {
                            return parsed;
                        }
                    }
                }
            }
            catch
            {
                // Fall back to default if config cannot be read.
            }
            return defaultEnabled;
        }

        public static void Save(int debounceMs, bool enabled)
        {
            try
            {
                string content = string.Format(
                    "debounce_ms={0}{2}enabled={1}{2}",
                    DebounceEngine.ClampMs(debounceMs),
                    enabled ? "true" : "false",
                    Environment.NewLine
                );
                File.WriteAllText(ConfigPath, content);
            }
            catch
            {
                // Ignore save failures (e.g. read-only directory).
            }
        }
    }

    internal static class StartupManager
    {
        private const string RunKeyPath = @"Software\Microsoft\Windows\CurrentVersion\Run";
        private const string ValueName = "MouseDebouncer";

        public static bool IsEnabled()
        {
            try
            {
                using (RegistryKey key = Registry.CurrentUser.OpenSubKey(RunKeyPath, false))
                {
                    if (key == null) return false;
                    object val = key.GetValue(ValueName);
                    return val != null && val.ToString().IndexOf(Application.ExecutablePath, StringComparison.OrdinalIgnoreCase) >= 0;
                }
            }
            catch
            {
                return false;
            }
        }

        public static void SetEnabled(bool enable)
        {
            try
            {
                using (RegistryKey key = Registry.CurrentUser.OpenSubKey(RunKeyPath, true))
                {
                    if (key == null) return;
                    if (enable)
                    {
                        key.SetValue(ValueName, "\"" + Application.ExecutablePath + "\"");
                    }
                    else
                    {
                        key.DeleteValue(ValueName, false);
                    }
                }
            }
            catch
            {
                // Ignore registry errors.
            }
        }
    }

    internal static class NativeMethods
    {
        public const int WH_MOUSE_LL = 14;
        public const int WM_LBUTTONDOWN = 0x0201;
        public const int WM_LBUTTONUP = 0x0202;
        public const uint LLMHF_INJECTED = 0x00000001;

        public delegate IntPtr LowLevelMouseProc(int nCode, IntPtr wParam, IntPtr lParam);

        [StructLayout(LayoutKind.Sequential)]
        public struct POINT
        {
            public int x;
            public int y;
        }

        [StructLayout(LayoutKind.Sequential)]
        public struct MSLLHOOKSTRUCT
        {
            public POINT pt;
            public uint mouseData;
            public uint flags;
            public uint time;
            public IntPtr dwExtraInfo;
        }

        [DllImport("user32.dll", CharSet = CharSet.Auto, SetLastError = true)]
        public static extern IntPtr SetWindowsHookEx(int idHook, LowLevelMouseProc lpfn, IntPtr hMod, uint dwThreadId);

        [DllImport("user32.dll", CharSet = CharSet.Auto, SetLastError = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        public static extern bool UnhookWindowsHookEx(IntPtr hhk);

        [DllImport("user32.dll", CharSet = CharSet.Auto, SetLastError = true)]
        public static extern IntPtr CallNextHookEx(IntPtr hhk, int nCode, IntPtr wParam, IntPtr lParam);

        [DllImport("kernel32.dll", CharSet = CharSet.Auto, SetLastError = true)]
        public static extern IntPtr GetModuleHandle(string lpModuleName);

        [DllImport("user32.dll", SetLastError = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        public static extern bool DestroyIcon(IntPtr hIcon);
    }

    internal sealed class DebouncerContext : ApplicationContext
    {
        private static readonly int[] PresetsMs = new int[] { 80, 120, 150, 200, 300, 500, 750 };

        private readonly DebounceEngine _engine;
        private readonly bool _debounceInjected;
        private readonly bool _showTray;
        private readonly NativeMethods.LowLevelMouseProc _hookCallback;
        private IntPtr _hookId = IntPtr.Zero;

        private NotifyIcon _trayIcon;
        private Icon _iconOn;
        private Icon _iconOff;
        private ToolStripMenuItem _statusItem;
        private ToolStripMenuItem _enabledItem;
        private ToolStripMenuItem _startupItem;
        private ToolStripMenuItem[] _presetItems;
        private System.Windows.Forms.Timer _uiTimer;

        private long _lastDisplayedBlocked = -1;
        private int _lastDisplayedMs = -1;
        private bool _lastDisplayedEnabled;

        public DebouncerContext(DebounceEngine engine, bool debounceInjected, bool showTray)
        {
            _engine = engine;
            _debounceInjected = debounceInjected;
            _showTray = showTray;
            _hookCallback = HookProc;

            InstallHook();

            if (_showTray)
            {
                BuildTray();
            }
        }

        public bool IsHookInstalled
        {
            get { return _hookId != IntPtr.Zero; }
        }

        private void InstallHook()
        {
            using (Process curProcess = Process.GetCurrentProcess())
            using (ProcessModule curModule = curProcess.MainModule)
            {
                IntPtr hMod = NativeMethods.GetModuleHandle(curModule.ModuleName);
                _hookId = NativeMethods.SetWindowsHookEx(NativeMethods.WH_MOUSE_LL, _hookCallback, hMod, 0);
            }

            if (_hookId == IntPtr.Zero)
            {
                int err = Marshal.GetLastWin32Error();
                throw new InvalidOperationException("Failed to install WH_MOUSE_LL hook. Win32 error: " + err);
            }
        }

        private IntPtr HookProc(int nCode, IntPtr wParam, IntPtr lParam)
        {
            if (nCode >= 0)
            {
                int msg = wParam.ToInt32();
                if (msg == NativeMethods.WM_LBUTTONDOWN || msg == NativeMethods.WM_LBUTTONUP)
                {
                    if (!_debounceInjected)
                    {
                        uint flags = (uint)Marshal.ReadInt32(lParam, 12);
                        if ((flags & NativeMethods.LLMHF_INJECTED) != 0)
                        {
                            return NativeMethods.CallNextHookEx(_hookId, nCode, wParam, lParam);
                        }
                    }

                    bool isDown = (msg == NativeMethods.WM_LBUTTONDOWN);
                    if (_engine.ShouldBlock(isDown))
                    {
                        return (IntPtr)1;
                    }
                }
            }
            return NativeMethods.CallNextHookEx(_hookId, nCode, wParam, lParam);
        }

        private void BuildTray()
        {
            _iconOn = CreateCircleIcon(Color.FromArgb(34, 197, 94), Color.White);
            _iconOff = CreateCircleIcon(Color.FromArgb(148, 163, 184), Color.White);

            ContextMenuStrip menu = new ContextMenuStrip();

            _statusItem = new ToolStripMenuItem("Blocked: 0");
            _statusItem.Enabled = false;
            menu.Items.Add(_statusItem);

            menu.Items.Add(new ToolStripSeparator());

            _enabledItem = new ToolStripMenuItem("Enabled");
            _enabledItem.Checked = _engine.Enabled;
            _enabledItem.Click += OnToggleEnabled;
            menu.Items.Add(_enabledItem);

            ToolStripMenuItem debounceMenu = new ToolStripMenuItem("Debounce Time");
            _presetItems = new ToolStripMenuItem[PresetsMs.Length];
            for (int i = 0; i < PresetsMs.Length; i++)
            {
                int ms = PresetsMs[i];
                string label = (ms == 500) ? "500 ms (0.5 s)" : string.Format("{0} ms", ms);
                ToolStripMenuItem item = new ToolStripMenuItem(label);
                item.Tag = ms;
                item.Click += OnSelectPreset;
                _presetItems[i] = item;
                debounceMenu.DropDownItems.Add(item);
            }
            menu.Items.Add(debounceMenu);

            ToolStripMenuItem resetItem = new ToolStripMenuItem("Reset Counter");
            resetItem.Click += OnResetCounter;
            menu.Items.Add(resetItem);

            menu.Items.Add(new ToolStripSeparator());

            _startupItem = new ToolStripMenuItem("Start with Windows");
            _startupItem.Checked = StartupManager.IsEnabled();
            _startupItem.Click += OnToggleStartup;
            menu.Items.Add(_startupItem);

            menu.Items.Add(new ToolStripSeparator());

            ToolStripMenuItem exitItem = new ToolStripMenuItem("Exit");
            exitItem.Click += OnExit;
            menu.Items.Add(exitItem);

            _trayIcon = new NotifyIcon();
            _trayIcon.ContextMenuStrip = menu;
            _trayIcon.DoubleClick += OnToggleEnabled;
            _trayIcon.Visible = true;

            _uiTimer = new System.Windows.Forms.Timer();
            _uiTimer.Interval = 500;
            _uiTimer.Tick += delegate { RefreshUi(false); };
            _uiTimer.Start();

            RefreshUi(true);
        }

        private static Icon CreateCircleIcon(Color fill, Color letterColor)
        {
            using (Bitmap bmp = new Bitmap(32, 32))
            using (Graphics g = Graphics.FromImage(bmp))
            {
                g.SmoothingMode = SmoothingMode.AntiAlias;
                g.Clear(Color.Transparent);

                using (SolidBrush bg = new SolidBrush(fill))
                {
                    g.FillEllipse(bg, 1, 1, 30, 30);
                }

                // Stylized minimalist mouse outline inside circle
                using (Pen pen = new Pen(letterColor, 2.5f))
                {
                    g.DrawEllipse(pen, 9, 6, 14, 20);
                    g.DrawLine(pen, 16, 6, 16, 15);
                    g.DrawLine(pen, 9, 15, 23, 15);
                }

                IntPtr hIcon = bmp.GetHicon();
                try
                {
                    using (Icon temp = Icon.FromHandle(hIcon))
                    {
                        return (Icon)temp.Clone();
                    }
                }
                finally
                {
                    NativeMethods.DestroyIcon(hIcon);
                }
            }
        }

        private void RefreshUi(bool force)
        {
            if (_trayIcon == null) return;

            long blocked = _engine.BlockedCount;
            int ms = _engine.DebounceMs;
            bool enabled = _engine.Enabled;

            if (!force &&
                blocked == _lastDisplayedBlocked &&
                ms == _lastDisplayedMs &&
                enabled == _lastDisplayedEnabled)
            {
                return;
            }

            _lastDisplayedBlocked = blocked;
            _lastDisplayedMs = ms;
            _lastDisplayedEnabled = enabled;

            _trayIcon.Icon = enabled ? _iconOn : _iconOff;
            _enabledItem.Checked = enabled;
            _statusItem.Text = string.Format("Blocked double-clicks: {0}", blocked);

            for (int i = 0; i < _presetItems.Length; i++)
            {
                int preset = (int)_presetItems[i].Tag;
                _presetItems[i].Checked = (preset == ms);
            }

            string tip = enabled
                ? string.Format("Mouse Debouncer ON ({0}ms) | Blocked: {1}", ms, blocked)
                : string.Format("Mouse Debouncer PAUSED | Blocked: {0}", blocked);

            if (tip.Length > 63)
            {
                tip = tip.Substring(0, 63);
            }
            _trayIcon.Text = tip;
        }

        private void OnToggleEnabled(object sender, EventArgs e)
        {
            _engine.Enabled = !_engine.Enabled;
            AppConfig.Save(_engine.DebounceMs, _engine.Enabled);
            RefreshUi(true);
        }

        private void OnSelectPreset(object sender, EventArgs e)
        {
            ToolStripMenuItem item = sender as ToolStripMenuItem;
            if (item == null || !(item.Tag is int)) return;

            _engine.DebounceMs = (int)item.Tag;
            AppConfig.Save(_engine.DebounceMs, _engine.Enabled);
            RefreshUi(true);
        }

        private void OnResetCounter(object sender, EventArgs e)
        {
            _engine.ResetCounter();
            RefreshUi(true);
        }

        private void OnToggleStartup(object sender, EventArgs e)
        {
            bool next = !StartupManager.IsEnabled();
            StartupManager.SetEnabled(next);
            _startupItem.Checked = StartupManager.IsEnabled();
        }

        private void OnExit(object sender, EventArgs e)
        {
            ExitThread();
        }

        protected override void ExitThreadCore()
        {
            if (_uiTimer != null)
            {
                _uiTimer.Stop();
                _uiTimer.Dispose();
                _uiTimer = null;
            }

            if (_hookId != IntPtr.Zero)
            {
                NativeMethods.UnhookWindowsHookEx(_hookId);
                _hookId = IntPtr.Zero;
            }

            if (_trayIcon != null)
            {
                _trayIcon.Visible = false;
                _trayIcon.Dispose();
                _trayIcon = null;
            }

            if (_iconOn != null)
            {
                _iconOn.Dispose();
                _iconOn = null;
            }

            if (_iconOff != null)
            {
                _iconOff.Dispose();
                _iconOff = null;
            }

            base.ExitThreadCore();
        }
    }

    internal static class Program
    {
        private const string MutexName = @"Local\MouseDebouncer_SingleInstance_v1";
        private const int DefaultDebounceMs = 500;

        [STAThread]
        private static int Main(string[] args)
        {
            bool selfTest = false;
            bool debounceInjected = false;
            bool showTray = true;
            bool useMutex = true;
            int? overrideMs = null;

            for (int i = 0; i < args.Length; i++)
            {
                string arg = args[i];
                if (string.Equals(arg, "--self-test", StringComparison.OrdinalIgnoreCase))
                {
                    selfTest = true;
                }
                else if (string.Equals(arg, "--debounce-injected", StringComparison.OrdinalIgnoreCase))
                {
                    debounceInjected = true;
                }
                else if (string.Equals(arg, "--no-tray", StringComparison.OrdinalIgnoreCase))
                {
                    showTray = false;
                }
                else if (string.Equals(arg, "--no-mutex", StringComparison.OrdinalIgnoreCase))
                {
                    useMutex = false;
                }
                else if (string.Equals(arg, "--ms", StringComparison.OrdinalIgnoreCase) && i + 1 < args.Length)
                {
                    int parsed;
                    if (int.TryParse(args[i + 1], out parsed))
                    {
                        overrideMs = DebounceEngine.ClampMs(parsed);
                        i++;
                    }
                }
            }

            if (selfTest)
            {
                return RunSelfTests();
            }

            Mutex singleInstance = null;
            if (useMutex)
            {
                bool createdNew;
                singleInstance = new Mutex(true, MutexName, out createdNew);
                if (!createdNew)
                {
                    singleInstance.Dispose();
                    return 0;
                }
            }

            try
            {
                Application.EnableVisualStyles();
                Application.SetCompatibleTextRenderingDefault(false);

                int debounceMs = overrideMs.HasValue
                    ? overrideMs.Value
                    : AppConfig.LoadDebounceMs(DefaultDebounceMs);
                bool enabled = AppConfig.LoadEnabled(true);

                // Persist defaults on first launch so config.txt is immediately editable.
                if (!overrideMs.HasValue && !File.Exists(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "config.txt")))
                {
                    AppConfig.Save(debounceMs, enabled);
                }

                DebounceEngine engine = new DebounceEngine(
                    debounceMs,
                    enabled,
                    Stopwatch.GetTimestamp,
                    Stopwatch.Frequency
                );

                using (DebouncerContext context = new DebouncerContext(engine, debounceInjected, showTray))
                {
                    Application.Run(context);
                }
                return 0;
            }
            catch (Exception ex)
            {
                if (showTray)
                {
                    MessageBox.Show(ex.Message, "Mouse Debouncer Error", MessageBoxButtons.OK, MessageBoxIcon.Error);
                }
                return 1;
            }
            finally
            {
                if (singleInstance != null)
                {
                    singleInstance.ReleaseMutex();
                    singleInstance.Dispose();
                }
            }
        }

        private static void AssertEqual(bool expected, bool actual, string label)
        {
            if (expected != actual)
            {
                throw new Exception(string.Format("FAIL [{0}]: expected {1}, got {2}", label, expected, actual));
            }
        }

        private static void AssertEqualLong(long expected, long actual, string label)
        {
            if (expected != actual)
            {
                throw new Exception(string.Format("FAIL [{0}]: expected {1}, got {2}", label, expected, actual));
            }
        }

        private static int RunSelfTests()
        {
            long fakeMs = 0;
            DebounceEngine engine = new DebounceEngine(500, true, delegate { return fakeMs; }, 1000);

            // 1. Normal click at t=0..80
            fakeMs = 0; AssertEqual(false, engine.ShouldBlock(true), "click1 down");
            fakeMs = 80; AssertEqual(false, engine.ShouldBlock(false), "click1 up");

            // 2. Bounce click at t=115..140 (< 500ms) -> BOTH down and matching up blocked
            fakeMs = 115; AssertEqual(true, engine.ShouldBlock(true), "bounce1 down");
            fakeMs = 140; AssertEqual(true, engine.ShouldBlock(false), "bounce1 up");
            AssertEqualLong(1, engine.BlockedCount, "bounce1 count");

            // 3. Second bounce at t=450..490 (< 500ms) -> blocked, timer does NOT extend past t=580
            fakeMs = 450; AssertEqual(true, engine.ShouldBlock(true), "bounce2 down");
            fakeMs = 490; AssertEqual(true, engine.ShouldBlock(false), "bounce2 up");
            AssertEqualLong(2, engine.BlockedCount, "bounce2 count");

            // 4. Legitimate click at t=585..650 (>= 500ms since last allowed down=0 AND up=80)
            fakeMs = 585; AssertEqual(false, engine.ShouldBlock(true), "click2 down");
            fakeMs = 650; AssertEqual(false, engine.ShouldBlock(false), "click2 up");

            // 5. Long hold (drag) from t=2000..3500 followed by release bounce at t=3520..3540
            fakeMs = 2000; AssertEqual(false, engine.ShouldBlock(true), "drag down");
            fakeMs = 3500; AssertEqual(false, engine.ShouldBlock(false), "drag up");
            fakeMs = 3520; AssertEqual(true, engine.ShouldBlock(true), "post-drag bounce down");
            fakeMs = 3540; AssertEqual(true, engine.ShouldBlock(false), "post-drag bounce up");
            AssertEqualLong(3, engine.BlockedCount, "post-drag bounce count");

            // 6. Click after post-drag cooldown at t=4005..4050 (>= 500ms since drag up=3500)
            fakeMs = 4005; AssertEqual(false, engine.ShouldBlock(true), "post-drag valid down");
            fakeMs = 4050; AssertEqual(false, engine.ShouldBlock(false), "post-drag valid up");

            // 7. Stray duplicate DOWN while button is already down must NOT swallow real UP
            fakeMs = 5000; AssertEqual(false, engine.ShouldBlock(true), "stray test down1");
            fakeMs = 5020; AssertEqual(true, engine.ShouldBlock(true), "stray test dup down");
            fakeMs = 5100; AssertEqual(false, engine.ShouldBlock(false), "stray test real up");

            // 8. Disabled mode passes fast clicks through
            engine.Enabled = false;
            fakeMs = 5110; AssertEqual(false, engine.ShouldBlock(true), "disabled down");
            fakeMs = 5130; AssertEqual(false, engine.ShouldBlock(false), "disabled up");

            // 9. Re-enabling respects debounce window
            engine.Enabled = true;
            fakeMs = 5150; AssertEqual(true, engine.ShouldBlock(true), "reenabled bounce down");
            fakeMs = 5170; AssertEqual(true, engine.ShouldBlock(false), "reenabled bounce up");

            Console.WriteLine("ALL 9 SELF-TESTS PASSED");
            return 0;
        }
    }
}

using System;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows;
using System.Windows.Interop;

namespace Pulse;

/// <summary>What WPF has no name for: windows that never take the focus, placed in real pixels.</summary>
internal static class Native
{
    [StructLayout(LayoutKind.Sequential)]
    public struct Point
    {
        public int X;
        public int Y;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Edges
    {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Move
    {
        public IntPtr Window;
        public IntPtr After;
        public int X;
        public int Y;
        public int Width;
        public int Height;
        public uint Flags;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct BarQuestion
    {
        public int Size;
        public IntPtr Window;
        public uint Message;
        public uint Edge;
        public Edges Screen;
        public IntPtr More;
    }

    private const uint WhichHidingBar = 0xB;
    private const int Style = -16;
    private const long Caption = 0xC00000;
    private const int ExtendedStyle = -20;
    private const long AppWindow = 0x40000;
    private const int PositionChanging = 0x46;
    private const int SmallIcon = 49;
    private const long ToolWindow = 0x80;
    private const long NoActivate = 0x08000000;
    private const int MouseActivate = 0x21;
    private const uint KeepSize = 0x1;
    private const uint KeepPlace = 0x2;
    private const uint DoNotActivate = 0x10;
    private static readonly IntPtr AboveAll = new(-1);
    private static readonly IntPtr First = IntPtr.Zero;

    [DllImport("user32.dll", EntryPoint = "GetWindowLongPtrW")]
    private static extern IntPtr GetWindowLongPtr(IntPtr window, int index);

    [DllImport("user32.dll", EntryPoint = "SetWindowLongPtrW")]
    private static extern IntPtr SetWindowLongPtr(IntPtr window, int index, IntPtr value);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);

    // Windows 10 2004 and later know 0x11.
    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SetWindowDisplayAffinity(IntPtr window, uint affinity);

    /// <summary>Whether any mouse button is down, over whatever program.</summary>
    public static bool MouseButtonDown()
    {
        // Left, right, middle and the two at the side.
        foreach (var button in new[] { 0x01, 0x02, 0x04, 0x05, 0x06 })
        {
            // The top bit says that it is down now.
            if (GetAsyncKeyState(button) < 0)
            {
                return true;
            }
        }
        return false;
    }

    [DllImport("user32.dll")]
    private static extern short GetAsyncKeyState(int key);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GetCursorPos(out Point point);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SetForegroundWindow(IntPtr window);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool AllowSetForegroundWindow(int program);

    [DllImport("user32.dll")]
    private static extern IntPtr MonitorFromPoint(Point point, uint otherwise);

    [DllImport("shcore.dll")]
    private static extern int GetDpiForMonitor(IntPtr monitor, int kind, out uint x, out uint y);

    [DllImport("user32.dll")]
    private static extern IntPtr MonitorFromWindow(IntPtr window, uint otherwise);

    [DllImport("user32.dll")]
    private static extern IntPtr GetForegroundWindow();

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GetWindowRect(IntPtr window, out Edges edges);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool IsZoomed(IntPtr window);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetClassNameW(IntPtr window, StringBuilder name, int room);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr FindWindowW(string name, string? title);

    [DllImport("user32.dll")]
    private static extern uint GetDpiForWindow(IntPtr window);

    [DllImport("user32.dll")]
    private static extern int GetSystemMetricsForDpi(int index, uint dpi);

    [DllImport("shell32.dll")]
    private static extern int SHQueryUserNotificationState(out int state);

    [DllImport("shell32.dll")]
    private static extern IntPtr SHAppBarMessage(uint message, ref BarQuestion question);

    private static readonly System.Collections.Generic.Dictionary<System.Drawing.Rectangle, (long At, string? Edge, bool Out)> Bars = new();

    /// <summary>
    /// The edge of a screen where a taskbar hides itself, and whether it is out just now. Asked at every step
    /// of a drag, so an answer lasts half a second.
    /// </summary>
    public static (string? Edge, bool Out) HiddenBar(System.Drawing.Rectangle screen)
    {
        if (Bars.TryGetValue(screen, out var known) && Environment.TickCount64 - known.At < 500)
        {
            return (known.Edge, known.Out);
        }
        (string? Edge, bool Out) found = (null, false);
        var edges = new[] { "left", "top", "right", "bottom" };
        for (var edge = 0; edge < edges.Length && found.Edge is null; edge++)
        {
            var question = new BarQuestion
            {
                Size = Marshal.SizeOf<BarQuestion>(),
                Edge = (uint)edge,
                Screen = new Edges { Left = screen.Left, Top = screen.Top, Right = screen.Right, Bottom = screen.Bottom },
            };
            var bar = SHAppBarMessage(WhichHidingBar, ref question);
            if (bar != IntPtr.Zero)
            {
                // Hidden, it leaves a strip of two pixels.
                var seen = GetWindowRect(bar, out var place)
                    ? Math.Min(
                        Math.Min(place.Right, screen.Right) - Math.Max(place.Left, screen.Left),
                        Math.Min(place.Bottom, screen.Bottom) - Math.Max(place.Top, screen.Top))
                    : 0;
                found = (edges[edge], seen > 8);
            }
        }
        Bars[screen] = (Environment.TickCount64, found.Edge, found.Out);
        return found;
    }

    /// <summary>Clicks land in the window without taking the focus from the user's work, and it is not in Alt+Tab.</summary>
    public static void NeverActivate(Window window)
    {
        var handle = new WindowInteropHelper(window).EnsureHandle();
        var style = GetWindowLongPtr(handle, ExtendedStyle).ToInt64();
        SetWindowLongPtr(handle, ExtendedStyle, new IntPtr((style | ToolWindow | NoActivate) & ~AppWindow));
        HwndSource.FromHwnd(handle)?.AddHook(Refuse);
    }

    private static IntPtr Refuse(IntPtr window, int message, IntPtr first, IntPtr second, ref bool handled)
    {
        if (message == PositionChanging)
        {
            // WPF leaves this out when it moves a window for a new scale (dotnet/wpf#7561).
            var move = Marshal.PtrToStructure<Move>(second);
            move.Flags |= DoNotActivate;
            Marshal.StructureToPtr(move, second, false);
        }
        if (message != MouseActivate)
        {
            return IntPtr.Zero;
        }
        handled = true;
        return new IntPtr(3);
    }

    private const int PowerBroadcast = 0x0218;
    private const int PowerSettingChange = 0x8013;
    /// <summary>GUID_CONSOLE_DISPLAY_STATE: 0 off, 1 on, 2 dimmed.</summary>
    private static readonly Guid DisplayState = new("6fe69556-704a-47a0-8f24-c28d936fda47");

    [DllImport("user32.dll")]
    private static extern IntPtr RegisterPowerSettingNotification(IntPtr recipient, ref Guid setting, int flags);

    /// <summary>A window keeps only a weak hold on its hooks.</summary>
    private static HwndSourceHook? display;

    /// <summary>Says when the screen is switched off and on again, while the window lasts.</summary>
    public static void HearDisplay(Window window, Action<bool> on)
    {
        var handle = new WindowInteropHelper(window).EnsureHandle();
        display = (IntPtr _, int message, IntPtr first, IntPtr second, ref bool _) =>
            {
                // POWERBROADCAST_SETTING: the GUID, the data's length, then the data.
                if (message == PowerBroadcast && first.ToInt64() == PowerSettingChange
                    && Marshal.PtrToStructure<Guid>(second) == DisplayState)
                {
                    on(Marshal.ReadInt32(second, 20) != 0);
                }
                return IntPtr.Zero;
            };
        HwndSource.FromHwnd(handle)?.AddHook(display);
        var setting = DisplayState;
        RegisterPowerSettingNotification(handle, ref setting, 0);
    }

    public static void Place(Window window, Int32Rect place) =>
        SetWindowPos(new WindowInteropHelper(window).Handle, AboveAll, place.X, place.Y, place.Width, place.Height, DoNotActivate);

    /// <summary>The taskbar and other windows that stay on top may have come in front.</summary>
    public static void Raise(Window window)
    {
        var handle = new WindowInteropHelper(window).Handle;
        // The first keeps it among the windows on top; only the second puts it before the others there.
        SetWindowPos(handle, AboveAll, 0, 0, 0, 0, KeepSize | KeepPlace | DoNotActivate);
        SetWindowPos(handle, First, 0, 0, 0, 0, KeepSize | KeepPlace | DoNotActivate);
    }

    /// <summary>Takes the focus, and says which window had it.</summary>
    public static IntPtr BringForward(Window window)
    {
        var before = GetForegroundWindow();
        SetForegroundWindow(new WindowInteropHelper(window).Handle);
        return before;
    }

    /// <summary>Gives the focus back, unless the user has gone somewhere else since.</summary>
    public static void GiveBack(Window window, IntPtr before)
    {
        if (before != IntPtr.Zero && GetForegroundWindow() == new WindowInteropHelper(window).Handle)
        {
            SetForegroundWindow(before);
        }
    }

    /// <summary>Windows lets a program come to the front only when the one in front agrees.</summary>
    public static void LetForward(int program) => AllowSetForegroundWindow(program);

    public static Point Cursor() => GetCursorPos(out var point) ? point : default;

    /// <summary>Pixels to a WPF unit on the screen that holds the point.</summary>
    public static double Scale(int x, int y)
    {
        var monitor = MonitorFromPoint(new Point { X = x, Y = y }, 2);
        return GetDpiForMonitor(monitor, 0, out var dpi, out _) == 0 && dpi > 0 ? dpi / 96.0 : 1;
    }

    /// <summary>Leaves a window that is on the screen out of screenshots, or no longer. False when Windows refuses.</summary>
    public static bool KeepFromCapture(Window window, bool hidden) =>
        SetWindowDisplayAffinity(new WindowInteropHelper(window).Handle, hidden ? 0x11u : 0u);

    /// <summary>A game, a film or a presentation has the screen that holds these bounds.</summary>
    public static bool IsFullScreen(System.Drawing.Rectangle screen)
    {
        var front = GetForegroundWindow();
        var middle = new Point { X = screen.Left + screen.Width / 2, Y = screen.Top + screen.Height / 2 };
        if (front == IntPtr.Zero || MonitorFromWindow(front, 2) != MonitorFromPoint(middle, 2))
        {
            return false;
        }
        if (SHQueryUserNotificationState(out var state) == 0 && state is 3 or 4)
        {
            return true;
        }
        var name = new StringBuilder(64);
        GetClassNameW(front, name, name.Capacity);
        // The desktop, Alt+Tab and the task view fill the screen too.
        if (name.ToString() is "Progman" or "WorkerW" or "XamlExplorerHostIslandWindow" or "MultitaskingViewFrame")
        {
            return false;
        }
        // With a taskbar that hides itself a maximised window is as large, but it keeps its title.
        var titled = (GetWindowLongPtr(front, Style).ToInt64() & Caption) == Caption;
        return !(titled && IsZoomed(front))
            && GetWindowRect(front, out var edges)
            && edges.Left <= screen.Left
            && edges.Top <= screen.Top
            && edges.Right >= screen.Right
            && edges.Bottom >= screen.Bottom;
    }

    /// <summary>An icon beside the clock, in pixels, for the scale of the taskbar's own screen.</summary>
    public static int TrayIconSize()
    {
        var bar = FindWindowW("Shell_TrayWnd", null);
        var dpi = bar == IntPtr.Zero ? 0 : GetDpiForWindow(bar);
        var size = GetSystemMetricsForDpi(SmallIcon, dpi == 0 ? 96 : dpi);
        return size > 0 ? size : 16;
    }
}

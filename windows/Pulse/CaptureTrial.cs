using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Shapes;
using System.Windows.Threading;
using Drawing = System.Drawing;
using Forms = System.Windows.Forms;

namespace Pulse;

/// <summary>
/// Tries which see-through windows Windows can keep out of screenshots. The rail and the card are layered
/// windows (AllowsTransparency), for which that failed with error 8. Nothing in Pulse uses this: it writes
/// what happened, for a person to decide by.
/// </summary>
internal static class CaptureTrial
{
    private const uint HiddenFromCapture = 0x11;
    private const int Wide = 300;
    private const int Tall = 120;
    /// <summary>How far the backdrop reaches past the window under trial, on each side.</summary>
    private const int Around = 80;

    /// <summary>Three columns: nothing, a solid colour, and half of white.</summary>
    private static readonly Color Solid = Color.FromRgb(30, 90, 220);
    private static readonly Color Behind = Color.FromRgb(200, 60, 160);
    private static readonly Color Half = Color.FromArgb(128, 255, 255, 255);

    private sealed record Way(string Name, string What, bool Layered, bool Blur = false, bool Frame = false, bool Region = false);

    private static readonly Way[] Ways =
    {
        new("layered", "AllowsTransparency, as the rail and the card are now", true),
        new("plain", "not layered, HwndTarget.BackgroundColor transparent, nothing else", false),
        new("blur", "the same, and DwmEnableBlurBehindWindow with an empty region", false, Blur: true),
        new("frame", "the same as plain, and DwmExtendFrameIntoClientArea with -1", false, Frame: true),
        new("region", "the same as blur, and SetWindowRgn without the empty column", false, Blur: true, Region: true),
    };

    public static int Run(string folder)
    {
        var lines = new List<string>
        {
            $"Windows {Environment.OSVersion.Version}, .NET {Environment.Version}",
            $"WPF rendering tier {RenderCapability.Tier >> 16}, remote session: {SystemParameters.IsRemoteSession}",
            "Screenshots are taken with BitBlt. Other ways of capturing the screen are not tried.",
            "Clicks are judged by WindowFromPoint, not by a real mouse.",
        };
        var failed = false;
        Directory.CreateDirectory(folder);
        foreach (var way in Ways)
        {
            lines.Add("");
            lines.Add($"{way.Name}: {way.What}");
            try
            {
                Try(way, folder, lines);
            }
            catch (Exception problem)
            {
                failed = true;
                lines.Add($"  stopped: {problem.GetType().Name}: {problem.Message}");
            }
        }
        File.WriteAllLines(System.IO.Path.Combine(folder, "capture-results.txt"), lines);
        return failed ? 1 : 0;
    }

    private static void Try(Way way, string folder, List<string> lines)
    {
        var screen = (Forms.Screen.PrimaryScreen ?? Forms.Screen.AllScreens[0]).WorkingArea;
        var place = new Int32Rect(screen.X + Around, screen.Y + Around, Wide, Tall);
        var backdrop = Bare(false, new SolidColorBrush(Behind));
        var window = Bare(way.Layered, Brushes.Transparent);
        window.Content = Columns();
        try
        {
            backdrop.Show();
            Native.Place(backdrop, new Int32Rect(screen.X, screen.Y, Wide + 2 * Around, Tall + 2 * Around));
            // It has a handle already, and has not been drawn yet.
            Clear(window, way, lines);
            window.Show();
            Native.Place(window, place);
            Wait(600);

            var handle = new WindowInteropHelper(window).Handle;
            using var before = Capture(screen, folder, $"capture-{way.Name}-before.png");
            lines.Add($"  drawn: empty column {Seen(before, 0)}, solid column {Seen(before, 1)}, half column {Seen(before, 2)}");
            lines.Add($"  pixels changed around the window (a shadow or a border): {Outside(before)}");
            lines.Add($"  a click lands in: empty column {Under(place, 0, handle)}, solid column {Under(place, 1, handle)}");

            var done = SetWindowDisplayAffinity(handle, HiddenFromCapture);
            var error = Marshal.GetLastPInvokeError();
            var read = GetWindowDisplayAffinity(handle, out var kept);
            lines.Add(done
                ? $"  hiding it: accepted, reads back as {(read ? $"0x{kept:X}" : "unreadable")}"
                : $"  hiding it: refused with error {error} ({new Win32Exception(error).Message})");
            Wait(400);
            using var after = Capture(screen, folder, $"capture-{way.Name}-after.png");
            lines.Add($"  in a screenshot then: empty column {Seen(after, 0)}, solid column {Seen(after, 1)}, half column {Seen(after, 2)}");
        }
        finally
        {
            window.Close();
            backdrop.Close();
            Wait(100);
        }
    }

    private static Window Bare(bool layered, Brush background)
    {
        var window = new Window
        {
            Title = "Pulse capture trial",
            WindowStyle = WindowStyle.None,
            ResizeMode = ResizeMode.NoResize,
            AllowsTransparency = layered,
            Background = background,
            ShowInTaskbar = false,
            ShowActivated = false,
            Topmost = true,
            WindowStartupLocation = WindowStartupLocation.Manual,
        };
        Native.NeverActivate(window);
        return window;
    }

    private static Grid Columns()
    {
        var grid = new Grid();
        for (var column = 0; column < 3; column++)
        {
            grid.ColumnDefinitions.Add(new ColumnDefinition());
        }
        foreach (var (column, colour) in new[] { (1, Solid), (2, Half) })
        {
            var part = new Rectangle { Fill = new SolidColorBrush(colour) };
            Grid.SetColumn(part, column);
            grid.Children.Add(part);
        }
        return grid;
    }

    /// <summary>What makes a window that is not layered see-through.</summary>
    private static void Clear(Window window, Way way, List<string> lines)
    {
        var handle = new WindowInteropHelper(window).Handle;
        if (!way.Layered && HwndSource.FromHwnd(handle)?.CompositionTarget is { } target)
        {
            target.BackgroundColor = Colors.Transparent;
        }
        if (way.Blur)
        {
            var nothing = CreateRectRgn(0, 0, -1, -1);
            var blur = new BlurBehind { Flags = 3, Enable = 1, Region = nothing };
            lines.Add($"  DwmEnableBlurBehindWindow: 0x{DwmEnableBlurBehindWindow(handle, ref blur):X8}");
            DeleteObject(nothing);
        }
        if (way.Frame)
        {
            var all = new Margins { Left = -1, Right = -1, Top = -1, Bottom = -1 };
            lines.Add($"  DwmExtendFrameIntoClientArea: 0x{DwmExtendFrameIntoClientArea(handle, ref all):X8}");
        }
        if (way.Region)
        {
            // Windows owns the region from here on.
            lines.Add($"  SetWindowRgn: {(SetWindowRgn(handle, CreateRectRgn(Wide / 3, 0, Wide, Tall), true) != 0 ? "done" : "failed")}");
        }
    }

    private static void Wait(int milliseconds)
    {
        var frame = new DispatcherFrame();
        var timer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(milliseconds) };
        timer.Tick += (_, _) =>
        {
            timer.Stop();
            frame.Continue = false;
        };
        timer.Start();
        Dispatcher.PushFrame(frame);
    }

    private static Drawing.Bitmap Capture(Drawing.Rectangle screen, string folder, string name)
    {
        var picture = new Drawing.Bitmap(Wide + 2 * Around, Tall + 2 * Around);
        using (var canvas = Drawing.Graphics.FromImage(picture))
        {
            canvas.CopyFromScreen(screen.Location, Drawing.Point.Empty, picture.Size);
        }
        picture.Save(System.IO.Path.Combine(folder, name), Drawing.Imaging.ImageFormat.Png);
        return picture;
    }

    /// <summary>The colour in the middle of a column, and what it means.</summary>
    private static string Seen(Drawing.Bitmap picture, int column)
    {
        var pixel = picture.GetPixel(Around + Middle(column), Around + Tall / 2);
        var blend = Color.FromRgb(Mixed(Behind.R), Mixed(Behind.G), Mixed(Behind.B));
        var means = Near(pixel, Behind) ? "the backdrop"
            : Near(pixel, Solid) ? "the solid colour"
            : Near(pixel, blend) ? "half white over the backdrop"
            : Near(pixel, Colors.Black) ? "black"
            : "something else";
        return $"#{pixel.R:X2}{pixel.G:X2}{pixel.B:X2} ({means})";
    }

    private static byte Mixed(byte under) => (byte)((under + 255) / 2);

    private static bool Near(Drawing.Color one, Color other) =>
        Math.Abs(one.R - other.R) <= 12 && Math.Abs(one.G - other.G) <= 12 && Math.Abs(one.B - other.B) <= 12;

    private static int Middle(int column) => Wide / 6 * (2 * column + 1);

    private static int Outside(Drawing.Bitmap picture)
    {
        var within = new Drawing.Rectangle(Around, Around, Wide, Tall);
        var changed = 0;
        // Not at the rim of the backdrop, which may have a border of its own.
        for (var y = 10; y < picture.Height - 10; y++)
        {
            for (var x = 10; x < picture.Width - 10; x++)
            {
                if (!within.Contains(x, y) && !Near(picture.GetPixel(x, y), Behind))
                {
                    changed++;
                }
            }
        }
        return changed;
    }

    private static string Under(Int32Rect place, int column, IntPtr window)
    {
        var point = new Native.Point { X = place.X + Middle(column), Y = place.Y + place.Height / 2 };
        return WindowFromPoint(point) == window ? "the window" : "what is behind it";
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct BlurBehind
    {
        public uint Flags;
        public int Enable;
        public IntPtr Region;
        public int OnMaximized;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Margins
    {
        public int Left;
        public int Right;
        public int Top;
        public int Bottom;
    }

    [DllImport("dwmapi.dll")]
    private static extern int DwmEnableBlurBehindWindow(IntPtr window, ref BlurBehind blur);

    [DllImport("dwmapi.dll")]
    private static extern int DwmExtendFrameIntoClientArea(IntPtr window, ref Margins margins);

    [DllImport("gdi32.dll")]
    private static extern IntPtr CreateRectRgn(int left, int top, int right, int bottom);

    [DllImport("gdi32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool DeleteObject(IntPtr thing);

    [DllImport("user32.dll")]
    private static extern int SetWindowRgn(IntPtr window, IntPtr region, [MarshalAs(UnmanagedType.Bool)] bool redraw);

    [DllImport("user32.dll")]
    private static extern IntPtr WindowFromPoint(Native.Point point);

    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SetWindowDisplayAffinity(IntPtr window, uint affinity);

    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GetWindowDisplayAffinity(IntPtr window, out uint affinity);
}

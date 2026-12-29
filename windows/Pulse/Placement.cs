using System;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text.Json;
using System.Windows;
using Forms = System.Windows.Forms;

namespace Pulse;

/// <summary>Everything there is to know for drawing the rail and putting it in place.</summary>
/// <param name="Edge">The side the card opens away from: "left", "top", "right" or "bottom".</param>
/// <param name="Lies">It lies across instead of standing upright.</param>
/// <param name="Place">The rail's window, in pixels.</param>
/// <param name="Area">What the card may cover, in pixels.</param>
/// <param name="Scale">Pixels to a unit, in which the rest is.</param>
/// <param name="Middles">The middle of each account's part, along the rail, with Step to the next.</param>
/// <param name="Click">How far from its middle a ring can be clicked.</param>
public sealed record Laid(
    string Screen,
    string Dock,
    double Across,
    double Down,
    string Edge,
    bool Docked,
    bool Lies,
    Area Place,
    Area Area,
    double Scale,
    int Count,
    int Tools,
    Spot? Divider,
    double Width,
    double Height,
    List<Spot> Rings,
    List<Box> Figures,
    bool Beside,
    List<double> Middles,
    double Step,
    Spot Click,
    double Corner,
    double Flare,
    double Reach,
    Spot? Grip);

public sealed record Area(int X, int Y, int Width, int Height)
{
    public bool Holds(int x, int y) => x >= X && x < X + Width && y >= Y && y < Y + Height;
}

public sealed record Spot(double X, double Y);

public sealed record Box(double X, double Y, double Width, double Height);

/// <summary>Where the card goes: its window and what the pointer may be over in pixels, the rest in units.</summary>
public sealed record CardPlace(Area Window, Area Reach, double X, double Y, double Height, double Tip);

/// <summary>
/// Asks the core where the rail and its card go (core/crates/pulse-shell/src/placement.rs). It answers at
/// once, so it can be asked at every step of a drag.
/// </summary>
internal static class Placement
{
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate void Tell(IntPtr text, nuint length);

    [DllImport("pulse_shell", CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.I1)]
    private static extern bool pulse_place(byte[] ask, nuint length, Tell tell);

    private static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web);

    /// <param name="rail">With the place and the screen as they are now.</param>
    /// <param name="pointer">Where the rail is being carried, holding it at <paramref name="grip"/>.</param>
    public static Laid? Rail(RailPlace rail, int count, Native.Point? pointer = null, Spot? grip = null) => Ask<Laid>(new
    {
        what = "rail",
        rail,
        count,
        screens = Forms.Screen.AllScreens.Select(screen => new
        {
            name = screen.DeviceName,
            primary = screen.Primary,
            bounds = Told(screen.Bounds),
            work = Told(screen.WorkingArea),
            scale = ScaleOf(screen),
            bar = Native.HiddenBar(screen.Bounds).Edge,
        }),
        hold = pointer is { } at && grip is not null ? new { x = at.X, y = at.Y, grip } : null,
    });

    /// <param name="ring">The middle of the ring along the rail, in pixels.</param>
    /// <param name="width">Of the card without its tail, in units, as is the rest.</param>
    public static CardPlace? Card(Laid rail, int ring, double width, double height, double tail, double gap) => Ask<CardPlace>(new
    {
        what = "card",
        edge = rail.Edge,
        rail = rail.Place,
        area = rail.Area,
        scale = rail.Scale,
        ring,
        width,
        height,
        tail,
        gap,
    });

    /// <summary>Pixels to a WPF unit there.</summary>
    public static double ScaleOf(Forms.Screen screen) =>
        Native.Scale(screen.Bounds.Left + screen.Bounds.Width / 2, screen.Bounds.Top + screen.Bounds.Height / 2);

    private static Area Told(System.Drawing.Rectangle area) => new(area.X, area.Y, area.Width, area.Height);

    private static T? Ask<T>(object ask)
        where T : class
    {
        var text = JsonSerializer.SerializeToUtf8Bytes(ask, ask.GetType(), Json);
        T? answer = null;
        Tell tell = (told, length) =>
        {
            // Nothing may be thrown back into the core.
            try
            {
                var bytes = new byte[(int)length];
                Marshal.Copy(told, bytes, 0, bytes.Length);
                answer = JsonSerializer.Deserialize<T>(bytes, Json);
            }
            catch (Exception problem)
            {
                System.Diagnostics.Debug.WriteLine(problem);
            }
        };
        pulse_place(text, (nuint)text.Length, tell);
        GC.KeepAlive(tell);
        return answer;
    }

    public static Int32Rect Pixels(this Area area) => new(area.X, area.Y, area.Width, area.Height);
}

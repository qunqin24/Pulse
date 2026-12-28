using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.Json;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;

namespace Pulse;

/// <summary>
/// One shape of a frame: which path, where, and how it is painted. With <c>I</c> it is one of the
/// images instead, laid over the unit square under <c>M</c>: a fluffy coat or pompom.
/// </summary>
internal sealed record RobotShape(
    int P, double[] M, int? I, string? Fill, string? Stroke, double? Width, List<string>? Stops, double[]? Line);

/// <summary>
/// One frame of a robot, as the core hands it over (core/crates/pulse-robot/src/drawing.rs), in the
/// space of a circle <c>Room</c> points across. <c>Gone</c> says that no more will come.
/// </summary>
internal sealed record RobotFrame(
    string? Id, bool Gone, bool Fresh, double Room, List<JsonElement[]>? Paths, List<JsonElement[]>? Images,
    List<RobotShape>? Shapes);

/// <summary>The frames of one moment, which are painted together.</summary>
internal sealed record RobotMessage(List<RobotFrame> Robot);

/// <summary>
/// The last frame of each robot and the paths and images the frames name. Frames come on a thread of
/// the core's and are taken in on the window's, in the order they were made: each is sent once.
/// </summary>
internal static class Robots
{
    private static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web);
    private static readonly Dictionary<int, Geometry> Paths = new();
    private static readonly Dictionary<int, BitmapSource> Images = new();
    private static readonly Dictionary<string, RobotFrame> Frames = new();
    private static readonly Dictionary<string, Brush> Brushed = new();
    private static readonly Dictionary<string, RobotView> Views = new();

    /// <summary>Called on the core's thread.</summary>
    public static void Hear(byte[] text, Dispatcher window)
    {
        if (JsonSerializer.Deserialize<RobotMessage>(text, Json)?.Robot is { } frames)
        {
            window.BeginInvoke(DispatcherPriority.Render, new Action(() =>
            {
                foreach (var frame in frames)
                {
                    Take(frame);
                }
            }));
        }
    }

    public static bool Is(byte[] text) => text.AsSpan().StartsWith(Encoding.UTF8.GetBytes("{\"robot\":"));

    private static void Take(RobotFrame frame)
    {
        if (frame.Gone)
        {
            // The engine gave up: every ring has its icon again.
            Frames.Clear();
            foreach (var view in Views.Values.ToList())
            {
                view.Changed();
            }
            return;
        }
        if (frame.Fresh)
        {
            Paths.Clear();
            Images.Clear();
            Frames.Clear();
        }
        foreach (var image in frame.Images ?? new())
        {
            // Number, side and premultiplied BGRA pixels.
            var side = image[1].GetInt32();
            var pixels = image[2].GetBytesFromBase64();
            if (side <= 0 || pixels.Length != side * side * 4)
            {
                continue;
            }
            var bitmap = BitmapSource.Create(side, side, 96, 96, PixelFormats.Pbgra32, null, pixels, side * 4);
            bitmap.Freeze();
            Images[image[0].GetInt32()] = bitmap;
        }
        foreach (var path in frame.Paths ?? new())
        {
            Geometry geometry;
            try
            {
                geometry = Geometry.Parse(path[1].GetString() ?? "");
            }
            catch (FormatException)
            {
                // A shape left out is better than the window gone.
                geometry = Geometry.Empty;
            }
            if (geometry.CanFreeze)
            {
                geometry.Freeze();
            }
            Paths[path[0].GetInt32()] = geometry;
        }
        if (frame.Id is { } id)
        {
            Frames[id] = frame;
            if (Views.TryGetValue(id, out var view))
            {
                view.Changed();
            }
        }
    }

    /// <summary>The ring of this account is painted by <paramref name="view"/> from now on.</summary>
    public static void Show(string id, RobotView view) => Views[id] = view;

    /// <summary>Its robot is switched off, so that nothing old is shown if it is switched on again.</summary>
    public static void Forget(string id)
    {
        Frames.Remove(id);
        Views.Remove(id);
    }

    public static RobotFrame? Frame(string id) => Frames.GetValueOrDefault(id);

    public static Geometry? Outline(int number) => Paths.GetValueOrDefault(number);

    public static BitmapSource? Image(int number) => Images.GetValueOrDefault(number);

    public static Brush Painted(string colour)
    {
        if (!Brushed.TryGetValue(colour, out var brush))
        {
            brush = new SolidColorBrush((Color)ColorConverter.ConvertFromString(colour));
            brush.Freeze();
            Brushed[colour] = brush;
        }
        return brush;
    }
}

/// <summary>
/// Paints one account's robot inside its ring, cut to the circle. It takes no room of its own: what
/// it measures never moves a ring.
/// </summary>
internal sealed class RobotView : FrameworkElement
{
    private readonly string id;
    private readonly Action changed;

    /// <param name="changed">Told when a frame has come or none will, so that the icon can give way.</param>
    public RobotView(string id, Action changed)
    {
        this.id = id;
        this.changed = changed;
        HorizontalAlignment = HorizontalAlignment.Center;
        VerticalAlignment = VerticalAlignment.Center;
        IsHitTestVisible = false;
        RenderOptions.SetBitmapScalingMode(this, BitmapScalingMode.HighQuality);
    }

    /// <summary>The side of the circle it is cut to.</summary>
    public double Room
    {
        set
        {
            if (Width != value)
            {
                Width = Height = value;
                InvalidateVisual();
            }
        }
    }

    /// <summary>Whether there is something to paint in place of the icon.</summary>
    public bool Ready => Robots.Frame(id) is not null;

    public void Changed()
    {
        InvalidateVisual();
        changed();
    }

    private static T Frozen<T>(T made) where T : Freezable
    {
        made.Freeze();
        return made;
    }

    protected override void OnRender(DrawingContext drawing)
    {
        if (Robots.Frame(id) is not { Shapes: { } shapes, Room: > 0 } frame)
        {
            return;
        }
        // A frame made for the other room, before the next one comes.
        // Everything is frozen: WPF keeps watch over what could still change, which costs more than
        // the painting.
        drawing.PushTransform(Frozen(new ScaleTransform(Width / frame.Room, Width / frame.Room)));
        var half = frame.Room / 2;
        drawing.PushClip(Frozen(new EllipseGeometry(new Point(half, half), half, half)));
        foreach (var shape in shapes)
        {
            if (shape.M is not { Length: 6 } m)
            {
                continue;
            }
            if (shape.I is { } number)
            {
                if (Robots.Image(number) is { } image)
                {
                    drawing.PushTransform(Frozen(new MatrixTransform(m[0], m[1], m[2], m[3], m[4], m[5])));
                    drawing.DrawImage(image, new Rect(0, 0, 1, 1));
                    drawing.Pop();
                }
                continue;
            }
            if (Robots.Outline(shape.P) is not { } path)
            {
                continue;
            }
            drawing.PushTransform(Frozen(new MatrixTransform(m[0], m[1], m[2], m[3], m[4], m[5])));
            if (shape.Stops is { Count: > 0 } stops && shape.Line is { Length: 4 } line)
            {
                var gradient = new LinearGradientBrush
                {
                    MappingMode = BrushMappingMode.Absolute,
                    StartPoint = new Point(line[0], line[1]),
                    EndPoint = new Point(line[2], line[3]),
                };
                for (var index = 0; index < stops.Count; index++)
                {
                    var at = stops.Count == 1 ? 0 : (double)index / (stops.Count - 1);
                    gradient.GradientStops.Add(new GradientStop(((SolidColorBrush)Robots.Painted(stops[index])).Color, at));
                }
                drawing.DrawGeometry(Frozen(gradient), null, path);
            }
            else if (shape.Stroke is { } stroke)
            {
                var pen = new Pen(Robots.Painted(stroke), shape.Width ?? 1)
                {
                    StartLineCap = PenLineCap.Round,
                    EndLineCap = PenLineCap.Round,
                    LineJoin = PenLineJoin.Round,
                };
                drawing.DrawGeometry(null, Frozen(pen), path);
            }
            else if (shape.Fill is { } fill)
            {
                drawing.DrawGeometry(Robots.Painted(fill), null, path);
            }
            drawing.Pop();
        }
        drawing.Pop();
        drawing.Pop();
    }
}

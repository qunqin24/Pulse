using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.Foundation;
using Windows.System;

namespace Pulse.Settings;

/// <summary>
/// A chart. Above it stands what it shows, or the figure under the pointer. With the keyboard it is one stop,
/// and the arrow keys go from figure to figure, which a screen reader then reads.
/// </summary>
internal sealed partial class Plot : ContentControl
{
    private readonly string label;
    private readonly string rest;
    private readonly List<string> says;
    private readonly TextBlock readout;
    private readonly Canvas area = new() { Background = new SolidColorBrush(Colors.Transparent) };

    private readonly Action<int, bool> mark;
    private int chosen = -1;

    /// <param name="label">What a screen reader calls it.</param>
    /// <param name="rest">What stands above it while no figure is chosen.</param>
    /// <param name="says">Each figure in words. An empty one cannot be chosen.</param>
    /// <param name="place">Puts the shapes in their places, for a width and a height.</param>
    /// <param name="find">Which figure is at a point, or -1.</param>
    /// <param name="mark">Shows or hides which figure is meant.</param>
    /// <param name="row">How many figures the left and right keys skip, where they stand in columns.</param>
    private Plot(
        string label,
        string rest,
        double height,
        List<string> says,
        IEnumerable<Shape> shapes,
        Action<double, double> place,
        Func<Point, Size, int> find,
        Action<int, bool> mark,
        int row = 1)
    {
        this.label = label;
        this.rest = rest;
        this.says = says;
        this.mark = mark;
        readout = Parts.Text(rest, "Note");
        readout.TextWrapping = TextWrapping.NoWrap;
        readout.TextTrimming = TextTrimming.CharacterEllipsis;
        AutomationProperties.SetAccessibilityView(readout, AccessibilityView.Raw);
        foreach (var shape in shapes)
        {
            area.Children.Add(shape);
        }
        area.Height = height;
        area.SizeChanged += (_, size) =>
        {
            if (size.NewSize.Width > 0)
            {
                place(size.NewSize.Width, size.NewSize.Height);
            }
        };
        area.PointerMoved += (_, move) =>
            Choose(find(move.GetCurrentPoint(area).Position, new Size(area.ActualWidth, area.ActualHeight)));
        area.PointerExited += (_, _) => Choose(-1);

        var content = new StackPanel { Spacing = 6 };
        content.Children.Add(readout);
        content.Children.Add(area);
        Content = content;
        HorizontalAlignment = HorizontalAlignment.Stretch;
        HorizontalContentAlignment = HorizontalAlignment.Stretch;
        IsTabStop = true;
        UseSystemFocusVisuals = true;
        AutomationProperties.SetName(this, label);
        KeyDown += (_, pressed) =>
        {
            var step = pressed.Key switch
            {
                VirtualKey.Left => -row,
                VirtualKey.Right => row,
                VirtualKey.Up when row > 1 => -1,
                VirtualKey.Down when row > 1 => 1,
                _ => 0,
            };
            if (step != 0)
            {
                pressed.Handled = true;
                Move(step);
            }
        };
        LostFocus += (_, _) => Choose(-1);
    }

    protected override AutomationPeer OnCreateAutomationPeer() => new Peer(this);

    private sealed partial class Peer : FrameworkElementAutomationPeer
    {
        public Peer(Plot plot)
            : base(plot)
        {
        }

        protected override AutomationControlType GetAutomationControlTypeCore() => AutomationControlType.Image;

        protected override string GetClassNameCore() => nameof(Plot);
    }

    private void Move(int step)
    {
        // The last one is the newest, and the one to begin with.
        var next = chosen < 0 ? says.Count - 1 : chosen + step;
        var on = chosen < 0 ? -1 : step;
        while (next >= 0 && next < says.Count && says[next] == "")
        {
            next += on;
        }
        if (next >= 0 && next < says.Count)
        {
            Choose(next);
        }
    }

    private void Choose(int next)
    {
        if (next >= says.Count || (next >= 0 && says[next] == ""))
        {
            next = -1;
        }
        if (next == chosen)
        {
            return;
        }
        if (chosen >= 0)
        {
            mark(chosen, false);
        }
        chosen = next;
        if (chosen >= 0)
        {
            mark(chosen, true);
        }
        readout.Text = chosen >= 0 ? says[chosen] : rest;
        var before = AutomationProperties.GetName(this);
        var after = chosen >= 0 ? says[chosen] : label;
        AutomationProperties.SetName(this, after);
        if (FocusState != FocusState.Unfocused)
        {
            FrameworkElementAutomationPeer.FromElement(this)?
                .RaisePropertyChangedEvent(AutomationElementIdentifiers.NameProperty, before, after);
        }
    }

    private static string Say(string title, string value) => title == "" ? "" : $"{title} · {value}";

    // ---- Bars

    /// <summary>Bars from left to right. One that is null leaves its place empty.</summary>
    /// <param name="full">They fill their places, as the hours of a day do.</param>
    public static Plot Bars(string label, string rest, IReadOnlyList<SpendBar?> bars, bool full, double height)
    {
        var shapes = bars.Select(bar => new Rectangle
        {
            Style = Parts.Look(bar is { Height: > 0 } ? "Mark" : "QuietMark"),
            Visibility = bar is null ? Visibility.Collapsed : Visibility.Visible,
        }).ToList();
        void Place(double wide, double tall)
        {
            var slot = wide / shapes.Count;
            var thick = Math.Max(1, full ? slot - 2 : Math.Min(22, slot * 0.72));
            for (var at = 0; at < shapes.Count; at++)
            {
                if (bars[at] is not { } bar)
                {
                    continue;
                }
                var high = bar.Height > 0 ? Math.Max(3, bar.Height * tall) : 2;
                Put(shapes[at], slot * at + (slot - thick) / 2, tall - high, thick, high, Math.Min(3, thick / 3));
            }
        }
        return new Plot(
            label, rest, height,
            bars.Select(bar => bar is null ? "" : Say(bar.Title, bar.Value)).ToList(),
            shapes, Place,
            (point, size) => size.Width > 0 ? (int)(point.X / size.Width * shapes.Count) : -1,
            (at, on) => shapes[at].Opacity = on ? 0.6 : 1);
    }

    private static void Put(Rectangle shape, double left, double top, double wide, double high, double round)
    {
        shape.Width = wide;
        shape.Height = high;
        shape.RadiusX = shape.RadiusY = round;
        Canvas.SetLeft(shape, left);
        Canvas.SetTop(shape, top);
    }

    // ---- The days of a year

    /// <summary>How strongly a day is drawn.</summary>
    private static readonly double[] Steps = [0.08, 0.30, 0.52, 0.76, 1.0];

    public static Rectangle Day(int step) => new()
    {
        Style = Parts.Look(step > 0 ? "Mark" : "PlainMark"),
        Opacity = step >= 0 && step < Steps.Length ? Steps[step] : 0.04,
        Visibility = step == -2 ? Visibility.Collapsed : Visibility.Visible,
    };

    /// <summary>A column for each week, a row for each day of it.</summary>
    public static Plot Calendar(string label, string rest, int columns, IReadOnlyList<SpendCell> days, double height)
    {
        var shapes = days.Select(day => Day(day.Step)).ToList();
        void Place(double wide, double tall)
        {
            double across = wide / Math.Max(1, columns), down = tall / 7;
            var side = Math.Max(2, Math.Min(across, down) * 0.82);
            for (var at = 0; at < shapes.Count; at++)
            {
                Put(
                    shapes[at], across * (at / 7) + (across - side) / 2, down * (at % 7) + (down - side) / 2,
                    side, side, side / 5);
            }
        }
        int Find(Point point, Size size)
        {
            if (size.Width <= 0 || size.Height <= 0)
            {
                return -1;
            }
            var column = Math.Clamp((int)(point.X / size.Width * columns), 0, Math.Max(0, columns - 1));
            return column * 7 + Math.Clamp((int)(point.Y / size.Height * 7), 0, 6);
        }
        return new Plot(
            label, rest, height,
            days.Select(day => Say(day.Title, day.Value)).ToList(),
            shapes, Place, Find,
            (at, on) => shapes[at].StrokeThickness = on ? 1.5 : 0,
            row: 7);
    }

    // ---- Lines

    /// <summary>A line through its points, from 0 to 1 both ways.</summary>
    /// <param name="paint">Its color, or null for the accent color.</param>
    public static Plot Line(string label, string rest, IReadOnlyList<SpendPoint> points, Brush? paint, double height)
    {
        var line = new Path { Style = Parts.Look("Stroke") };
        var dot = new Ellipse { Style = Parts.Look("Mark"), Width = 8, Height = 8, Visibility = Visibility.Collapsed };
        // Few points are shown one by one. So is one that stands alone, which makes no line.
        var dots = points.Count < 40
            ? points.Select(_ => new Ellipse { Style = Parts.Look("Mark"), Width = 4, Height = 4 }).ToList()
            : [];
        if (paint is not null)
        {
            line.Stroke = paint;
            foreach (var one in dots.Append(dot))
            {
                one.Fill = paint;
            }
        }
        const double Edge = 4;
        var places = new Point[points.Count];
        void Place(double wide, double tall)
        {
            for (var at = 0; at < points.Count; at++)
            {
                places[at] = new Point(
                    Edge + points[at].X * Math.Max(0, wide - 2 * Edge), Edge + points[at].Y * Math.Max(0, tall - 2 * Edge));
            }
            line.Data = Curve(places);
            for (var at = 0; at < dots.Count; at++)
            {
                Center(dots[at], places[at]);
            }
        }
        int Find(Point point, Size size)
        {
            var nearest = -1;
            for (var at = 0; at < places.Length; at++)
            {
                if (nearest < 0 || Math.Abs(places[at].X - point.X) < Math.Abs(places[nearest].X - point.X))
                {
                    nearest = at;
                }
            }
            return nearest;
        }
        void Mark(int at, bool on)
        {
            Center(dot, places[at]);
            dot.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
        }
        return new Plot(
            label, rest, height,
            points.Select(point => Say(point.Title, point.Value)).ToList(),
            dots.Cast<Shape>().Prepend(line).Append(dot), Place, Find, Mark);
    }

    private static void Center(Ellipse dot, Point at)
    {
        Canvas.SetLeft(dot, at.X - dot.Width / 2);
        Canvas.SetTop(dot, at.Y - dot.Height / 2);
    }

    /// <summary>
    /// A smooth line that never leaves the range of its points: a monotone cubic after Fritsch and Carlson, as
    /// ModelTrendCharts.swift draws it.
    /// </summary>
    private static PathGeometry Curve(Point[] points)
    {
        var shape = new PathGeometry { Figures = new PathFigureCollection() };
        if (points.Length < 2)
        {
            return shape;
        }
        var count = points.Length;
        var slopes = new double[count - 1];
        for (var at = 0; at < count - 1; at++)
        {
            var across = points[at + 1].X - points[at].X;
            slopes[at] = across > 0 ? (points[at + 1].Y - points[at].Y) / across : 0;
        }
        var tangents = new double[count];
        tangents[0] = slopes[0];
        tangents[count - 1] = slopes[count - 2];
        for (var at = 1; at < count - 1; at++)
        {
            tangents[at] = slopes[at - 1] * slopes[at] <= 0 ? 0 : (slopes[at - 1] + slopes[at]) / 2;
        }
        for (var at = 0; at < count - 1; at++)
        {
            if (slopes[at] == 0)
            {
                tangents[at] = tangents[at + 1] = 0;
                continue;
            }
            double left = tangents[at] / slopes[at], right = tangents[at + 1] / slopes[at];
            var length = left * left + right * right;
            if (length > 9)
            {
                var scale = 3 / Math.Sqrt(length);
                tangents[at] = scale * left * slopes[at];
                tangents[at + 1] = scale * right * slopes[at];
            }
        }
        var figure = new PathFigure
        {
            StartPoint = points[0], IsClosed = false, IsFilled = false, Segments = new PathSegmentCollection(),
        };
        for (var at = 0; at < count - 1; at++)
        {
            var third = (points[at + 1].X - points[at].X) / 3;
            figure.Segments.Add(new BezierSegment
            {
                Point1 = new Point(points[at].X + third, points[at].Y + tangents[at] * third),
                Point2 = new Point(points[at + 1].X - third, points[at + 1].Y - tangents[at + 1] * third),
                Point3 = points[at + 1],
            });
        }
        shape.Figures.Add(figure);
        return shape;
    }
}

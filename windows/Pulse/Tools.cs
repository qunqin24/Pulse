using System;
using System.Collections.Generic;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Drawing = System.Drawing;

namespace Pulse;

/// <summary>The utilities' figures, told beside the picture while the rail can be seen
/// (core/crates/pulse-shell/src/utilities/views.rs).</summary>
public sealed record ToolMessage(ToolReadings Tools);

public sealed record ToolReadings(List<ToolReading> Readings);

/// <param name="Figure">Under the ring, "—" without a reading.</param>
/// <param name="Fraction">None draws an empty ring.</param>
/// <param name="Warning">Red. Otherwise the panel's own ink.</param>
/// <param name="Speeds">The network's two figures, in place of a ring.</param>
public sealed record ToolReading(
    string Id,
    string Icon,
    string Figure,
    double? Fraction,
    bool Warning,
    bool HasReading,
    ToolSpeeds? Speeds,
    string Spoken,
    ToolCard Card);

public sealed record ToolSpeeds(string Up, string Down);

public sealed record ToolCard(
    string Title, string? Figure, ToolCurve? Curve, List<ToolRow> Rows, ToolApps? Apps, ToolDevices? Devices);

public sealed record ToolRow(string Label, string Value);

/// <summary>Points across and up, 0 to 1.</summary>
public sealed record ToolCurve(List<double[]> Down, List<double[]> Up, string Caption, string? Highest);

/// <param name="Room">The rows kept from the start, so the card does not grow under the pointer.</param>
public sealed record ToolApps(string Title, int Room, List<ToolApp> Rows);

public sealed record ToolApp(string Name, string Value, string? Path, string Mark);

public sealed record ToolDevices(string Title, List<ToolDevice> Rows);

public sealed record ToolDevice(string Name, string Figure, double Fraction, bool Low);

/// <summary>Programs' own icons, each asked for once.</summary>
internal static class AppIcons
{
    private static readonly Dictionary<string, ImageSource?> Known = new(StringComparer.OrdinalIgnoreCase);

    /// <summary>Null where the file gives none, as for some packaged apps.</summary>
    public static ImageSource? Of(string path)
    {
        if (!Known.TryGetValue(path, out var found))
        {
            Known[path] = found = Read(path);
        }
        return found;
    }

    private static ImageSource? Read(string path)
    {
        try
        {
            using var icon = Drawing.Icon.ExtractAssociatedIcon(path);
            if (icon is null)
            {
                return null;
            }
            var picture = Imaging.CreateBitmapSourceFromHIcon(
                icon.Handle, Int32Rect.Empty, BitmapSizeOptions.FromEmptyOptions());
            picture.Freeze();
            return picture;
        }
        catch (Exception problem)
        {
            // A path that has gone, or one Windows will not open: the line icon stands in.
            System.Diagnostics.Debug.WriteLine(problem);
            return null;
        }
    }
}

/// <summary>One utility on the rail: a ring with its figure, or the network's two figures
/// (Sources/Pulse/Panel/SystemToolViews.swift).</summary>
internal sealed class ToolDial
{
    private const double Ink = 0.6 * Rail.RingSize;

    private readonly Theme theme;
    private readonly bool network;
    private readonly ScaleTransform grown = new(1, 1);
    private readonly TextBlock figure;
    private readonly ToolRing ring;
    private readonly Grid disc = new();
    private readonly TextBlock upward;
    private readonly TextBlock downward;
    private readonly StackPanel speeds = new();
    private string icon = "";
    private Mark? mark;

    public ToolDial(string id, Theme theme)
    {
        this.theme = theme;
        network = id == "network";
        ring = new ToolRing(theme);
        figure = Figure();
        upward = Figure();
        downward = Figure();
        Label = new Viewbox { Child = figure, StretchDirection = StretchDirection.DownOnly, IsHitTestVisible = false };
        disc.Width = disc.Height = Rail.RingSize;
        disc.Children.Add(ring);
        speeds.HorizontalAlignment = HorizontalAlignment.Center;
        speeds.VerticalAlignment = VerticalAlignment.Center;
        speeds.Children.Add(Arrowed("↑", upward));
        speeds.Children.Add(Arrowed("↓", downward));
        Face = new Grid
        {
            IsHitTestVisible = false,
            RenderTransform = grown,
            RenderTransformOrigin = new Point(0.5, 0.5),
        };
    }

    /// <summary>The ring, or the network's part of the rail.</summary>
    public Grid Face { get; }

    /// <summary>The percentage under the ring. The network has none.</summary>
    public Viewbox Label { get; }

    private TextBlock Figure() => new()
    {
        FontWeight = FontWeights.SemiBold,
        Foreground = theme.Primary,
        LineStackingStrategy = LineStackingStrategy.BlockLineHeight,
        Text = "—",
    };

    private StackPanel Arrowed(string arrow, TextBlock speed)
    {
        var line = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Center };
        line.Children.Add(new TextBlock
        {
            Text = arrow,
            Foreground = theme.Primary,
            Opacity = 0.55,
            Margin = new Thickness(0, 0, 2, 0),
            VerticalAlignment = VerticalAlignment.Center,
        });
        line.Children.Add(speed);
        return line;
    }

    /// <summary>Puts it on the rail, in the place with this number.</summary>
    public void Place(Canvas canvas, Laid now, int index, double size, string name)
    {
        var centre = now.Rings[index];
        Box? room = index < now.Figures.Count ? now.Figures[index] : null;
        Face.Children.Clear();
        if (!network)
        {
            Face.Width = Face.Height = Rail.RingSize;
            Face.Children.Add(disc);
            Put(canvas, Face, centre.X - Rail.RingSize / 2, centre.Y - Rail.RingSize / 2);
            if (room is not null)
            {
                Parts.Letters(figure, 13, size);
                figure.LineHeight = room.Height * size;
                Label.Width = room.Width;
                Label.Height = room.Height;
                Label.HorizontalAlignment = now.Beside ? HorizontalAlignment.Left : HorizontalAlignment.Center;
                Put(canvas, Label, room.X, room.Y);
            }
            return;
        }
        foreach (var line in new[] { upward, downward })
        {
            Parts.Letters(line, 12, size);
            line.LineHeight = 14 * size;
        }
        // Its whole part of the rail: the ring's place and the figure's.
        var left = centre.X - Rail.RingSize / 2;
        var top = centre.Y - Rail.RingSize / 2;
        var right = left + Rail.RingSize;
        var bottom = top + Rail.RingSize;
        if (room is not null)
        {
            left = Math.Min(left, room.X);
            top = Math.Min(top, room.Y);
            right = Math.Max(right, room.X + room.Width);
            bottom = Math.Max(bottom, room.Y + room.Height);
        }
        Face.Width = right - left;
        Face.Height = bottom - top;
        var content = new StackPanel
        {
            Orientation = now.Beside ? Orientation.Horizontal : Orientation.Vertical,
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
        };
        Detach(speeds);
        if (room is not null)
        {
            var symbol = new Mark("line-arrow-up-down", now.Beside ? Ink : Rail.RingSize / 2, theme.Primary)
            {
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center,
                Margin = now.Beside ? new Thickness(0, 0, 4, 0) : new Thickness(0, 0, 0, 4),
            };
            content.Children.Add(symbol);
        }
        content.Children.Add(speeds);
        Face.Children.Add(new Viewbox { Child = content, StretchDirection = StretchDirection.DownOnly });
        System.Windows.Automation.AutomationProperties.SetName(Face, name);
        Put(canvas, Face, left, top);
    }

    private static void Detach(FrameworkElement element)
    {
        if (element.Parent is System.Windows.Controls.Panel parent)
        {
            parent.Children.Remove(element);
        }
    }

    private static void Put(Canvas canvas, UIElement element, double left, double top)
    {
        Canvas.SetLeft(element, left);
        Canvas.SetTop(element, top);
        canvas.Children.Add(element);
    }

    public void Tell(ToolReading? reading)
    {
        if (reading is null)
        {
            ring.Set(null, theme.Primary);
            Label.Opacity = 0.4;
            speeds.Opacity = 0.4;
            Symbol(network ? "line-arrow-up-down" : "", false);
            return;
        }
        var ink = reading.Warning ? theme.Tone("warning") : theme.Primary;
        ring.Set(reading.Fraction, ink);
        figure.Text = reading.Figure;
        figure.Foreground = ink;
        Label.Opacity = reading.HasReading ? 1 : 0.4;
        speeds.Opacity = reading.HasReading ? 1 : 0.4;
        upward.Text = reading.Speeds?.Up ?? "—";
        downward.Text = reading.Speeds?.Down ?? "—";
        Symbol(reading.Icon, reading.HasReading);
        System.Windows.Automation.AutomationProperties.SetName(Face, $"{reading.Card.Title} {reading.Spoken}");
    }

    /// <summary>The icon in the ring, faint without a figure.</summary>
    private void Symbol(string name, bool read)
    {
        if (network || name.Length == 0)
        {
            return;
        }
        if (name != icon || mark is null)
        {
            icon = name;
            if (mark is not null)
            {
                disc.Children.Remove(mark);
            }
            mark = new Mark(name, Ink, theme.Primary)
            {
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center,
            };
            disc.Children.Add(mark);
        }
        mark.Opacity = read ? 1 : 0.35;
    }

    /// <summary>The one that the card belongs to stands out a little.</summary>
    public void Light(bool on)
    {
        Motion.Ease(grown, ScaleTransform.ScaleXProperty, on ? 1.06 : 1, 150);
        Motion.Ease(grown, ScaleTransform.ScaleYProperty, on ? 1.06 : 1, 150);
    }

    /// <summary>A thinner ring than a service's, in the panel's own ink.</summary>
    private sealed class ToolRing : FrameworkElement
    {
        private const double Line = 3;

        private readonly Theme theme;
        private Brush ink;
        private double? fraction;

        public ToolRing(Theme theme)
        {
            this.theme = theme;
            ink = theme.Primary;
        }

        public void Set(double? now, Brush colour)
        {
            if (now != fraction || colour != ink)
            {
                (fraction, ink) = (now, colour);
                InvalidateVisual();
            }
        }

        protected override void OnRender(DrawingContext drawing)
        {
            var centre = new Point(Rail.RingSize / 2, Rail.RingSize / 2);
            const double radius = Rail.RingSize / 2;
            drawing.PushOpacity(0.18);
            drawing.DrawEllipse(null, new Pen(theme.Primary, Line), centre, radius, radius);
            drawing.Pop();
            var share = Math.Clamp(fraction ?? 0, 0, 1);
            if (share >= 0.001)
            {
                drawing.DrawGeometry(null, Dial.Round(ink, Line), Dial.Part(centre, radius, share));
            }
        }
    }
}

/// <summary>The last minute of network speed: downloads filled, uploads fainter.</summary>
internal sealed class SpeedCurve : FrameworkElement
{
    private readonly ToolCurve curve;
    private readonly Brush ink;

    public SpeedCurve(ToolCurve curve, Brush ink)
    {
        this.curve = curve;
        this.ink = ink;
        Height = 40;
    }

    private Point At(double[] point) => new(point[0] * ActualWidth, (1 - point[1]) * (ActualHeight - 2) + 1);

    private StreamGeometry Path(List<double[]> line, bool filled)
    {
        var path = new StreamGeometry();
        using (var draw = path.Open())
        {
            var first = At(line[0]);
            draw.BeginFigure(filled ? new Point(first.X, ActualHeight) : first, filled, filled);
            if (filled)
            {
                draw.LineTo(first, false, false);
            }
            for (var index = 1; index < line.Count; index++)
            {
                draw.LineTo(At(line[index]), true, true);
            }
            if (filled)
            {
                draw.LineTo(new Point(At(line[line.Count - 1]).X, ActualHeight), false, false);
            }
        }
        path.Freeze();
        return path;
    }

    private void Faint(DrawingContext drawing, double opacity, Action draw)
    {
        drawing.PushOpacity(opacity);
        draw();
        drawing.Pop();
    }

    protected override void OnRender(DrawingContext drawing)
    {
        Faint(drawing, 0.18, () => drawing.DrawLine(
            new Pen(ink, 1), new Point(0, ActualHeight - 0.5), new Point(ActualWidth, ActualHeight - 0.5)));
        if (curve.Down.Count > 1)
        {
            Faint(drawing, 0.16, () => drawing.DrawGeometry(ink, null, Path(curve.Down, true)));
        }
        if (curve.Up.Count > 1)
        {
            Faint(drawing, 0.45, () => drawing.DrawGeometry(null, Dial.Round(ink, 1), Path(curve.Up, false)));
        }
        if (curve.Down.Count > 1)
        {
            drawing.DrawGeometry(null, Dial.Round(ink, 1.5), Path(curve.Down, false));
        }
    }
}

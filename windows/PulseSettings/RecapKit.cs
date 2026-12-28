using System;
using System.Collections.Generic;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Markup;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.Foundation;
using Windows.UI;
using FontWeight = Windows.UI.Text.FontWeight;
using FontWeights = Microsoft.UI.Text.FontWeights;

namespace Pulse.Settings;

/// <summary>
/// What the recap cards are drawn with. The cards are paper in light and in dark, so every colour is set
/// here and none follows the theme. Sizes are those of the Mac's 1080 × 1920 card.
/// </summary>
internal static class Kit
{
    public const uint Paper = 0xF5F5F1;
    public const uint White = 0xFFFFFF;
    public const uint Hairline = 0xE4E4DD;
    public const uint Ink = 0x1B1B1E;
    public const uint Lime = 0xC8F03C;
    public const uint Secondary = 0x6E6E68;
    public const uint Tertiary = 0x8A8A83;
    public const uint Faint = 0xA3A39C;
    public const uint Rule = 0xD6D6CF;
    public const uint Track = 0xEFEFE9;
    public const uint BodyInk = 0x3C3C38;
    public const uint LimeInk = 0x3F4D12;
    public const uint HeatZero = 0xEDEDE7;
    public const uint RestBar = 0xDADAD3;
    public const uint RestLabel = 0x9A9A93;
    public const uint DarkRest = 0x55554F;
    public const uint Pale = 0xE2E2DB;

    private static readonly uint[] Heat = { 0xEEF7C9, 0xDDF290, Lime, 0x9DC41A, Ink };

    public static uint HeatColor(int step) => Heat[Math.Clamp(step, 0, 4)];

    /// <summary>The colour of a tone the core names.</summary>
    public static uint Tone(string tone) => tone switch
    {
        "lime" or "lit" => Lime,
        "ink" or "best" => Ink,
        "second" => 0x4A4A4F,
        "third" => 0x5C5C57,
        "fourth" or "grey" => RestLabel,
        "fifth" => 0xC9C9C2,
        "pale" => 0xB9B9B2,
        "remainder" or "quiet" => Pale,
        _ => RestBar,
    };

    public static SolidColorBrush Brush(uint rgb, double opacity = 1) => new(Color.FromArgb(
        (byte)Math.Round(opacity * 255), (byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb));

    private static FontFamily Sans => new("Segoe UI");

    private static FontFamily Mono => new("Consolas");

    public static FontWeight Regular => FontWeights.Normal;
    public static FontWeight Medium => FontWeights.Medium;
    public static FontWeight Semibold => FontWeights.SemiBold;
    public static FontWeight Bold => FontWeights.Bold;
    public static FontWeight Heavy => FontWeights.ExtraBold;
    public static FontWeight Black => FontWeights.Black;

    /// <param name="tracking">Added after each letter, in thousandths of the size.</param>
    public static TextBlock Text(
        string text, double size, uint color, FontWeight? weight = null, bool mono = false, int tracking = 0,
        double opacity = 1) => new()
    {
        Text = text,
        FontSize = size,
        FontFamily = mono ? Mono : Sans,
        FontWeight = weight ?? Regular,
        Foreground = Brush(color, opacity),
        CharacterSpacing = tracking,
        TextWrapping = TextWrapping.NoWrap,
        IsTextScaleFactorEnabled = false,
    };

    /// <summary>As many lines as the words take: nothing on a card is cut short.</summary>
    public static TextBlock Wrapped(TextBlock text)
    {
        text.TextWrapping = TextWrapping.Wrap;
        return text;
    }

    /// <summary>A line that is made smaller where it does not fit its width.</summary>
    public static Viewbox Fit(FrameworkElement line, HorizontalAlignment side = HorizontalAlignment.Left) => new()
    {
        Child = line,
        StretchDirection = StretchDirection.DownOnly,
        HorizontalAlignment = side,
    };

    /// <summary>A sentence of a heading. One that is a little too wide is made smaller, so that no line
    /// holds a letter or two alone; a longer one takes lines of about the same length.</summary>
    public static FrameworkElement Sentence(TextBlock text, double width)
    {
        text.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
        var wide = text.DesiredSize.Width;
        if (wide <= width / 0.75)
        {
            return Fit(text);
        }
        // The narrowest that keeps to that many lines: where a line may break is up to the words, and a date
        // breaks in few places.
        var lines = Math.Ceiling(wide / width);
        var tall = text.DesiredSize.Height * (lines + 0.5);
        text.TextWrapping = TextWrapping.Wrap;
        for (var most = wide / lines * 1.04; ; most *= 1.04)
        {
            text.MaxWidth = Math.Min(width, most);
            text.Measure(new Size(text.MaxWidth, double.PositiveInfinity));
            if (most >= width || text.DesiredSize.Height < tall)
            {
                break;
            }
        }
        text.HorizontalAlignment = HorizontalAlignment.Left;
        return text;
    }

    /// <summary>A sentence with some of its words bold, on a lime bar where asked.</summary>
    public static TextBlock Rich(
        IReadOnlyList<RecapSegment> parts, double size, uint color, FontWeight weight, FontWeight strong, bool bar,
        double opacity = 1)
    {
        var block = Text("", size, color, weight, opacity: opacity);
        block.TextWrapping = TextWrapping.Wrap;
        var at = 0;
        foreach (var part in parts)
        {
            var run = new Run { Text = part.Text, FontWeight = part.Strong ? strong : weight };
            if (part.Strong)
            {
                run.Foreground = Brush(color);
            }
            block.Inlines.Add(run);
            if (part.Strong && bar)
            {
                var lit = new TextHighlighter { Background = Brush(Lime), Foreground = Brush(Ink) };
                lit.Ranges.Add(new TextRange { StartIndex = at, Length = part.Text.Length });
                block.TextHighlighters.Add(lit);
            }
            at += part.Text.Length;
        }
        return block;
    }

    public static Border Box(
        UIElement? child, uint fill, double radius, Thickness padding = default, uint? stroke = null,
        double line = 1, double opacity = 1) => new()
    {
        Child = child,
        Background = Brush(fill, opacity),
        CornerRadius = new CornerRadius(radius),
        Padding = padding,
        BorderBrush = stroke is { } edge && edge != fill ? Brush(edge) : null,
        BorderThickness = new Thickness(stroke is null || stroke == fill ? 0 : line),
    };

    /// <summary>A block of a size, filled.</summary>
    public static Rectangle Block(double width, double height, uint fill, double radius = 0, double opacity = 1) => new()
    {
        Width = width,
        Height = height,
        RadiusX = Math.Min(radius, Math.Min(width, height) / 2),
        RadiusY = Math.Min(radius, Math.Min(width, height) / 2),
        Fill = Brush(fill, opacity),
    };

    /// <summary>One that stretches to the width it is given.</summary>
    public static Border Strip(double height, uint fill, double radius = 0, double opacity = 1) =>
        new()
        {
            Height = height,
            Background = Brush(fill, opacity),
            CornerRadius = new CornerRadius(Math.Min(radius, height / 2)),
        };

    /// <summary>A dashed outline: something there is no figure for.</summary>
    public static Rectangle Dashed(double height, double radius, uint color = Rule, double width = double.NaN) => new()
    {
        Width = width,
        Height = height,
        RadiusX = radius,
        RadiusY = radius,
        Stroke = Brush(color),
        StrokeThickness = 1.5,
        StrokeDashArray = new DoubleCollection { 3, 2 },
    };

    public static Border Line(bool strong = false) => Strip(strong ? 2 : 1, strong ? Ink : Rule);

    /// <summary>A share of the width: a track and what of it is filled.</summary>
    public static Grid Share(
        double fraction, double height, uint fill, uint? track, double radius, double least = 0)
    {
        var share = Math.Clamp(fraction, 0, 1);
        var grid = new Grid { Height = height };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(share, GridUnitType.Star), MinWidth = share > 0 ? Math.Max(least, Math.Min(2 * radius, height)) : 0 });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1 - share, GridUnitType.Star) });
        if (track is { } ground)
        {
            var under = Strip(height, ground, radius);
            Grid.SetColumnSpan(under, 2);
            grid.Children.Add(under);
        }
        if (share > 0)
        {
            grid.Children.Add(Strip(height, fill, radius));
        }
        return grid;
    }

    /// <summary>Things beside each other. A width of 0 is as wide as the thing, a negative one a share of the
    /// rest, and any other that many pixels.</summary>
    public static Grid Across(double spacing, params (double Width, FrameworkElement? Element)[] items)
    {
        var grid = new Grid { ColumnSpacing = spacing };
        for (var at = 0; at < items.Length; at++)
        {
            var (width, element) = items[at];
            grid.ColumnDefinitions.Add(new ColumnDefinition
            {
                Width = width switch
                {
                    0 => GridLength.Auto,
                    < 0 => new GridLength(-width, GridUnitType.Star),
                    _ => new GridLength(width),
                },
            });
            if (element is not null)
            {
                Grid.SetColumn(element, at);
                grid.Children.Add(element);
            }
        }
        return grid;
    }

    /// <summary>Equal columns.</summary>
    public static Grid Even(double spacing, IEnumerable<FrameworkElement> items)
    {
        var grid = new Grid { ColumnSpacing = spacing };
        foreach (var item in items)
        {
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            Grid.SetColumn(item, grid.ColumnDefinitions.Count - 1);
            grid.Children.Add(item);
        }
        return grid;
    }

    public static StackPanel Down(double spacing, params UIElement?[] items)
    {
        var stack = new StackPanel { Spacing = spacing };
        foreach (var item in items)
        {
            if (item is not null)
            {
                stack.Children.Add(item);
            }
        }
        return stack;
    }

    /// <summary>Two ends of a line, the left one given the room.</summary>
    public static Grid Ends(FrameworkElement left, FrameworkElement? right, double spacing = 12)
    {
        left.HorizontalAlignment = HorizontalAlignment.Left;
        if (right is not null)
        {
            right.HorizontalAlignment = HorizontalAlignment.Right;
        }
        return Across(spacing, (-1, left), (0, right));
    }

    public static Geometry Outline(string outline) =>
        (Geometry)XamlBindingHelper.ConvertValue(typeof(Geometry), outline);

    private static Point At(double cx, double cy, double radius, double degrees) =>
        new(cx + radius * Math.Cos(degrees * Math.PI / 180), cy + radius * Math.Sin(degrees * Math.PI / 180));

    /// <summary>A stroked arc, clockwise from the right.</summary>
    public static Path Arc(
        double cx, double cy, double radius, double from, double to, uint color, double thickness, bool round)
    {
        var figure = new PathFigure { StartPoint = At(cx, cy, radius, from) };
        figure.Segments.Add(new ArcSegment
        {
            Point = At(cx, cy, radius, to),
            Size = new Size(radius, radius),
            SweepDirection = SweepDirection.Clockwise,
            IsLargeArc = to - from > 180,
        });
        var geometry = new PathGeometry();
        geometry.Figures.Add(figure);
        return new Path
        {
            Data = geometry,
            Stroke = Brush(color),
            StrokeThickness = thickness,
            StrokeStartLineCap = round ? PenLineCap.Round : PenLineCap.Flat,
            StrokeEndLineCap = round ? PenLineCap.Round : PenLineCap.Flat,
        };
    }

    /// <summary>A slice of a ring, filled.</summary>
    public static Path Wedge(double cx, double cy, double inner, double outer, double from, double to, uint color)
    {
        var figure = new PathFigure { StartPoint = At(cx, cy, inner, from), IsClosed = true };
        figure.Segments.Add(new LineSegment { Point = At(cx, cy, outer, from) });
        figure.Segments.Add(new ArcSegment
        {
            Point = At(cx, cy, outer, to),
            Size = new Size(outer, outer),
            SweepDirection = SweepDirection.Clockwise,
        });
        figure.Segments.Add(new LineSegment { Point = At(cx, cy, inner, to) });
        figure.Segments.Add(new ArcSegment
        {
            Point = At(cx, cy, inner, from),
            Size = new Size(inner, inner),
            SweepDirection = SweepDirection.Counterclockwise,
        });
        var geometry = new PathGeometry();
        geometry.Figures.Add(figure);
        return new Path { Data = geometry, Fill = Brush(color) };
    }

    /// <summary>A straight stroke out of a centre; 0 degrees is to the right.</summary>
    public static Line Spoke(
        double cx, double cy, double from, double to, double degrees, uint color, double thickness, bool round,
        double opacity = 1)
    {
        var start = At(cx, cy, from, degrees);
        var end = At(cx, cy, to, degrees);
        return new Line
        {
            X1 = start.X,
            Y1 = start.Y,
            X2 = end.X,
            Y2 = end.Y,
            Stroke = Brush(color, opacity),
            StrokeThickness = thickness,
            StrokeStartLineCap = round ? PenLineCap.Round : PenLineCap.Flat,
            StrokeEndLineCap = round ? PenLineCap.Round : PenLineCap.Flat,
        };
    }

    /// <summary>A circle about a point, filled or stroked.</summary>
    public static void Circle(Canvas canvas, double x, double y, double radius, uint? fill, uint? stroke,
        double thickness = 1, double opacity = 1)
    {
        var circle = new Ellipse
        {
            Width = radius * 2,
            Height = radius * 2,
            Fill = fill is { } inside ? Brush(inside, opacity) : null,
            Stroke = stroke is { } edge ? Brush(edge, opacity) : null,
            StrokeThickness = stroke is null ? 0 : thickness,
        };
        Put(canvas, circle, x - radius, y - radius);
    }

    /// <summary>Items stacked over the height of the card. A gap above 0 is room that grows and is at least
    /// that high: empty for a null item, and otherwise filled by it.</summary>
    public static Grid Column(params (UIElement? Element, double Gap)[] items)
    {
        var grid = new Grid();
        foreach (var (element, gap) in items)
        {
            grid.RowDefinitions.Add(element is null || gap > 0
                ? new RowDefinition { Height = new GridLength(1, GridUnitType.Star), MinHeight = gap }
                : new RowDefinition { Height = GridLength.Auto });
            if (element is FrameworkElement drawn)
            {
                Grid.SetRow(drawn, grid.RowDefinitions.Count - 1);
                grid.Children.Add(drawn);
            }
        }
        return grid;
    }

    public static void Put(Canvas canvas, FrameworkElement element, double left, double top)
    {
        Canvas.SetLeft(element, left);
        Canvas.SetTop(element, top);
        canvas.Children.Add(element);
    }

    /// <summary>A text centred on a point of a canvas.</summary>
    public static void Centre(Canvas canvas, TextBlock text, double x, double y)
    {
        var holder = new Grid { Width = 80, Height = 40 };
        text.HorizontalAlignment = HorizontalAlignment.Center;
        text.VerticalAlignment = VerticalAlignment.Center;
        holder.Children.Add(text);
        Put(canvas, holder, x - 40, y - 20);
    }

    /// <summary>A large number with its unit set smaller beside it, on one baseline, cut to the height of the
    /// digits.</summary>
    public static Grid Figure(
        RecapNumber figure, double size, double unit, uint color = Ink, FontWeight? weight = null,
        FontWeight? unitWeight = null, int tracking = -50, double gap = 8)
    {
        var number = Text(figure.Number, size, color, weight ?? Bold, tracking: tracking);
        number.TextLineBounds = TextLineBounds.Tight;
        // Room for the last letter, which tracking would otherwise cut.
        number.Padding = new Thickness(0, 0, size * -tracking / 1000, 0);
        number.VerticalAlignment = VerticalAlignment.Bottom;
        TextBlock? beside = null;
        if (figure.Unit.Length > 0)
        {
            beside = Text(figure.Unit, unit, color, unitWeight ?? Black);
            beside.TextLineBounds = TextLineBounds.Tight;
            beside.VerticalAlignment = VerticalAlignment.Bottom;
            beside.Margin = new Thickness(0, -unit * 0.8, 0, 0);
        }
        var line = Across(beside is null ? 0 : gap, (0, number), (0, beside));
        line.HorizontalAlignment = HorizontalAlignment.Left;
        line.VerticalAlignment = VerticalAlignment.Bottom;
        return line;
    }

    /// <summary>A capsule round one line of text. Its height is set, so that the ends are half of it.</summary>
    /// <param name="size">The size of the text.</param>
    public static Border Pill(FrameworkElement child, uint fill, double size, double across, double down)
    {
        var height = Math.Ceiling(size * 1.4) + 2 * down;
        child.VerticalAlignment = VerticalAlignment.Center;
        var pill = Box(child, fill, height / 2, new Thickness(across, 0, across, 0));
        pill.Height = height;
        pill.HorizontalAlignment = HorizontalAlignment.Left;
        pill.VerticalAlignment = VerticalAlignment.Bottom;
        return pill;
    }

    /// <summary>The Pulse mark on its ink tile, from AppIcon/pulse-mark.svg.</summary>
    public static Border Mark(double side)
    {
        var area = new Canvas { Width = 480, Height = 656 };
        void Stroke(string outline, uint color)
        {
            var path = new Path
            {
                Data = Outline(outline),
                Stroke = Brush(color),
                StrokeThickness = 100,
                StrokeStartLineCap = PenLineCap.Round,
                StrokeEndLineCap = PenLineCap.Round,
                StrokeLineJoin = PenLineJoin.Round,
                RenderTransform = new TranslateTransform { X = -292, Y = -184 },
            };
            area.Children.Add(path);
        }
        Stroke("M 352,780 L 352,244", Paper);
        Stroke("M 352,244 L 562,244 A 150,150 0 0 1 562,544 L 530,544", Lime);
        var drawn = new Viewbox { Width = side * 28 / 46, Height = side * 34 / 46, Child = area };
        var tile = Box(drawn, Ink, side * 12 / 46);
        tile.Width = side;
        tile.Height = side;
        return tile;
    }

    /// <summary>A moon for the night owl, a sun for everyone else.</summary>
    public static FrameworkElement Persona(string persona, double side, uint color = Lime)
    {
        var outline = persona == "nightOwl"
            ? "M 14,1.5 A 11,11 0 1 0 22.5,17 A 9,9 0 0 1 14,1.5 Z"
            : "M 12,7 A 5,5 0 1 1 11.99,7 Z M 11,0 h2 v4 h-2 Z M 11,20 h2 v4 h-2 Z M 0,11 h4 v2 h-4 Z "
                + "M 20,11 h4 v2 h-4 Z M 2.8,4.2 L 4.2,2.8 L 7,5.6 L 5.6,7 Z M 17,18.4 L 18.4,17 L 21.2,19.8 "
                + "L 19.8,21.2 Z M 2.8,19.8 L 5.6,17 L 7,18.4 L 4.2,21.2 Z M 17,5.6 L 19.8,2.8 L 21.2,4.2 "
                + "L 18.4,7 Z";
        return Icon(outline, 24, side, color);
    }

    public static FrameworkElement Flame(double side) => Icon(
        "M 12,1 C 13,6 19,8.5 19,16 A 7,7 0 0 1 5,16 C 5,12.4 7,10.4 8.4,9 C 8.6,11.4 9.7,12.8 11,13.4 "
            + "C 10,9 10.5,4.5 12,1 Z", 28, side, Ink);

    private static FrameworkElement Icon(string outline, double box, double side, uint color)
    {
        var area = new Canvas { Width = 24, Height = box };
        area.Children.Add(new Path { Data = Outline(outline), Fill = Brush(color) });
        return new Viewbox { Width = side, Height = side, Child = area };
    }

    /// <summary>The four times of day: night, sunrise, day and sunset.</summary>
    public static FrameworkElement DayGlyph(int quarter, double side, uint color)
    {
        var outline = quarter switch
        {
            0 => "M 14,4 A 8.5,8.5 0 1 0 20,14 A 8.5,8.5 0 0 1 14,4 Z",
            1 => "M 4,18 L 20,18 M 7,18 A 5,5 0 0 1 17,18 M 12,5 L 12,8 M 5.6,9.6 L 7.4,11.4 M 18.4,9.6 L 16.6,11.4",
            2 => "M 16,12 A 4,4 0 1 1 8,12 A 4,4 0 1 1 16,12 M 12,2 L 12,4.5 M 12,19.5 L 12,22 M 2,12 L 4.5,12 "
                + "M 19.5,12 L 22,12 M 4.9,4.9 L 6.7,6.7 M 17.3,17.3 L 19.1,19.1 M 4.9,19.1 L 6.7,17.3 M 17.3,6.7 L 19.1,4.9",
            _ => "M 4,18 L 20,18 M 7,18 A 5,5 0 0 1 17,18 M 12,12 L 12,9 M 9.5,10.5 L 12,13 L 14.5,10.5",
        };
        var area = new Canvas { Width = 24, Height = 24 };
        area.Children.Add(new Path
        {
            Data = Outline(outline),
            Stroke = Brush(color),
            StrokeThickness = 2,
            StrokeStartLineCap = PenLineCap.Round,
            StrokeEndLineCap = PenLineCap.Round,
            StrokeLineJoin = PenLineJoin.Round,
        });
        return new Viewbox { Width = side, Height = side, Child = area };
    }

    /// <summary>A brand's mark in one colour, or the first letter of a name that has none.</summary>
    public static FrameworkElement Glyph(string icon, string letter, double side, uint color)
    {
        if (icon.Length > 0)
        {
            return Marks.Draw(icon, side, Brush(color));
        }
        var text = Text(letter, side * 0.8, color, Semibold);
        text.HorizontalAlignment = HorizontalAlignment.Center;
        text.VerticalAlignment = VerticalAlignment.Center;
        var square = new Grid { Width = side, Height = side };
        square.Children.Add(text);
        return square;
    }
}

/// <summary>Gives its one child the room there is. A child that needs more height is drawn smaller as a
/// whole, so that nothing is cut off in any language or font.</summary>
internal sealed partial class Shrink : Panel
{
    private double scale = 1;

    public Shrink(FrameworkElement child) => Children.Add(child);

    protected override Size MeasureOverride(Size available)
    {
        var child = Children[0];
        child.Measure(new Size(available.Width, double.PositiveInfinity));
        var needed = child.DesiredSize.Height;
        if (double.IsInfinity(available.Height) || double.IsInfinity(available.Width))
        {
            return child.DesiredSize;
        }
        scale = needed > available.Height ? available.Height / needed : 1;
        child.Measure(new Size(available.Width / scale, available.Height / scale));
        return available;
    }

    protected override Size ArrangeOverride(Size final)
    {
        var child = Children[0];
        child.RenderTransform = new ScaleTransform { ScaleX = scale, ScaleY = scale };
        child.Arrange(new Rect(0, 0, final.Width / scale, final.Height / scale));
        return final;
    }
}

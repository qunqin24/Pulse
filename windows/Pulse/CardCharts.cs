using System;
using System.Collections.Generic;
using System.Windows;
using System.Windows.Media;

namespace Pulse;

/// <summary>An account's use over time, small (Sources/Pulse/Panel/QuotaCurvePlot.swift).</summary>
internal sealed class Curve : FrameworkElement
{
    private const double Line = 1.5;
    /// <summary>Room for the dot at the end, which would be cut off at the edge.</summary>
    private const double Inset = Line * 2.2;

    private readonly List<List<double[]>> lines;
    private readonly Brush colour;
    private readonly Brush grid;

    public Curve(List<List<double[]>> lines, Brush colour, Brush grid)
    {
        this.lines = lines;
        this.colour = colour;
        this.grid = grid;
        Height = 36;
    }

    private Point Place(double[] point) => new(
        Inset + point[0] * Math.Max(ActualWidth - 2 * Inset, 1),
        Inset + (1 - point[1]) * Math.Max(ActualHeight - 2 * Inset, 1));

    protected override void OnRender(DrawingContext drawing)
    {
        var rule = new Pen(grid, 1);
        foreach (var level in new[] { 0, 0.5, 1 })
        {
            var y = Place(new[] { 0, level }).Y;
            drawing.DrawLine(rule, new Point(0, y), new Point(ActualWidth, y));
        }
        var pen = new Pen(colour, Line)
        {
            StartLineCap = PenLineCap.Round,
            EndLineCap = PenLineCap.Round,
            LineJoin = PenLineJoin.Round,
        };
        foreach (var line in lines)
        {
            if (line.Count == 1)
            {
                drawing.DrawEllipse(colour, null, Place(line[0]), Line, Line);
            }
            if (line.Count < 2)
            {
                continue;
            }
            var path = new StreamGeometry();
            using (var draw = path.Open())
            {
                draw.BeginFigure(Place(line[0]), false, false);
                for (var index = 1; index < line.Count; index++)
                {
                    draw.LineTo(Place(line[index]), true, true);
                }
            }
            path.Freeze();
            drawing.DrawGeometry(null, pen, path);
        }
        if (lines.Count > 0 && lines[^1].Count > 0)
        {
            drawing.DrawEllipse(colour, null, Place(lines[^1][^1]), Line * 1.3, Line * 1.3);
        }
    }
}

/// <summary>One bar split between a provider's products. What nobody used stays empty.</summary>
internal sealed class Portions : FrameworkElement
{
    private static readonly (string Light, string Dark)[] Colours =
    {
        ("#2370CD", "#338CED"), ("#EC8BBF", "#DC659F"), ("#7B52D6", "#8D66E8"), ("#45AFD3", "#3AA8CC"),
    };

    private readonly List<ShareRow> rows;
    private readonly Theme theme;

    public Portions(List<ShareRow> rows, Theme theme)
    {
        this.rows = rows;
        this.theme = theme;
        Height = 6;
    }

    public static Brush Colour(int index, Theme theme)
    {
        if (SystemParameters.HighContrast)
        {
            return theme.Primary;
        }
        var (light, dark) = Colours[index % Colours.Length];
        var brush = new SolidColorBrush((Color)ColorConverter.ConvertFromString(theme.Dark ? dark : light));
        brush.Freeze();
        return brush;
    }

    protected override void OnRender(DrawingContext drawing)
    {
        const double gap = 1.5;
        var round = ActualHeight / 2;
        var whole = new Rect(0, 0, ActualWidth, ActualHeight);
        drawing.PushClip(new RectangleGeometry(whole, round, round));
        drawing.DrawRectangle(theme.Track, null, whole);
        var left = 0.0;
        for (var index = 0; index < rows.Count; index++)
        {
            var wide = rows[index].Fraction * ActualWidth;
            drawing.DrawRectangle(Colour(index, theme), null, new Rect(left, 0, Math.Max(wide - gap, 1), ActualHeight));
            left += wide;
        }
        drawing.Pop();
    }
}

using System;
using System.Linq;
using System.Windows;
using System.Windows.Media;

namespace Pulse;

/// <summary>
/// The rail's surface, from the sliver at the edge of the screen to the whole rail (DockBerthShape on
/// the Mac). It is one shape whose size and outline change, so that the rail is seen to grow out of the
/// sliver and to shrink back into it. Laid out at the rail's full size whatever it draws.
/// </summary>
internal sealed class Berth : FrameworkElement
{
    public const double SliverThick = 6;
    public const double SliverLength = 96;

    private static readonly Point[] Quarter = Turn();

    /// <summary>0 is the sliver, 1 the whole rail.</summary>
    public static readonly DependencyProperty OpennessProperty = DependencyProperty.Register(
        "Openness", typeof(double), typeof(Berth),
        new FrameworkPropertyMetadata(1.0, FrameworkPropertyMetadataOptions.AffectsRender));

    private Laid? laid;
    private Brush? fill;
    private Pen? rim;
    private Brush? alert;

    public void Tell(Laid now, Theme theme)
    {
        laid = now;
        fill = Card.Fill(theme);
        rim = Card.Rim(theme);
        Width = now.Width;
        Height = now.Height;
        InvalidateVisual();
    }

    /// <summary>The colour of the sliver, when a limit is near its end. It goes as the rail opens.</summary>
    public void Warn(Brush? colour)
    {
        if (alert != colour)
        {
            alert = colour;
            InvalidateVisual();
        }
    }

    protected override void OnRender(DrawingContext drawing)
    {
        if (laid is not { } now)
        {
            return;
        }
        // A spring goes a little past its end, where the window has no room.
        var open = now.Docked ? Math.Clamp((double)GetValue(OpennessProperty), 0, 1) : 1;
        var shape = now.Docked
            ? Docked(now, open)
            : new RectangleGeometry(new Rect(0, 0, now.Width, now.Height), now.Corner, now.Corner);
        drawing.PushClip(shape);
        drawing.DrawGeometry(fill, null, shape);
        if (alert is not null && open < 1)
        {
            drawing.PushOpacity(1 - open);
            drawing.DrawGeometry(alert, null, shape);
            drawing.Pop();
        }
        if (rim is not null)
        {
            drawing.DrawGeometry(null, rim, shape);
        }
        drawing.Pop();
    }

    private static Geometry Docked(Laid now, double open)
    {
        double Between(double sliver, double rail) => sliver + (rail - sliver) * open;
        var (whole, deep) = now.Lies ? (now.Width, now.Height) : (now.Height, now.Width);
        var length = Between(Math.Min(SliverLength, whole), whole);
        var thick = Between(SliverThick, deep);
        var flare = now.Flare * open;
        var corner = Math.Min(Between(SliverThick, now.Corner), Math.Min(thick, (length - flare * 2) / 2));
        // It must leave room for the corner, or the outline would cross itself.
        var reach = Math.Min(now.Reach * open, thick - corner);
        // Drawn for the right edge: x is how far out of the inner side, y how far along. The sliver lies
        // against the edge, in the middle of the rail.
        Point At(double x, double y)
        {
            x += deep - thick;
            y += (whole - length) / 2;
            return now.Edge switch
            {
                "left" => new Point(deep - x, y),
                "top" => new Point(y, deep - x),
                "bottom" => new Point(y, x),
                _ => new Point(x, y),
            };
        }
        // Two of the four are mirrored, which turns the corners the other way.
        var sweep = now.Edge is "left" or "bottom" ? SweepDirection.Clockwise : SweepDirection.Counterclockwise;
        var shape = new StreamGeometry();
        using (var path = shape.Open())
        {
            // Not closed: there is no line along the screen's own edge.
            path.BeginFigure(At(thick, 0), true, false);
            // Backwards along the first flare: from the edge of the screen to the body.
            foreach (var point in Enumerable.Reverse(Quarter))
            {
                path.LineTo(At(thick - reach + point.X * reach, flare - point.Y * flare), true, true);
            }
            path.LineTo(At(corner, flare), true, true);
            path.ArcTo(At(0, flare + corner), new Size(corner, corner), 0, false, sweep, true, true);
            path.LineTo(At(0, length - flare - corner), true, true);
            path.ArcTo(At(corner, length - flare), new Size(corner, corner), 0, false, sweep, true, true);
            foreach (var point in Quarter)
            {
                path.LineTo(At(thick - reach + point.X * reach, length - flare + point.Y * flare), true, true);
            }
        }
        shape.Freeze();
        return shape;
    }

    /// <summary>A quarter turn that eases in and out, in a square of one (DropletTether.unitTurn).</summary>
    private static Point[] Turn()
    {
        const int steps = 24;
        var points = new Point[steps + 1];
        double x = 0, y = 0;
        for (var step = 0; step < steps; step++)
        {
            var heading = Math.PI / 2 * (1 - Math.Cos(Math.PI * (step + 0.5) / steps)) / 2;
            x += Math.Cos(heading);
            y += Math.Sin(heading);
            points[step + 1] = new Point(x, y);
        }
        return points.Select(point => new Point(point.X / x, point.Y / y)).ToArray();
    }
}

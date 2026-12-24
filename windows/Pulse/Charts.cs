using System;
using System.Collections.Generic;
using System.Windows;
using System.Windows.Media;

namespace Pulse;

/// <summary>A small ring around an icon, for a row of the overview.</summary>
internal sealed class Gauge : FrameworkElement
{
    private const double Line = 3;

    private readonly double fraction;
    private readonly Pen track;
    private readonly Pen fill;

    public Gauge(double fraction, Brush fill, Brush track, double size)
    {
        this.fraction = Math.Clamp(fraction, 0, 1);
        this.track = new Pen(track, Line);
        this.fill = Dial.Round(fill, Line);
        Width = Height = size;
    }

    protected override void OnRender(DrawingContext drawing)
    {
        var centre = new Point(ActualWidth / 2, ActualHeight / 2);
        var radius = (Math.Min(ActualWidth, ActualHeight) - Line) / 2;
        drawing.DrawEllipse(null, track, centre, radius, radius);
        if (fraction >= 0.001)
        {
            drawing.DrawGeometry(null, fill, Dial.Part(centre, radius, fraction));
        }
    }
}

/// <summary>A bar for each day across the whole width, today at the right. The last few stand out.</summary>
internal sealed class DayBars : FrameworkElement
{
    private readonly List<double> days;
    private readonly int slots;
    private readonly int chosen;
    private readonly Brush fill;
    private readonly Brush quiet;

    public DayBars(List<double> days, int slots, int chosen, Brush fill, Brush quiet)
    {
        this.days = days;
        this.slots = Math.Max(slots, 1);
        this.chosen = chosen;
        this.fill = fill;
        this.quiet = quiet;
        Height = 60;
    }

    protected override void OnRender(DrawingContext drawing)
    {
        var scale = VisualTreeHelper.GetDpi(this).DpiScaleX;
        // Whole pixels, so that every bar is as sharp and as wide as the next.
        var step = Math.Max(Math.Floor(ActualWidth * scale / slots), 2) / scale;
        var wide = Math.Max(step - Math.Max(Math.Round(2 * scale), 1) / scale, 1 / scale);
        // The records may have begun more recently than the first of the slots.
        var left = Math.Floor((ActualWidth - slots * step + step - wide) / 2 * scale) / scale
            + Math.Max(slots - days.Count, 0) * step;
        for (var index = 0; index < days.Count; index++)
        {
            var share = days[index];
            // A day with any work keeps a visible stub, so that it does not look like a day off.
            var tall = share > 0 ? Math.Max(Math.Round(ActualHeight * Math.Min(share, 1) * scale) / scale, 4) : 2;
            var stands = share > 0 && index >= days.Count - chosen;
            var round = Math.Min(Math.Min(wide, tall) / 2, 3);
            drawing.DrawRoundedRectangle(
                stands ? fill : quiet, null, new Rect(left + index * step, ActualHeight - tall, wide, tall), round, round);
        }
    }
}

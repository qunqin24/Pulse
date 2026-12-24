using System;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Animation;

namespace Pulse;

/// <summary>
/// A short arc that goes round between a ring and its icon while the provider's own tool is answering
/// (UsageRingView.swift). There is no clock behind it while nothing works or nobody can see it.
/// </summary>
internal sealed class WorkingMark : FrameworkElement
{
    private const double Line = 2;
    private const double Length = 0.22;
    private const double Middle = Rail.RingSize / 2;
    private static readonly TimeSpan Round = TimeSpan.FromSeconds(1);

    private readonly RotateTransform turn = new(0, Middle, Middle);
    private readonly Pen pen;
    private double radius = 13;
    private bool on;

    public WorkingMark(Brush colour)
    {
        pen = new Pen(colour, Line) { StartLineCap = PenLineCap.Round, EndLineCap = PenLineCap.Round };
        RenderTransform = turn;
        Opacity = 0;
        IsHitTestVisible = false;
        IsVisibleChanged += (_, _) => Go();
    }

    /// <param name="works">Whether the tool is answering and the settings let it be shown.</param>
    /// <param name="inside">There is a second ring, which leaves less room.</param>
    public void Tell(bool works, bool inside)
    {
        var wide = inside ? 9.0 : 13.0;
        if (wide != radius)
        {
            radius = wide;
            InvalidateVisual();
        }
        // In a picture it stands still. With animations switched off in Windows there is nothing to turn.
        var wanted = works && (Motion.Still || SystemParameters.ClientAreaAnimation);
        if (wanted == on)
        {
            return;
        }
        on = wanted;
        if (on)
        {
            Go();
        }
        Motion.Ease(this, OpacityProperty, on ? 1 : 0, 200, () =>
        {
            if (!on)
            {
                Go();
            }
        });
    }

    private void Go()
    {
        if (!on || !IsVisible || Motion.Still)
        {
            turn.BeginAnimation(RotateTransform.AngleProperty, null);
            return;
        }
        // Thirty frames a second, since a transparent window is drawn whole each time.
        var round = new DoubleAnimation(0, 360, Round) { RepeatBehavior = RepeatBehavior.Forever };
        Timeline.SetDesiredFrameRate(round, 30);
        turn.BeginAnimation(RotateTransform.AngleProperty, round);
    }

    protected override void OnRender(DrawingContext drawing)
    {
        const double angle = 2 * Math.PI * Length;
        var shape = new StreamGeometry();
        using (var path = shape.Open())
        {
            path.BeginFigure(new Point(Middle, Middle - radius), false, false);
            path.ArcTo(
                new Point(Middle + radius * Math.Sin(angle), Middle - radius * Math.Cos(angle)),
                new Size(radius, radius), 0, false, SweepDirection.Clockwise, true, false);
        }
        shape.Freeze();
        drawing.DrawGeometry(null, pen, shape);
    }
}

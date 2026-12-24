using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Text.Json;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Markup;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Shapes;
using Drawing = System.Drawing;

namespace Pulse;

/// <summary>
/// The card beside a ring (Sources/Pulse/Panel/UsageDetailCard.swift). It has a window of its own, so
/// that opening it changes nothing about the rings' window.
/// </summary>
internal sealed class Card : Window
{
    private const double Wide = 288;
    private const double Inside = 18;
    private const double Corner = 20;
    private const double Pointer = 18;
    private const double PointerHeight = 40;
    private const double Gap = 6;

    private readonly Bubble bubble = new();
    private readonly TranslateTransform place = new();
    private readonly RectangleGeometry inside = new();
    private readonly ScaleTransform size = new();
    private readonly TranslateTransform slide = new();
    private readonly Grid root = new();
    private readonly Grid frame = new();
    private readonly ScaleTransform whole = new();
    private readonly ContentControl holder = new() { Focusable = false };
    private readonly ScrollViewer scroll;
    private string drawn = "";
    private string account = "";
    private Int32Rect at;
    private bool going;

    /// <summary>The card and the gap to the rings, in pixels: the pointer may be anywhere in it.</summary>
    public Int32Rect Reach { get; private set; }

    /// <summary>The card within its window, which is as tall as the screen.</summary>
    public Rect Shown { get; private set; }

    public Card()
    {
        Title = "Pulse";
        WindowStyle = WindowStyle.None;
        ResizeMode = ResizeMode.NoResize;
        AllowsTransparency = true;
        Background = Brushes.Transparent;
        ShowInTaskbar = false;
        ShowActivated = false;
        Focusable = false;
        Topmost = true;
        WindowStartupLocation = WindowStartupLocation.Manual;
        scroll = new ScrollViewer
        {
            Content = holder,
            VerticalScrollBarVisibility = ScrollBarVisibility.Hidden,
            VerticalAlignment = VerticalAlignment.Top,
            Focusable = false,
            RenderTransform = place,
            Clip = inside,
        };
        // The text goes with the outline, and nothing of it is seen outside while the outline grows.
        bubble.Moved = () =>
        {
            place.Y = bubble.Top;
            inside.Rect = new Rect(0, 0, Wide, Math.Max(bubble.Tall, 0));
        };
        root.RenderTransform = new TransformGroup { Children = { size, slide } };
        root.Children.Add(bubble);
        root.Children.Add(scroll);
        // Everything inside is measured at the usual size.
        frame.LayoutTransform = whole;
        frame.Children.Add(root);
        Content = frame;
        Native.NeverActivate(this);
    }

    private static readonly Brush Light = Frozen(new SolidColorBrush(Color.FromRgb(0xF7, 0xF7, 0xF7)));

    private static Brush Frozen(Brush brush)
    {
        brush.Freeze();
        return brush;
    }

    /// <summary>The surface of the rings and the card (PanelSurface.swift).</summary>
    public static Brush Fill(Theme theme) =>
        SystemParameters.HighContrast ? theme.Surface : theme.Dark ? Brushes.Black : Light;

    /// <summary>A light surface has an edge, or it would be a hole in a white page. Only its inner half is seen.</summary>
    public static Pen? Rim(Theme theme) =>
        theme.Dark && !SystemParameters.HighContrast ? null : new Pen(theme.Edge, 2);

    /// <param name="scale">Pixels to a unit of the card, whose size the user can choose.</param>
    /// <param name="edge">Where the rings begin, in pixels.</param>
    /// <param name="ring">The height of the ring's middle, in pixels.</param>
    public void Show(Picture told, Account wanted, bool left, int edge, int ring, Drawing.Rectangle area, double scale)
    {
        var theme = Theme.Of(!told.Rail.Light);
        var enlarged = told.Rail.Size;
        whole.ScaleX = whole.ScaleY = enlarged;
        var content = $"{told.Language} {told.Font} {scale} {SystemParameters.HighContrast} {told.Rail.Light} {told.Rail.Segmented} " + JsonSerializer.Serialize(wanted with { Refreshing = false });
        if (content != drawn)
        {
            drawn = content;
            Parts.Write(this, told, scale / enlarged, enlarged);
            holder.Content = new Leaf(theme, scale, told.Rail.Segmented).Build(wanted);
        }
        var other = account != wanted.Id;
        if (other)
        {
            account = wanted.Id;
            scroll.ScrollToTop();
        }

        holder.Measure(new Size(Wide, double.PositiveInfinity));
        var height = Math.Min(Math.Ceiling(holder.DesiredSize.Height), area.Height / scale - 16);
        var tall = (int)Math.Round(height * scale);
        var wide = (int)Math.Round((Wide + Pointer) * scale);
        var gap = (int)Math.Round(Gap * scale);
        var margin = (int)Math.Round(8 * scale);
        var top = Math.Clamp(ring - tall / 2, area.Top + margin, Math.Max(area.Top + margin, area.Bottom - margin - tall));
        Reach = new Int32Rect(left ? edge : edge - gap - wide, top, wide + gap, tall);

        scroll.Width = Wide;
        scroll.Height = height;
        scroll.HorizontalAlignment = left ? HorizontalAlignment.Right : HorizontalAlignment.Left;
        var from = (top - area.Top) / scale;
        var tip = (ring - area.Top) / scale;
        Shown = new Rect(0, from * enlarged, (Wide + Pointer) * enlarged, height * enlarged);
        bubble.Dress(Fill(theme), Rim(theme), left);

        // As tall as the screen, so that going from ring to ring moves the drawing and never the window.
        // What is transparent lets clicks through.
        var window = new Int32Rect(left ? edge + gap : edge - gap - wide, area.Top, wide, area.Height);
        var appears = !IsVisible || going;
        going = false;
        if (window != at || !IsVisible)
        {
            at = window;
            Native.Place(this, window);
        }
        if (!appears)
        {
            bubble.Go(from, height, tip);
            if (other)
            {
                Motion.Put(holder, OpacityProperty, 0.25);
                Motion.Ease(holder, OpacityProperty, 1, 120);
            }
            return;
        }
        bubble.Put(from, height, tip);
        Motion.Put(holder, OpacityProperty, 1);
        size.CenterX = left ? 0 : Wide + Pointer;
        size.CenterY = tip;
        if (!IsVisible)
        {
            Away(left);
            Show();
            Native.Place(this, window);
        }
        Motion.Ease(root, OpacityProperty, 1, 120);
        Motion.Spring(size, ScaleTransform.ScaleXProperty, 1, 0.28, 0.84);
        Motion.Spring(size, ScaleTransform.ScaleYProperty, 1, 0.28, 0.84);
        Motion.Spring(slide, TranslateTransform.XProperty, 0, 0.28, 0.84);
    }

    /// <summary>Smaller and nearer to its ring, where it comes from.</summary>
    private void Away(bool left)
    {
        Motion.Put(root, OpacityProperty, 0);
        Motion.Put(size, ScaleTransform.ScaleXProperty, 0.88);
        Motion.Put(size, ScaleTransform.ScaleYProperty, 0.88);
        Motion.Put(slide, TranslateTransform.XProperty, left ? -10 : 10);
    }

    public void Leave()
    {
        if (!IsVisible || going)
        {
            return;
        }
        going = true;
        Motion.Ease(size, ScaleTransform.ScaleXProperty, 0.94, 110);
        Motion.Ease(size, ScaleTransform.ScaleYProperty, 0.94, 110);
        Motion.Ease(root, OpacityProperty, 0, 110, () =>
        {
            // It may have been wanted again since.
            if (going)
            {
                going = false;
                Hide();
            }
        });
    }

    /// <summary>A rounded card with a tail that leans towards the ring (UsageBubbleShape on the Mac).</summary>
    public static Geometry Outline(double height, double ring, bool left)
    {
        var half = Math.Min(PointerHeight / 2, Math.Max(height / 2 - Corner, 0));
        var inset = Corner + half;
        var centre = Math.Clamp(ring, inset, Math.Max(height - inset, inset));
        var tip = Math.Clamp(ring, centre - half, centre + half);
        var from = left ? Pointer : Wide;
        var to = left ? 0 : Wide + Pointer;
        var reach = to - from;
        var tail = new StreamGeometry { FillRule = FillRule.Nonzero };
        using (var path = tail.Open())
        {
            // From just inside the card, so that no seam shows.
            path.BeginFigure(new Point(from - reach * 0.08, centre - half), true, true);
            path.LineTo(new Point(from, centre - half), true, true);
            path.BezierTo(
                new Point(from, centre - half * 0.5), new Point(from + reach * 0.55, tip - half * 0.22), new Point(to, tip), true, true);
            path.BezierTo(
                new Point(from + reach * 0.55, tip + half * 0.22), new Point(from, centre + half * 0.5), new Point(from, centre + half), true, true);
            path.LineTo(new Point(from - reach * 0.08, centre + half), true, true);
        }
        var body = new RectangleGeometry(new Rect(left ? Pointer : 0, 0, Wide, height), Corner, Corner);
        var shape = new CombinedGeometry(GeometryCombineMode.Union, body, tail);
        shape.Freeze();
        return shape;
    }

    protected override void OnClosing(CancelEventArgs closing)
    {
        closing.Cancel = !Application.Current.Dispatcher.HasShutdownStarted;
        base.OnClosing(closing);
    }

    /// <summary>What is written on the card.</summary>
    private sealed class Leaf
    {
        private readonly Theme theme;
        private readonly double scale;
        private readonly bool segmented;

        public Leaf(Theme theme, double scale, bool segmented)
        {
            this.theme = theme;
            this.scale = scale;
            this.segmented = segmented;
        }

        public UIElement Build(Account account)
        {
            var parts = new StackPanel { Width = Wide - 2 * Inside, Margin = new Thickness(Inside) };
            parts.Children.Add(Header(account));
            if (account.Message is { } message)
            {
                parts.Children.Add(Below(Wrapped(message), 12));
            }
            foreach (var limit in account.Limits)
            {
                parts.Children.Add(Below(Row(limit), 13));
            }
            if (account.Curve is { } curve)
            {
                parts.Children.Add(Below(Trace(curve), 14));
            }
            if (account.Share is { } share)
            {
                parts.Children.Add(Below(Split(share), 14));
            }
            foreach (var credit in account.Credits)
            {
                parts.Children.Add(Below(Panel.Line(Quiet(credit.Title), Said(credit.Text)), credit == account.Credits[0] ? 13 : 6));
            }
            if (account.Balance is { } balance)
            {
                parts.Children.Add(Below(Panel.Line(Quiet(balance.Title), Said(balance.Text)), 13));
            }
            if (account.History is { } history)
            {
                parts.Children.Add(Below(new Border { Height = 1, Background = theme.Edge }, 14));
                foreach (var part in Past(history))
                {
                    parts.Children.Add(Below(part, 9));
                }
            }
            return parts;
        }

        private UIElement Header(Account account)
        {
            var words = new StackPanel();
            words.Children.Add(Panel.Line(
                Text(account.Title, 15, theme.Primary, FontWeights.SemiBold),
                account.Plan is { } plan ? Text(plan, 12, theme.Secondary) : null));
            if (account.Updated is { } updated)
            {
                words.Children.Add(Below(Text(updated, 12, theme.Secondary), 2));
            }
            return Panel.Beside(new Mark(account.Icon, 16, theme.Primary), words);
        }

        private FrameworkElement Row(Limit limit)
        {
            var row = new StackPanel();
            row.Children.Add(Panel.Line(Said(limit.Name), limit.Amount is { } amount ? Text(amount, 12, theme.Secondary) : null));
            var tone = theme.Tone(limit.Tone);
            row.Children.Add(Below(
                segmented
                    ? new Ticks(limit.Fraction, tone, theme.Track, scale)
                    : new Bar(limit.Fraction, tone, theme.Track) { Height = 6 },
                5));
            row.Children.Add(Below(Panel.Line(
                Text(limit.Used, 13, limit.Tone == "spent" ? theme.Alert : theme.Primary, FontWeights.SemiBold),
                Quiet(limit.Reset)), 5));
            if (limit.Forecast is { } forecast)
            {
                row.Children.Add(Below(Text(forecast.Text, 12, forecast.Warns ? theme.Tone("warning") : theme.Secondary), 4));
            }
            if (limit.Value is { } value)
            {
                row.Children.Add(Below(Wrapped(value), 4));
            }
            return row;
        }

        private StackPanel Trace(CardCurve curve)
        {
            var trace = new StackPanel();
            trace.Children.Add(Text(curve.Title, 12, theme.Secondary, FontWeights.SemiBold));
            if (curve.Message is { } message)
            {
                trace.Children.Add(Below(Text(message, 12, theme.Secondary), 6));
                return trace;
            }
            var chart = new Curve(curve.Lines, theme.Tone(curve.Tone), theme.Edge);
            AutomationProperties.SetName(chart, curve.Spoken);
            trace.Children.Add(Below(chart, 6));
            trace.Children.Add(Below(
                Panel.Line(Text(curve.From, 12, theme.Secondary), Text(curve.Until, 12, theme.Secondary)), 3));
            return trace;
        }

        private StackPanel Split(Share share)
        {
            var split = new StackPanel();
            split.Children.Add(Text(share.Title, 12, theme.Secondary, FontWeights.SemiBold));
            split.Children.Add(Below(new Portions(share.Rows, theme), 7));
            for (var index = 0; index < share.Rows.Count; index++)
            {
                var row = share.Rows[index];
                var spot = new Ellipse { Width = 7, Height = 7, Fill = Portions.Colour(index, theme) };
                var named = Panel.Beside(spot, Quiet(row.Name));
                spot.Margin = new Thickness(0, 6, 8, 0);
                split.Children.Add(Below(Panel.Line(named, Said(row.Percent)), index == 0 ? 7 : 4));
            }
            return split;
        }

        private IEnumerable<FrameworkElement> Past(History history)
        {
            yield return Text(history.Title, 12, theme.Secondary, FontWeights.SemiBold);
            if (history.Message is { } message)
            {
                yield return Wrapped(message);
                yield break;
            }
            // The user chooses which of these the card has.
            var figures = new UniformGrid { Rows = 1 };
            foreach (var figure in history.Figures)
            {
                var column = new StackPanel();
                column.Children.Add(Text(figure.Label, 12, theme.Secondary));
                column.Children.Add(Text(figure.Tokens, 16, theme.Primary, FontWeights.SemiBold));
                if (figure.Cost is { } cost)
                {
                    column.Children.Add(Text(cost, 12, theme.Secondary));
                }
                figures.Children.Add(column);
            }
            if (history.Figures.Count > 0)
            {
                yield return figures;
            }
            if (history.Slots > 0)
            {
                yield return new Days(history.Days, history.Slots, theme, scale);
            }
            foreach (var row in history.Rows)
            {
                var line = Panel.Line(Quiet(row.Label), row.Quiet ? Quiet(row.Value) : Said(row.Value));
                if (row.Note is not { } note)
                {
                    yield return line;
                    continue;
                }
                var both = new StackPanel();
                both.Children.Add(line);
                both.Children.Add(Below(Text(note, 12, theme.Secondary), 2));
                yield return both;
            }
        }

        private TextBlock Said(string text) => Text(text, 13, theme.Primary);

        private TextBlock Quiet(string text) => Text(text, 13, theme.Secondary);

        private TextBlock Wrapped(string text)
        {
            var block = Quiet(text);
            block.TextWrapping = TextWrapping.Wrap;
            block.TextTrimming = TextTrimming.None;
            return block;
        }

        private static TextBlock Text(string text, double size, Brush brush, FontWeight? weight = null) => new()
        {
            Text = text,
            FontSize = size,
            Foreground = brush,
            FontWeight = weight ?? FontWeights.Normal,
            TextTrimming = TextTrimming.CharacterEllipsis,
            VerticalAlignment = VerticalAlignment.Center,
        };

        private static FrameworkElement Below(FrameworkElement element, double space)
        {
            element.Margin = new Thickness(0, space, 0, 0);
            return element;
        }
    }
}

/// <summary>The card's outline, which slides and grows from one ring to the next.</summary>
internal sealed class Bubble : FrameworkElement
{
    private static readonly DependencyProperty TopProperty = Kept("Top");
    private static readonly DependencyProperty TallProperty = Kept("Tall");
    private static readonly DependencyProperty RingProperty = Kept("Ring");

    private Brush fill = Brushes.Black;
    private Pen? rim;
    private bool left;
    private (double Top, double Tall, double Ring) end;

    public Action? Moved { get; set; }

    public double Top => (double)GetValue(TopProperty);

    public double Tall => (double)GetValue(TallProperty);

    private double Ring => (double)GetValue(RingProperty);

    private static DependencyProperty Kept(string name) => DependencyProperty.Register(
        name,
        typeof(double),
        typeof(Bubble),
        new FrameworkPropertyMetadata(
            0.0, FrameworkPropertyMetadataOptions.AffectsRender, (bubble, _) => ((Bubble)bubble).Moved?.Invoke()));

    public void Dress(Brush fill, Pen? rim, bool left)
    {
        if (this.fill != fill || this.rim?.Brush != rim?.Brush || this.left != left)
        {
            this.fill = fill;
            this.rim = rim;
            this.left = left;
            InvalidateVisual();
        }
    }

    public void Put(double top, double tall, double ring)
    {
        end = (top, tall, ring);
        Motion.Put(this, TopProperty, top);
        Motion.Put(this, TallProperty, tall);
        Motion.Put(this, RingProperty, ring);
    }

    public void Go(double top, double tall, double ring)
    {
        if (end == (top, tall, ring))
        {
            // Told again on the way there.
            return;
        }
        end = (top, tall, ring);
        Motion.Spring(this, TopProperty, top, 0.28, 0.84);
        Motion.Spring(this, TallProperty, tall, 0.28, 0.84);
        Motion.Spring(this, RingProperty, ring, 0.28, 0.84);
    }

    protected override void OnRender(DrawingContext drawing)
    {
        if (Tall <= 0)
        {
            return;
        }
        drawing.PushTransform(new TranslateTransform(0, Top));
        var outline = Card.Outline(Tall, Ring - Top, left);
        drawing.PushClip(outline);
        drawing.DrawGeometry(fill, rim, outline);
        drawing.Pop();
        drawing.Pop();
    }
}

/// <summary>How much of a limit is used, in ticks (UsageBar on the Mac).</summary>
internal sealed class Ticks : FrameworkElement
{
    private readonly double fraction;
    private readonly Brush fill;
    private readonly Brush track;
    private readonly double scale;

    public Ticks(double fraction, Brush fill, Brush track, double scale)
    {
        this.fraction = Math.Clamp(fraction, 0, 1);
        this.fill = fill;
        this.track = track;
        this.scale = scale;
        Height = 12;
    }

    protected override void OnRender(DrawingContext drawing)
    {
        // Whole pixels, so that every tick is as sharp as the next.
        var tick = Math.Round(3 * scale) / scale;
        var gap = Math.Round(2 * scale) / scale;
        var count = Math.Max((int)((ActualWidth + gap) / (tick + gap)), 1);
        var lit = (int)Math.Round(fraction * count);
        // Any use shows, and only a full limit looks full.
        lit = fraction >= 1 ? count : Math.Min(fraction > 0 ? Math.Max(lit, 1) : 0, count - 1);
        for (var index = 0; index < count; index++)
        {
            var place = new Rect(index * (tick + gap), 0, tick, ActualHeight);
            drawing.DrawRoundedRectangle(index < lit ? fill : track, null, place, tick / 2, tick / 2);
        }
    }
}

/// <summary>A month of days, today's lit. The bars are as wide however few days are on record.</summary>
internal sealed class Days : FrameworkElement
{
    private readonly List<double> days;
    private readonly int slots;
    private readonly Theme theme;
    private readonly double scale;

    public Days(List<double> days, int slots, Theme theme, double scale)
    {
        this.days = days;
        this.slots = Math.Max(slots, 1);
        this.theme = theme;
        this.scale = scale;
        Height = 30;
    }

    protected override void OnRender(DrawingContext drawing)
    {
        var step = Math.Max(Math.Floor(ActualWidth * scale / slots), 2) / scale;
        var wide = Math.Max(Math.Round(step * scale * 0.7), 1) / scale;
        for (var index = 0; index < days.Count; index++)
        {
            var share = days[index];
            // A day with any work keeps a visible stub, so that it does not look like a day off.
            var tall = share > 0 ? Math.Max(ActualHeight * Math.Min(share, 1), wide) : 2 / scale;
            var brush = share <= 0 ? theme.Track : index == days.Count - 1 ? theme.Primary : theme.Past;
            var round = Math.Min(wide, tall) / 2;
            drawing.DrawRoundedRectangle(brush, null, new Rect(index * step, ActualHeight - tall, wide, tall), round, round);
        }
    }
}

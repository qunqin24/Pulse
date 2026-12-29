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
    public const double Pointer = 18;
    private const double PointerHeight = 40;
    private const double Gap = 6;
    /// <summary>How far the rows fade under the header, when there are more than fit.</summary>
    private const double Fade = 12;

    private readonly Bubble bubble = new();
    private readonly TranslateTransform place = new();
    private readonly RectangleGeometry inside = new();
    private readonly ScaleTransform size = new();
    private readonly TranslateTransform slide = new();
    private readonly Grid root = new();
    private readonly Grid frame = new();
    private readonly ScaleTransform whole = new();
    /// <summary>The header stays where it is while the rows below it move.</summary>
    private readonly ContentControl heading = new() { Focusable = false };
    private readonly ContentControl holder = new() { Focusable = false };
    private readonly ScrollViewer scroll;
    private readonly StackPanel page;
    private string drawn = "";
    private string account = "";
    private Int32Rect at;
    private bool going;
    /// <summary>It is kept out of screenshots, like the rings.</summary>
    private bool unseen;

    /// <summary>The card and the gap to the rings, in pixels: the pointer may be anywhere in it.</summary>
    public Area? Reach { get; private set; }

    /// <summary>The card within its window, which has room for it at every ring.</summary>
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
            Focusable = false,
        };
        scroll.ScrollChanged += (_, _) => FadeOut();
        page = new StackPanel
        {
            Width = Wide,
            VerticalAlignment = VerticalAlignment.Top,
            HorizontalAlignment = HorizontalAlignment.Left,
            RenderTransform = place,
            Clip = inside,
            Children = { heading, scroll },
        };
        // The text goes with the outline, and nothing of it is seen outside while the outline grows.
        bubble.Moved = () =>
        {
            (place.X, place.Y) = (bubble.Corner.X, bubble.Corner.Y);
            inside.Rect = new Rect(0, 0, Wide, Math.Max(bubble.Tall, 0));
        };
        root.RenderTransform = new TransformGroup { Children = { size, slide } };
        root.Children.Add(bubble);
        root.Children.Add(page);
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

    /// <param name="rail">Where the rings are.</param>
    /// <param name="ring">The middle of the ring along the rail, in pixels.</param>
    public void Show(Picture told, Account wanted, Laid rail, int ring)
    {
        // Pixels to a unit of the card, whose size the user can choose.
        var scale = rail.Scale;
        var theme = Theme.Of(!told.Rail.Light);
        var enlarged = told.Rail.Size;
        whole.ScaleX = whole.ScaleY = enlarged;
        var content = $"{told.Language} {told.Font} {scale} {SystemParameters.HighContrast} {told.Rail.Light} {told.Rail.Segmented} " + JsonSerializer.Serialize(wanted with { Refreshing = false });
        if (content != drawn)
        {
            drawn = content;
            Parts.Write(this, told, scale / enlarged);
            var leaf = new Leaf(theme, scale, enlarged, told.Rail.Segmented);
            heading.Content = leaf.Head(wanted);
            holder.Content = leaf.Rows(wanted);
        }
        Present(told, wanted.Id, rail, ring, scale, enlarged);
    }

    /// <summary>The card of a utility.</summary>
    public void Show(Picture told, ToolReading tool, Laid rail, int ring)
    {
        var scale = rail.Scale;
        var theme = Theme.Of(!told.Rail.Light);
        var enlarged = told.Rail.Size;
        whole.ScaleX = whole.ScaleY = enlarged;
        var content = $"{told.Language} {told.Font} {scale} {SystemParameters.HighContrast} {told.Rail.Light} " + JsonSerializer.Serialize(tool);
        if (content != drawn)
        {
            drawn = content;
            Parts.Write(this, told, scale / enlarged);
            var leaf = new Leaf(theme, scale, enlarged, told.Rail.Segmented);
            heading.Content = leaf.Head(tool);
            holder.Content = leaf.Rows(tool);
        }
        Present(told, "tool:" + tool.Id, rail, ring, scale, enlarged);
    }

    /// <summary>Puts what is drawn beside its ring.</summary>
    private void Present(Picture told, string key, Laid rail, int ring, double scale, double enlarged)
    {
        var theme = Theme.Of(!told.Rail.Light);
        var other = account != key;
        if (other)
        {
            account = key;
            scroll.ScrollToTop();
        }

        heading.Measure(new Size(Wide, double.PositiveInfinity));
        holder.Measure(new Size(Wide, double.PositiveInfinity));
        var head = heading.DesiredSize.Height;
        if (Placement.Card(rail, ring, Wide, Math.Ceiling(head + holder.DesiredSize.Height), Pointer, Gap) is not { } found)
        {
            return;
        }
        var height = found.Height;
        Reach = found.Reach;
        scroll.Height = Math.Max(height - head, 0);
        var sideways = rail.Edge is "left" or "right";
        var (from, tip) = (sideways ? found.Y : found.X, found.Tip);
        Shown = new Rect(
            (rail.Edge == "left" ? 0 : found.X) * enlarged,
            (rail.Edge == "top" ? 0 : found.Y) * enlarged,
            (Wide + (sideways ? Pointer : 0)) * enlarged,
            (height + (sideways ? 0 : Pointer)) * enlarged);
        bubble.Dress(Fill(theme), Rim(theme), rail.Edge, Wide, found.Window.Height / scale);

        // The window does not move from ring to ring. What is transparent lets clicks through.
        var window = found.Window.Pixels();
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
                Motion.Put(page, OpacityProperty, 0.25);
                Motion.Ease(page, OpacityProperty, 1, 120);
            }
            return;
        }
        bubble.Put(from, height, tip);
        Motion.Put(page, OpacityProperty, 1);
        size.CenterX = rail.Edge switch
        {
            "left" => 0,
            "right" => Wide + Pointer,
            _ => tip,
        };
        size.CenterY = rail.Edge switch
        {
            "top" => 0,
            "bottom" => found.Window.Height / scale,
            _ => tip,
        };
        if (!IsVisible)
        {
            Away(rail.Edge);
            Show();
            Native.Place(this, window);
        }
        if (told.Rail.HidesFromCapture != unseen && Native.KeepFromCapture(this, told.Rail.HidesFromCapture))
        {
            unseen = told.Rail.HidesFromCapture;
        }
        Motion.Ease(root, OpacityProperty, 1, 120);
        Motion.Spring(size, ScaleTransform.ScaleXProperty, 1, 0.28, 0.84);
        Motion.Spring(size, ScaleTransform.ScaleYProperty, 1, 0.28, 0.84);
        Motion.Spring(slide, TranslateTransform.XProperty, 0, 0.28, 0.84);
        Motion.Spring(slide, TranslateTransform.YProperty, 0, 0.28, 0.84);
    }

    /// <summary>Rows that go on below or above are not cut off but fade, which says that there are more.</summary>
    private void FadeOut()
    {
        var tall = scroll.ViewportHeight;
        var above = scroll.VerticalOffset > 0.5;
        var below = scroll.VerticalOffset < scroll.ScrollableHeight - 0.5;
        if (tall <= Fade + Inside || (!above && !below))
        {
            scroll.OpacityMask = null;
            return;
        }
        static Color Seen(bool fades) => fades ? Colors.Transparent : Colors.Black;
        scroll.OpacityMask = Frozen(new LinearGradientBrush
        {
            MappingMode = BrushMappingMode.Absolute,
            StartPoint = new Point(0, 0),
            EndPoint = new Point(0, tall),
            GradientStops =
            {
                new GradientStop(Seen(above), 0),
                new GradientStop(Colors.Black, Fade / tall),
                new GradientStop(Colors.Black, 1 - Inside / tall),
                new GradientStop(Seen(below), 1),
            },
        });
    }

    /// <summary>Smaller and nearer to its ring, where it comes from.</summary>
    private void Away(string edge)
    {
        Motion.Put(root, OpacityProperty, 0);
        Motion.Put(size, ScaleTransform.ScaleXProperty, 0.88);
        Motion.Put(size, ScaleTransform.ScaleYProperty, 0.88);
        Motion.Put(slide, TranslateTransform.XProperty, edge switch { "left" => -10, "right" => 10, _ => 0 });
        Motion.Put(slide, TranslateTransform.YProperty, edge switch { "top" => -10, "bottom" => 10, _ => 0 });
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
    /// <param name="ring">Where the ring is, along the side that the tail is on.</param>
    /// <param name="edge">That side. The tail stands out from the card, which begins at zero.</param>
    public static Geometry Outline(double wide, double height, double ring, string edge)
    {
        var run = edge is "left" or "right" ? height : wide;
        var half = Math.Min(PointerHeight / 2, Math.Max(run / 2 - Corner, 0));
        var inset = Corner + half;
        var centre = Math.Clamp(ring, inset, Math.Max(run - inset, inset));
        var tip = Math.Clamp(ring, centre - half, centre + half);
        // A place along that side, and a share of the tail out of it.
        Point At(double along, double share) => edge switch
        {
            "left" => new Point(-share * Pointer, along),
            "top" => new Point(along, -share * Pointer),
            "bottom" => new Point(along, height + share * Pointer),
            _ => new Point(wide + share * Pointer, along),
        };
        var tail = new StreamGeometry { FillRule = FillRule.Nonzero };
        using (var path = tail.Open())
        {
            // From just inside the card, so that no seam shows.
            path.BeginFigure(At(centre - half, -0.08), true, true);
            path.LineTo(At(centre - half, 0), true, true);
            path.BezierTo(At(centre - half * 0.5, 0), At(tip - half * 0.22, 0.55), At(tip, 1), true, true);
            path.BezierTo(At(tip + half * 0.22, 0.55), At(centre + half * 0.5, 0), At(centre + half, 0), true, true);
            path.LineTo(At(centre + half, -0.08), true, true);
        }
        var body = new RectangleGeometry(new Rect(0, 0, wide, height), Corner, Corner);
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
        private readonly double size;
        private readonly bool segmented;

        /// <param name="scale">Pixels to a unit of the card.</param>
        /// <param name="size">What the user chose, which is part of it.</param>
        public Leaf(Theme theme, double scale, double size, bool segmented)
        {
            this.theme = theme;
            this.scale = scale;
            this.size = size;
            this.segmented = segmented;
        }

        public UIElement Head(Account account) =>
            new Border { Width = Wide - 2 * Inside, Margin = new Thickness(Inside, Inside, Inside, 0), Child = Header(account) };

        public UIElement Rows(Account account)
        {
            var parts = new StackPanel { Width = Wide - 2 * Inside, Margin = new Thickness(Inside, 0, Inside, Inside) };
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
            foreach (var metric in account.Metrics)
            {
                parts.Children.Add(Below(Panel.Line(Quiet(metric.Label), Said(metric.Value)), 13));
                if (metric.Line.Count > 0)
                {
                    var chart = new Curve(metric.Line, theme.Secondary, Brushes.Transparent);
                    AutomationProperties.SetName(chart, metric.Spoken);
                    parts.Children.Add(Below(chart, 6));
                }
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

        public UIElement Head(ToolReading tool)
        {
            var card = tool.Card;
            var title = Panel.Line(
                Text(card.Title, 15, theme.Primary, FontWeights.SemiBold),
                card.Figure is { } figure
                    ? Text(figure, 15, tool.Warning ? theme.Tone("warning") : theme.Primary, FontWeights.SemiBold)
                    : null);
            return new Border
            {
                Width = Wide - 2 * Inside,
                Margin = new Thickness(Inside, Inside, Inside, 0),
                Child = Panel.Beside(new Mark(tool.Icon, 16, theme.Primary), title),
            };
        }

        public UIElement Rows(ToolReading tool)
        {
            var card = tool.Card;
            var parts = new StackPanel { Width = Wide - 2 * Inside, Margin = new Thickness(Inside, 0, Inside, Inside) };
            if (card.Curve is { } curve)
            {
                var chart = new SpeedCurve(curve, theme.Primary);
                AutomationProperties.SetName(chart, tool.Spoken);
                parts.Children.Add(Below(chart, 12));
                parts.Children.Add(Below(Panel.Line(
                    Text(curve.Caption, 12, theme.Secondary),
                    curve.Highest is { } highest ? Text(highest, 12, theme.Secondary) : null), 3));
            }
            else
            {
                var fill = tool.Warning ? theme.Tone("warning") : theme.Primary;
                parts.Children.Add(Below(new Bar(tool.Fraction ?? 0, fill, theme.Track) { Height = 6 }, 12));
            }
            foreach (var row in card.Rows)
            {
                parts.Children.Add(Below(Panel.Line(Quiet(row.Label), Said(row.Value)), 9));
            }
            if (card.Apps is { } apps)
            {
                parts.Children.Add(Below(Text(apps.Title, 12, theme.Secondary, FontWeights.SemiBold), 14));
                for (var index = 0; index < Math.Max(apps.Room, apps.Rows.Count); index++)
                {
                    // An empty row keeps the place of one that is not in yet.
                    var line = index < apps.Rows.Count ? Used(apps.Rows[index]) : new Grid();
                    line.Height = 20;
                    parts.Children.Add(Below(line, 4));
                }
            }
            if (card.Devices is { } devices)
            {
                parts.Children.Add(Below(Text(devices.Title, 12, theme.Secondary, FontWeights.SemiBold), 14));
                foreach (var device in devices.Rows)
                {
                    var named = Panel.Beside(new Mark("line-bluetooth", 14, theme.Secondary), Quiet(device.Name));
                    parts.Children.Add(Below(Panel.Line(named, Said(device.Figure)), 8));
                    var fill = device.Low ? theme.Tone("warning") : theme.Primary;
                    parts.Children.Add(Below(new Bar(device.Fraction, fill, theme.Track), 3));
                }
            }
            return parts;
        }

        private FrameworkElement Used(ToolApp app)
        {
            FrameworkElement icon = app.Path is { } path && AppIcons.Of(path) is { } picture
                ? new Image { Source = picture, Width = 14, Height = 14 }
                : new Mark(app.Mark, 14, theme.Secondary);
            return Panel.Line(Panel.Beside(icon, Quiet(app.Name)), Said(app.Value));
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

        private TextBlock Text(string text, double height, Brush brush, FontWeight? weight = null)
        {
            var block = new TextBlock
            {
                Text = text,
                Foreground = brush,
                FontWeight = weight ?? FontWeights.Normal,
                TextTrimming = TextTrimming.CharacterEllipsis,
                VerticalAlignment = VerticalAlignment.Center,
            };
            Parts.Letters(block, height, size);
            return block;
        }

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
    /// <summary>Along the rail: from the top, or from the left when the rail lies across.</summary>
    private static readonly DependencyProperty StartProperty = Kept("Start");
    private static readonly DependencyProperty TallProperty = Kept("Tall");
    private static readonly DependencyProperty RingProperty = Kept("Ring");

    private Brush fill = Brushes.Black;
    private Pen? rim;
    private string edge = "right";
    private double wide;
    private double room;
    private (double Start, double Tall, double Ring) end;

    public Action? Moved { get; set; }

    private double Start => (double)GetValue(StartProperty);

    /// <summary>The top left corner of the card, without its tail.</summary>
    public Point Corner => edge switch
    {
        "left" => new Point(Card.Pointer, Start),
        "top" => new Point(Start, Card.Pointer),
        "bottom" => new Point(Start, room - Card.Pointer - Tall),
        _ => new Point(0, Start),
    };

    public double Tall => (double)GetValue(TallProperty);

    private double Ring => (double)GetValue(RingProperty);

    private static DependencyProperty Kept(string name) => DependencyProperty.Register(
        name,
        typeof(double),
        typeof(Bubble),
        new FrameworkPropertyMetadata(
            0.0, FrameworkPropertyMetadataOptions.AffectsRender, (bubble, _) => ((Bubble)bubble).Moved?.Invoke()));

    /// <param name="edge">Where the rail is, and so the tail.</param>
    /// <param name="room">The height of the window.</param>
    public void Dress(Brush fill, Pen? rim, string edge, double wide, double room)
    {
        if (this.fill != fill || this.rim?.Brush != rim?.Brush || this.edge != edge || this.wide != wide || this.room != room)
        {
            this.fill = fill;
            this.rim = rim;
            (this.edge, this.wide, this.room) = (edge, wide, room);
            InvalidateVisual();
            Moved?.Invoke();
        }
    }

    public void Put(double start, double tall, double ring)
    {
        end = (start, tall, ring);
        Motion.Put(this, StartProperty, start);
        Motion.Put(this, TallProperty, tall);
        Motion.Put(this, RingProperty, ring);
    }

    public void Go(double start, double tall, double ring)
    {
        if (end == (start, tall, ring))
        {
            // Told again on the way there.
            return;
        }
        end = (start, tall, ring);
        Motion.Spring(this, StartProperty, start, 0.28, 0.84);
        Motion.Spring(this, TallProperty, tall, 0.28, 0.84);
        Motion.Spring(this, RingProperty, ring, 0.28, 0.84);
    }

    protected override void OnRender(DrawingContext drawing)
    {
        if (Tall <= 0)
        {
            return;
        }
        var corner = Corner;
        drawing.PushTransform(new TranslateTransform(corner.X, corner.Y));
        var outline = Card.Outline(wide, Tall, Ring - Start, edge);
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

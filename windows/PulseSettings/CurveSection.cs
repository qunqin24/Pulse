using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.Foundation;
using Windows.UI;

namespace Pulse.Settings;

/// <summary>
/// How a limit was used over time (Sources/Pulse/Settings/AccountQuotaCurveGroup.swift). The points are
/// placed by Pulse; here they are stretched over the chart, and the one under the pointer is read out.
/// </summary>
internal sealed class CurveSection
{
    private const double Tall = 132;
    private const double Thick = 1.75;
    /// <summary>Room for the dot at the end of the line.</summary>
    private const double Inset = Thick * 2.2;
    private const double AxisWidth = 40;

    private readonly Action<object> send;
    private readonly string account;
    private readonly TextBlock title = Parts.Text("", "BodyStrongTextBlockStyle");
    private readonly SelectorBar spans = new();
    private readonly TextBlock limit = Parts.Text("", "BodyTextBlockStyle");
    private readonly ComboBox windows = new() { MinWidth = 200, MaxWidth = 280 };
    private readonly StackPanel choice = new();
    private readonly TextBlock summary = Parts.Text("", "Note");
    private readonly TextBlock figure = Parts.Text("", "BodyStrongTextBlockStyle");
    private readonly TextBlock message = Parts.Text("", "Note");
    private readonly Grid chart = new() { ColumnSpacing = 8, RowSpacing = 6 };
    private readonly Canvas plot = new() { Height = Tall, Background = new SolidColorBrush(Colors.Transparent) };
    private readonly Canvas levels = new() { Width = AxisWidth, Height = Tall };
    private readonly Grid ticks = new();
    private readonly Canvas hover = new() { IsHitTestVisible = false };
    private UsageCurve? now;
    private bool telling;

    public StackPanel Element { get; } = new() { Spacing = 4, Visibility = Visibility.Collapsed };

    public CurveSection(string account, Action<object> send)
    {
        this.account = account;
        this.send = send;

        var head = new Grid { Margin = new Thickness(0, 20, 0, 0) };
        head.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        head.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        title.VerticalAlignment = VerticalAlignment.Center;
        head.Children.Add(title);
        Grid.SetColumn(spans, 1);
        head.Children.Add(spans);
        spans.SelectionChanged += (_, _) =>
        {
            if (!telling && spans.SelectedItem is { Tag: string span } && span != now?.Span)
            {
                Set("curveSpan", span);
            }
        };
        windows.SelectionChanged += (_, _) =>
        {
            if (!telling && windows.SelectedItem is ComboBoxItem { Tag: string window } && window != now?.Window)
            {
                Set("curveWindow", window);
            }
        };
        choice.Children.Add(InsightSections.Row(limit, null, windows));
        choice.Children.Add(InsightSections.Divider());

        var above = new Grid();
        above.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        above.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        summary.VerticalAlignment = VerticalAlignment.Center;
        above.Children.Add(summary);
        Grid.SetColumn(figure, 1);
        above.Children.Add(figure);

        chart.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        chart.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        chart.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        chart.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        chart.Children.Add(levels);
        Grid.SetColumn(plot, 1);
        chart.Children.Add(plot);
        Grid.SetColumn(hover, 1);
        chart.Children.Add(hover);
        Grid.SetColumn(ticks, 1);
        Grid.SetRow(ticks, 1);
        chart.Children.Add(ticks);
        plot.SizeChanged += (_, _) => Draw();
        plot.ActualThemeChanged += (_, _) => Draw();
        plot.PointerMoved += (_, move) => ReadOut(move.GetCurrentPoint(plot).Position.X);
        plot.PointerExited += (_, _) => hover.Children.Clear();

        message.HorizontalAlignment = HorizontalAlignment.Center;
        message.Margin = new Thickness(0, 24, 0, 24);

        var body = new StackPanel { Spacing = 10, Padding = new Thickness(16, 13, 16, 13) };
        body.Children.Add(above);
        body.Children.Add(chart);
        body.Children.Add(message);
        var all = new StackPanel();
        all.Children.Add(choice);
        all.Children.Add(body);
        Element.Children.Add(head);
        Element.Children.Add(Parts.Card(all, new Thickness(0)));
    }

    private void Set(string id, string value) => send(new { @do = "set", id, account, value });

    public void Tell(UsageCurve? told)
    {
        now = told;
        Element.Visibility = told is null ? Visibility.Collapsed : Visibility.Visible;
        hover.Children.Clear();
        if (told is null)
        {
            return;
        }
        telling = true;
        title.Text = told.Title;
        if (!spans.Items.Select(item => item.Text).SequenceEqual(told.Spans.Select(span => span.Name)))
        {
            spans.Items.Clear();
            foreach (var span in told.Spans)
            {
                spans.Items.Add(new SelectorBarItem { Text = span.Name, Tag = span.Id });
            }
        }
        spans.SelectedItem = spans.Items.FirstOrDefault(item => (string)item.Tag == told.Span);
        AutomationProperties.SetName(spans, told.Title);

        limit.Text = told.Limit;
        choice.Visibility = told.Windows.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
        var known = windows.Items.OfType<ComboBoxItem>().Select(item => ((string)item.Tag, (string)item.Content));
        if (!known.SequenceEqual(told.Windows.Select(window => (window.Id, window.Name))))
        {
            windows.Items.Clear();
            foreach (var window in told.Windows)
            {
                windows.Items.Add(new ComboBoxItem { Content = window.Name, Tag = window.Id });
            }
        }
        windows.SelectedItem = windows.Items.OfType<ComboBoxItem>().FirstOrDefault(item => (string)item.Tag == told.Window);
        AutomationProperties.SetName(windows, told.Limit);
        telling = false;

        InsightSections.Say(summary, told.Summary);
        figure.Text = told.Figure;
        InsightSections.Say(message, told.Message);
        chart.Visibility = told.Message is null ? Visibility.Visible : Visibility.Collapsed;
        AutomationProperties.SetName(plot, told.Spoken);
        Label(told);
        Draw();
    }

    private void Label(UsageCurve told)
    {
        levels.Children.Clear();
        for (var index = 0; index < told.Levels.Count; index++)
        {
            var label = Parts.Text(told.Levels[index], "Note");
            label.Width = AxisWidth;
            label.TextAlignment = TextAlignment.Right;
            Canvas.SetTop(label, Up(1 - (double)index / Math.Max(told.Levels.Count - 1, 1)) - 8);
            levels.Children.Add(label);
        }
        ticks.Children.Clear();
        ticks.ColumnDefinitions.Clear();
        for (var index = 0; index < told.Ticks.Count; index++)
        {
            // The first at the left end, the last at the right one, and the others between them.
            if (index > 0)
            {
                ticks.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            }
            ticks.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            var label = Parts.Text(told.Ticks[index], "Note");
            label.TextWrapping = TextWrapping.NoWrap;
            Grid.SetColumn(label, index * 2);
            ticks.Children.Add(label);
        }
    }

    private static double Up(double y) => Inset + (1 - y) * (Tall - 2 * Inset);

    private Point Place(CurvePoint point) =>
        new(Inset + point.X * Math.Max(plot.ActualWidth - 2 * Inset, 1), Up(point.Y));

    private Color Tone() => (now?.Tone, plot.ActualTheme == ElementTheme.Dark) switch
    {
        ("good", true) => Color.FromArgb(255, 0, 230, 140),
        ("good", false) => Color.FromArgb(255, 0, 148, 89),
        ("caution", true) => Color.FromArgb(255, 255, 194, 38),
        ("caution", false) => Color.FromArgb(255, 194, 125, 0),
        ("warning", true) => Color.FromArgb(255, 255, 79, 66),
        ("warning", false) => Color.FromArgb(255, 222, 56, 43),
        (_, true) => Color.FromArgb(255, 217, 23, 33),
        (_, false) => Color.FromArgb(255, 173, 15, 26),
    };

    private void Draw()
    {
        plot.Children.Clear();
        if (now is not { Message: null } told || plot.ActualWidth <= 0)
        {
            return;
        }
        for (var step = 0; step <= 4; step++)
        {
            var y = Up(step / 4.0);
            var rule = new Line { Style = Parts.Look("Rule"), X1 = 0, X2 = plot.ActualWidth, Y1 = y, Y2 = y };
            if (step > 0)
            {
                rule.StrokeDashArray = new DoubleCollection { 3, 3 };
            }
            plot.Children.Add(rule);
        }
        var tone = Tone();
        var brush = new SolidColorBrush(tone);
        foreach (var line in told.Lines)
        {
            if (line.Count == 1)
            {
                Dot(plot, Place(line[0]), Thick, brush);
            }
            if (line.Count < 2)
            {
                continue;
            }
            var stroke = new Polyline
            {
                Stroke = brush,
                StrokeThickness = Thick,
                StrokeLineJoin = PenLineJoin.Round,
                StrokeStartLineCap = PenLineCap.Round,
                StrokeEndLineCap = PenLineCap.Round,
            };
            var fill = new Polygon { Fill = Shade(tone) };
            fill.Points.Add(new Point(Place(line[0]).X, Up(0)));
            foreach (var point in line)
            {
                var place = Place(point);
                stroke.Points.Add(place);
                fill.Points.Add(place);
            }
            fill.Points.Add(new Point(Place(line[^1]).X, Up(0)));
            plot.Children.Add(fill);
            plot.Children.Add(stroke);
        }
        if (told.Lines.LastOrDefault()?.LastOrDefault() is { } last)
        {
            Dot(plot, Place(last), Thick * 1.3, brush);
        }
    }

    private static LinearGradientBrush Shade(Color tone)
    {
        var shade = new LinearGradientBrush { StartPoint = new Point(0, 0), EndPoint = new Point(0, 1) };
        shade.GradientStops.Add(new GradientStop { Offset = 0, Color = Color.FromArgb(56, tone.R, tone.G, tone.B) });
        shade.GradientStops.Add(new GradientStop { Offset = 1, Color = Color.FromArgb(8, tone.R, tone.G, tone.B) });
        return shade;
    }

    private static void Dot(Canvas canvas, Point at, double radius, Brush brush)
    {
        var dot = new Ellipse { Width = radius * 2, Height = radius * 2, Fill = brush };
        Canvas.SetLeft(dot, at.X - radius);
        Canvas.SetTop(dot, at.Y - radius);
        canvas.Children.Add(dot);
    }

    /// <summary>The reading nearest to the pointer.</summary>
    private void ReadOut(double x)
    {
        hover.Children.Clear();
        if (now is not { Message: null } told)
        {
            return;
        }
        CurvePoint? nearest = null;
        foreach (var point in told.Lines.SelectMany(line => line))
        {
            if (nearest is null || Math.Abs(Place(point).X - x) < Math.Abs(Place(nearest).X - x))
            {
                nearest = point;
            }
        }
        if (nearest is null)
        {
            return;
        }
        var at = Place(nearest);
        hover.Children.Add(new Line { Style = Parts.Look("Rule"), Opacity = 0.35, X1 = at.X, X2 = at.X, Y1 = 0, Y2 = Tall });
        Dot(hover, at, Thick * 2, new SolidColorBrush(Tone()));
        var words = new StackPanel();
        words.Children.Add(Parts.Text(nearest.At, "Note"));
        words.Children.Add(Parts.Text(nearest.Value, "CaptionTextBlockStyle"));
        var box = new Border { Style = Parts.Look("Readout"), Child = words };
        box.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
        var wide = box.DesiredSize.Width;
        var left = at.X + 10 + wide <= plot.ActualWidth ? at.X + 10 : at.X - 10 - wide;
        Canvas.SetLeft(box, Math.Max(left, 0));
        // Not over the line it speaks of.
        Canvas.SetTop(box, at.Y > Tall / 2 ? 4 : Tall - box.DesiredSize.Height - 4);
        hover.Children.Add(box);
    }
}

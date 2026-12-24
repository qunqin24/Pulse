using System.Linq;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Pulse.Settings;

/// <summary>
/// An extension's metrics, every one of them, each series read point by point
/// (Sources/Pulse/Settings/ExtensionMetricsGroup.swift). Nothing for an account without any.
/// </summary>
internal sealed class MetricsGroup
{
    private const double Tall = 64;

    private MetricsSeries? shown;

    public StackPanel Element { get; } = new() { Spacing = 4, Visibility = Visibility.Collapsed };

    /// <summary>Built again only when a figure or a point changes, so that a point being read stays.</summary>
    public void Tell(MetricsSeries? told)
    {
        Element.Visibility = told is null ? Visibility.Collapsed : Visibility.Visible;
        if (Same(shown, told))
        {
            return;
        }
        shown = told;
        Element.Children.Clear();
        if (told is null)
        {
            return;
        }
        var rows = new StackPanel();
        foreach (var metric in told.Rows)
        {
            if (rows.Children.Count > 0)
            {
                rows.Children.Add(InsightSections.Divider());
            }
            var value = Parts.Text(metric.Value, "BodyStrongTextBlockStyle");
            value.VerticalAlignment = VerticalAlignment.Center;
            rows.Children.Add(InsightSections.Row(Parts.Text(metric.Label, "BodyTextBlockStyle"), null, value));
            if (metric.Points.Count > 0)
            {
                rows.Children.Add(Chart(metric));
            }
        }
        Element.Children.Add(Parts.Heading(told.Title));
        Element.Children.Add(Parts.Card(rows, new Thickness(0)));
    }

    private static bool Same(MetricsSeries? before, MetricsSeries? now) =>
        before is null || now is null
            ? before == now
            : before.Title == now.Title
                && before.Rows.Count == now.Rows.Count
                && before.Rows.Zip(now.Rows).All(pair =>
                    pair.First.Label == pair.Second.Label
                    && pair.First.Value == pair.Second.Value
                    && pair.First.Points.SequenceEqual(pair.Second.Points));

    private static StackPanel Chart(MetricSeries metric)
    {
        // Pulse counts upwards, the chart downwards.
        var points = metric.Points.Select(point => new SpendPoint(point.X, 1 - point.Y, point.At, point.Value)).ToList();
        var chart = Plot.Line(metric.Label, "", points, null, Tall);
        AutomationProperties.SetName(chart, $"{metric.Label}. {metric.Spoken}");

        var ends = new Grid();
        ends.Children.Add(Parts.Text(metric.From, "Note"));
        var until = Parts.Text(metric.Until, "Note");
        until.HorizontalAlignment = HorizontalAlignment.Right;
        ends.Children.Add(until);

        var all = new StackPanel { Spacing = 4, Padding = new Thickness(16, 0, 16, 12) };
        all.Children.Add(chart);
        all.Children.Add(ends);
        return all;
    }
}

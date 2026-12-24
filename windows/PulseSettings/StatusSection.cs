using System;
using System.Linq;
using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Shapes;

namespace Pulse.Settings;

/// <summary>
/// How the provider says its service is doing, drawn as its status page draws it
/// (Sources/Pulse/Settings/ServiceStatusGroup.swift). Pulse reads the page only while this one is open.
/// </summary>
internal sealed class StatusSection
{
    private readonly TextBlock title = Parts.Heading("");
    private readonly TextBlock name = Parts.Text("", "BodyTextBlockStyle");
    private readonly TextBlock reason = Parts.Text("", "Note");
    private readonly TextBlock value = Parts.Text("", "Note");
    private readonly Expander fold;
    private readonly StackPanel rows = new();
    private readonly TextBlock page = Parts.Text("", "BodyTextBlockStyle");
    private readonly TextBlock host = Parts.Text("", "Note");
    private readonly Button refresh = new();
    private readonly HyperlinkButton open = new();
    private readonly TextBlock note = Parts.Text("", "Note");
    private string built = "";

    public StackPanel Element { get; } = new() { Spacing = 4, Visibility = Visibility.Collapsed };

    public StatusSection(Action<object> send)
    {
        refresh.Click += (_, _) => send(new { @do = "checkStatus" });
        var buttons = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        buttons.Children.Add(refresh);
        buttons.Children.Add(open);
        var inside = new StackPanel();
        inside.Children.Add(rows);
        inside.Children.Add(InsightSections.Row(page, host, buttons));
        var header = InsightSections.Row(name, reason, value);
        header.Padding = new Thickness(0, 10, 0, 10);
        fold = InsightSections.Folded(header, inside);
        note.Margin = new Thickness(2, 4, 2, 0);
        Element.Children.Add(title);
        Element.Children.Add(fold);
        Element.Children.Add(note);
    }

    public void Tell(ServiceStatus? told)
    {
        Element.Visibility = told is null ? Visibility.Collapsed : Visibility.Visible;
        if (told is null)
        {
            return;
        }
        title.Text = told.Title;
        name.Text = told.Message ?? told.Name;
        InsightSections.Say(reason, told.Reason);
        InsightSections.Say(value, told.Value);
        InsightSections.Paint(value, told.Colour);
        AutomationProperties.SetName(fold, told.Value is null ? name.Text : $"{told.Name}, {told.Value}");
        if (told.Reason is not null)
        {
            // Nothing to fold away: only where to look instead.
            fold.IsExpanded = true;
        }
        page.Text = told.Page;
        host.Text = told.Host;
        refresh.Content = told.Refresh;
        refresh.IsEnabled = !told.Reading;
        open.Content = told.Open;
        open.NavigateUri = new Uri(told.Address);
        note.Text = told.Note;

        var wanted = JsonSerializer.Serialize(told.Rows);
        if (wanted == built)
        {
            return;
        }
        built = wanted;
        rows.Children.Clear();
        foreach (var row in told.Rows)
        {
            rows.Children.Add(Draw(row, told));
            rows.Children.Add(InsightSections.Divider());
        }
    }

    public void Open() => fold.IsExpanded = true;

    private static StackPanel Draw(StatusRow row, ServiceStatus told)
    {
        var state = Parts.Text(row.State, "Note");
        InsightSections.Paint(state, row.Colour);
        var line = InsightSections.Row(Parts.Text(row.Name, "BodyTextBlockStyle"), null, state);
        line.Padding = new Thickness(0);
        line.MinHeight = 0;
        var all = new StackPanel { Spacing = 8, Padding = new Thickness(16, 11, 16, 11) };
        all.Children.Add(line);
        if (row.Days.Count == 0)
        {
            return all;
        }

        // The page's own proportions, stretched over the row.
        var bars = new Grid { Height = 24 };
        for (var index = 0; index < row.Days.Count; index++)
        {
            if (index > 0)
            {
                bars.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(told.Gap, GridUnitType.Star) });
            }
            bars.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(told.Bar, GridUnitType.Star) });
            var day = row.Days[index];
            var bar = new Rectangle { Style = Parts.Look("Quiet"), RadiusX = told.Radius, RadiusY = told.Radius };
            if (day.Colour is { } colour)
            {
                bar.Fill = InsightSections.Brush(colour);
            }
            else if (day.Empty)
            {
                bar.Opacity = told.Faint;
            }
            ToolTipService.SetToolTip(bar, day.Text);
            Grid.SetColumn(bar, index * 2);
            bars.Children.Add(bar);
        }
        all.Children.Add(bars);

        var below = new Grid { ColumnSpacing = 8 };
        var texts = new[] { row.From, row.Uptime, row.Until }.OfType<string>().ToArray();
        for (var index = 0; index < texts.Length; index++)
        {
            if (index > 0)
            {
                below.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
                var rule = InsightSections.Divider();
                rule.VerticalAlignment = VerticalAlignment.Center;
                Grid.SetColumn(rule, index * 2 - 1);
                below.Children.Add(rule);
            }
            below.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            var text = Parts.Text(texts[index], "Note");
            Grid.SetColumn(text, index * 2);
            below.Children.Add(text);
        }
        all.Children.Add(below);
        return all;
    }
}

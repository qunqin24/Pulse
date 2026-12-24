using System;
using System.Linq;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Pulse.Settings;

/// <summary>
/// The account's reading now: when it was last read, each limit's figure and reset, and the week's
/// split (Sources/Pulse/Settings/AccountLiveUsageGroup.swift).
/// </summary>
internal sealed class UsageGroup
{
    private readonly string account;
    private readonly Action<object> send;
    private CurrentUsage? shown;

    public StackPanel Element { get; } = new() { Spacing = 4, Visibility = Visibility.Collapsed };

    public UsageGroup(string account, Action<object> send)
    {
        this.account = account;
        this.send = send;
    }

    /// <summary>Built again only when a figure changes, so that the button keeps the focus.</summary>
    public void Tell(CurrentUsage? told)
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
        if (told.LastRead is { } read)
        {
            var refresh = new Button { Content = told.Refresh };
            refresh.Click += (_, _) => send(new { @do = "refreshAccount", id = account });
            Add(rows, InsightSections.Row(
                Parts.Text(read.Name, "BodyTextBlockStyle"), Parts.Text(read.Value, "Note"), refresh));
        }
        if (told.Message is { } message)
        {
            Add(rows, InsightSections.Row(
                Parts.Text(message.Name, "BodyTextBlockStyle"),
                message.Value == "" ? null : Parts.Text(message.Value, "Note"),
                null));
        }
        foreach (var limit in told.Limits)
        {
            var one = new StackPanel { Spacing = 6, Padding = new Thickness(16, 12, 16, 12) };
            one.Children.Add(Parts.Text(limit.Name, "BodyTextBlockStyle"));
            var bar = new ProgressBar
            {
                Maximum = 1,
                Value = limit.Fraction,
                Style = Parts.Look(limit.Tone switch
                {
                    "spent" => "BarSpent",
                    "warning" => "BarWarning",
                    _ => "BarPlain",
                }),
            };
            AutomationProperties.SetName(bar, $"{limit.Name}. {limit.Figure}. {limit.Reset}");
            one.Children.Add(bar);
            var line = new Grid();
            line.Children.Add(Parts.Text(limit.Figure, "BodyStrongTextBlockStyle"));
            var reset = Parts.Text(limit.Reset, "Note");
            reset.HorizontalAlignment = HorizontalAlignment.Right;
            line.Children.Add(reset);
            one.Children.Add(line);
            Add(rows, one);
        }
        if (told.Share is { } share)
        {
            var split = string.Join(" · ", share.Rows.Select(row => $"{row.Name} {row.Percent}"));
            var one = new StackPanel { Spacing = 4, Padding = new Thickness(16, 12, 16, 12) };
            one.Children.Add(Parts.Text(share.Title, "BodyTextBlockStyle"));
            one.Children.Add(Parts.Text(told.ShareNote, "Note"));
            one.Children.Add(Parts.Text(split, "BodyTextBlockStyle"));
            Add(rows, one);
        }
        foreach (var fact in told.Facts)
        {
            var value = Parts.Text(fact.Value, "Note");
            value.VerticalAlignment = VerticalAlignment.Center;
            Add(rows, InsightSections.Row(Parts.Text(fact.Name, "BodyTextBlockStyle"), null, value));
        }
        Element.Children.Add(Parts.Heading(told.Title));
        Element.Children.Add(Parts.Card(rows, new Thickness(0)));
    }

    private static void Add(StackPanel rows, FrameworkElement row)
    {
        if (rows.Children.Count > 0)
        {
            rows.Children.Add(InsightSections.Divider());
        }
        rows.Children.Add(row);
    }

    private static bool Same(CurrentUsage? before, CurrentUsage? now) =>
        before is null || now is null
            ? before == now
            : before.Title == now.Title
                && before.Message == now.Message
                && before.LastRead == now.LastRead
                && before.Limits.SequenceEqual(now.Limits)
                && before.Facts.SequenceEqual(now.Facts)
                && (before.Share?.Rows ?? []).SequenceEqual(now.Share?.Rows ?? []);
}

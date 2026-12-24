using System;
using System.Linq;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Pulse.Settings;

/// <summary>
/// Qoder's usage history: today, 7 days and 31 days in credits, and the month day by day
/// (Sources/Pulse/Settings/QoderCreditsGroup.swift). Nothing for any other account.
/// </summary>
internal sealed class CreditsGroup
{
    private const double Tall = 96;

    private readonly string account;
    private readonly Action<object> send;
    private CreditHistory? shown;

    public StackPanel Element { get; } = new() { Spacing = 4, Visibility = Visibility.Collapsed };

    public CreditsGroup(string account, Action<object> send)
    {
        this.account = account;
        this.send = send;
    }

    /// <summary>Built again only when a figure changes, so that a day being read stays.</summary>
    public void Tell(CreditHistory? told)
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
        var all = new StackPanel { Spacing = 8, Padding = new Thickness(16, 12, 16, 12) };
        if (told.Message is { } message)
        {
            all.Children.Add(Parts.Text(message, "BodyTextBlockStyle"));
        }
        else
        {
            var figures = new Grid { ColumnSpacing = 20 };
            foreach (var figure in told.Figures)
            {
                var one = new StackPanel { Spacing = 2 };
                one.Children.Add(Parts.Text(figure.Label, "Note"));
                one.Children.Add(Parts.Text(figure.Used, "BodyStrongTextBlockStyle"));
                one.Children.Add(Parts.Text(figure.Charged, "Note"));
                AutomationProperties.SetName(one, $"{figure.Label}. {figure.Spoken}");
                Grid.SetColumn(one, figures.ColumnDefinitions.Count);
                figures.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
                figures.Children.Add(one);
            }
            all.Children.Add(figures);

            var bars = told.Days.Select(day => (SpendBar?)new SpendBar(day.At, day.Value, day.Height)).ToList();
            all.Children.Add(Plot.Bars(told.Chart, "", bars, false, Tall));
            var ends = new Grid();
            ends.Children.Add(Parts.Text(told.From, "Note"));
            var until = Parts.Text(told.Until, "Note");
            until.HorizontalAlignment = HorizontalAlignment.Right;
            ends.Children.Add(until);
            all.Children.Add(ends);
            all.Children.Add(Parts.Text(told.About, "BodyTextBlockStyle"));
            all.Children.Add(Parts.Text(told.Note, "Note"));
        }
        if (told.Button is { } says)
        {
            var button = new Button { Content = says };
            button.Click += (_, _) =>
                send(new { @do = "set", id = "creditsRefresh", account, value = "" });
            all.Children.Add(button);
        }
        Element.Children.Add(Parts.Heading(told.Title));
        Element.Children.Add(Parts.Card(all, new Thickness(0)));
    }

    private static bool Same(CreditHistory? before, CreditHistory? now) =>
        before is null || now is null
            ? before == now
            : before.Title == now.Title
                && before.Message == now.Message
                && before.Button == now.Button
                && before.Figures.SequenceEqual(now.Figures)
                && before.Days.SequenceEqual(now.Days);
}

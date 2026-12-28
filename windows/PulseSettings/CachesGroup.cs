using System.Linq;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Pulse.Settings;

/// <summary>
/// Every Claude Code conversation whose prompt cache is alive, with the time it has left
/// (Sources/Pulse/Settings/PromptCacheSessionsView.swift). Nothing for any other account.
/// </summary>
internal sealed class CachesGroup
{
    private PromptCaches? shown;

    public StackPanel Element { get; } = new() { Spacing = 4, Visibility = Visibility.Collapsed };

    public void Tell(PromptCaches? told)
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
        if (told.Message is { } message)
        {
            rows.Children.Add(InsightSections.Row(
                Parts.Text(message, "BodyTextBlockStyle"),
                told.Reason is { } reason ? Parts.Text(reason, "Note") : null,
                null));
        }
        foreach (var session in told.Rows)
        {
            if (rows.Children.Count > 0)
            {
                rows.Children.Add(InsightSections.Divider());
            }
            var left = Parts.Text(session.Left, session.Late ? "ReplySilent" : "BodyStrongTextBlockStyle");
            rows.Children.Add(InsightSections.Row(
                Parts.Text(session.Name, "BodyTextBlockStyle"), Parts.Text(session.Note, "Note"), left));
        }
        var about = Parts.Text(told.Note, "Note");
        about.Margin = new Thickness(4, 4, 4, 0);
        Element.Children.Add(Parts.Heading(told.Title));
        Element.Children.Add(Parts.Card(rows, new Thickness(0)));
        Element.Children.Add(about);
    }

    private static bool Same(PromptCaches? before, PromptCaches? now) =>
        before is null || now is null
            ? before == now
            : before with { Rows = now.Rows } == now && before.Rows.SequenceEqual(now.Rows);
}

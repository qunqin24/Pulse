using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Pulse.Settings;

/// <summary>Settings in groups: each group is one card, with a line between its rows.</summary>
internal sealed class SectionList
{
    private readonly Action<object> send;
    private readonly Dictionary<string, OptionRow> rows = new();
    private readonly List<StackPanel> cards = new();
    private readonly List<TextBlock> titles = new();
    private string built = "";

    public StackPanel Element { get; } = new() { Spacing = 4 };

    public SectionList(Action<object> send) => this.send = send;

    public void Tell(IReadOnlyList<Section> told)
    {
        var wanted = string.Join('\n', told.Select(
            section => string.Join('\t', section.Rows.Select(OptionRow.Key).Prepend(section.Title is null ? "" : "titled"))));
        if (wanted != built)
        {
            built = wanted;
            Build(told);
        }
        foreach (var (section, title) in told.Where(section => section.Title is not null).Zip(titles))
        {
            title.Text = section.Title;
        }
        foreach (var option in told.SelectMany(section => section.Rows))
        {
            rows[OptionRow.Key(option)].Tell(option);
        }
    }

    /// <summary>Rows that stay are used again, and the focus goes back to where it was.</summary>
    private void Build(IReadOnlyList<Section> told)
    {
        var (focused, which) = rows.Select(row => (row.Key, row.Value.Focused())).FirstOrDefault(row => row.Item2 >= 0);
        foreach (var card in cards)
        {
            card.Children.Clear();
        }
        cards.Clear();
        titles.Clear();
        Element.Children.Clear();
        var kept = new HashSet<string>();
        foreach (var section in told)
        {
            if (section.Title is not null)
            {
                var title = Parts.Heading(section.Title);
                titles.Add(title);
                Element.Children.Add(title);
            }
            var card = new StackPanel();
            cards.Add(card);
            foreach (var option in section.Rows)
            {
                var key = OptionRow.Key(option);
                kept.Add(key);
                if (!rows.TryGetValue(key, out var row))
                {
                    rows[key] = row = new OptionRow(option, send);
                }
                if (card.Children.Count > 0)
                {
                    card.Children.Add(new Border { Style = Parts.Look("Divider") });
                }
                card.Children.Add(row.Element);
            }
            Element.Children.Add(Parts.Card(card, new Thickness(0)));
        }
        foreach (var gone in rows.Keys.Where(key => !kept.Contains(key)).ToList())
        {
            rows.Remove(gone);
        }
        if (focused is not null && rows.TryGetValue(focused, out var again))
        {
            Element.DispatcherQueue.TryEnqueue(() => again.Focus(which));
        }
    }
}

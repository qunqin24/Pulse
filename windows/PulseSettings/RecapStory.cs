using System;
using System.Collections.Generic;
using System.Globalization;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Pulse.Settings;

/// <summary>The numbered cards: the frame they share, the opener, the months and the parts several
/// cards use.</summary>
internal static partial class RecapCards
{
    public const double Width = 1080;
    public const double Height = 1920;
    private const double StoryWidth = 920;
    private const uint Quiet = 0x55554F;

    /// <summary>One card, 1080 × 1920.</summary>
    public static Grid Draw(RecapCard card)
    {
        var page = new Grid
        {
            Width = Width,
            Height = Height,
            Background = Kit.Brush(Kit.Paper),
            RequestedTheme = ElementTheme.Light,
        };
        if (card.Poster is { } poster)
        {
            page.Children.Add(Poster(card, poster));
        }
        else if (card.Opener is { } opener)
        {
            page.Children.Add(Story(card, Opener(opener)));
        }
        else if (card.Calendar is { } calendar)
        {
            page.Children.Add(Story(card, Calendar(calendar)));
        }
        else if (card.YearCalendar is { } year)
        {
            page.Children.Add(Story(card, YearCalendar(year)));
        }
        else if (card.Months is { } months)
        {
            page.Children.Add(Story(card, Months(months)));
        }
        else if (card.Timetable is { } timetable)
        {
            page.Children.Add(Story(card, Timetable(timetable)));
        }
        else if (card.Payback is { } payback)
        {
            page.Children.Add(Story(card, Payback(payback)));
        }
        else if (card.Scorecard is { } scorecard)
        {
            page.Children.Add(Story(card, Scorecard(scorecard)));
        }
        return page;
    }

    /// <summary>The running head, the card's own parts, and the lines that say where its figures come
    /// from: a card can be shared alone.</summary>
    private static Grid Story(RecapCard card, List<(UIElement?, double)> body)
    {
        var head = new Grid();
        head.Children.Add(Kit.Text("PULSE RECAP", 20, Kit.Ink, Kit.Medium, mono: true, tracking: 80));
        if (card.Page.Length > 0)
        {
            var number = Kit.Text(card.Page, 20, Kit.Tertiary, mono: true, tracking: 80);
            number.HorizontalAlignment = HorizontalAlignment.Right;
            head.Children.Add(number);
        }
        if (card.Stamp.Length > 0)
        {
            var stamp = Kit.Box(
                Kit.Text(card.Stamp, 16, Kit.Ink, mono: true, tracking: 81), Kit.Paper, 6,
                new Thickness(10, 5, 10, 5), Kit.Ink, 1.5);
            stamp.HorizontalAlignment = HorizontalAlignment.Center;
            stamp.VerticalAlignment = VerticalAlignment.Center;
            head.Children.Add(stamp);
        }

        var items = new List<(UIElement?, double)> { (head, 0) };
        items.AddRange(body);
        if (card.Footnotes.Count > 0)
        {
            var feet = Kit.Down(2);
            foreach (var note in card.Footnotes)
            {
                feet.Children.Add(Kit.Wrapped(Kit.Text(note, 15, Kit.Tertiary)));
            }
            feet.Margin = new Thickness(0, 16, 0, 0);
            items.Add((feet, 0));
        }
        var page = new Grid();
        page.Children.Add(new Shrink(Kit.Column(items.ToArray())) { Margin = new Thickness(80, 80, 80, 72) });
        return page;
    }

    private static FrameworkElement Below(double top, FrameworkElement element)
    {
        element.Margin = new Thickness(0, top, 0, 0);
        return element;
    }

    private static Grid SectionHead(string title, string note)
    {
        var name = Kit.Fit(Kit.Text(title, 22, Kit.Ink, Kit.Bold));
        var beside = Kit.Fit(Kit.Text(note, 18, Kit.Tertiary));
        beside.MaxWidth = 640;
        beside.VerticalAlignment = VerticalAlignment.Bottom;
        return Kit.Ends(name, beside, 16);
    }

    private static Border Tile(string tone, UIElement child, double radius = 20, double padding = 20, double sides = 22)
    {
        var fill = tone == "ink" || tone == "lead" ? Kit.Ink : tone == "lime" ? Kit.Lime : Kit.White;
        return Kit.Box(child, fill, radius, new Thickness(sides, padding, sides, padding),
            fill == Kit.White ? Kit.Hairline : fill);
    }

    private static uint Caption(string tone) =>
        tone == "ink" || tone == "lead" ? 0xB9B9B2 : tone == "lime" ? Kit.LimeInk : Kit.Secondary;

    // The opener.

    private static List<(UIElement?, double)> Opener(RecapOpener opener)
    {
        // A week's first and last day are wider than a month's number.
        var size = opener.Year.Length == 0 ? 300 : opener.Big.Contains('–') ? 230 : 340;
        var big = Kit.Figure(new RecapNumber(opener.Big, ""), size, 0, weight: Kit.Bold, tracking: -70);
        var square = Kit.Block(60, 60, Kit.Lime, 8);
        square.HorizontalAlignment = HorizontalAlignment.Left;
        var beside = Kit.Down(10, square);
        if (opener.Weekday.Length > 0)
        {
            beside.Children.Add(Kit.Text(opener.Weekday, 20, Quiet, mono: true));
        }
        if (opener.Year.Length > 0)
        {
            beside.Children.Add(Kit.Text(opener.Year, 20, Quiet, mono: true));
        }
        beside.VerticalAlignment = VerticalAlignment.Bottom;
        var first = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 24 };
        first.Children.Add(big);
        first.Children.Add(beside);

        var headline = Kit.Down(0);
        foreach (var sentence in new[] { opener.Line, opener.Headline })
        {
            if (sentence.Length > 0)
            {
                headline.Children.Add(Kit.Sentence(
                    Kit.Text(sentence, 66, Kit.Ink, Kit.Black, tracking: -10), StoryWidth));
            }
        }

        var items = new List<(UIElement?, double)>
        {
            (Below(36, first), 0),
            (Below(34, headline), 0),
            (null, 24),
            (Lineup(opener), 0),
            (null, 24),
            (Roster(opener), 0),
            (null, 24),
        };

        var turn = Kit.Wrapped(Kit.Text(opener.Turn, 22, Quiet));
        var arrow = Kit.Glyph("line-arrow-right", "→", 32, Kit.Ink);
        arrow.VerticalAlignment = VerticalAlignment.Center;
        var foot = Kit.Down(0, Kit.Line(true), Below(22, Kit.Across(16, (-1, turn), (0, arrow))));
        items.Add((foot, 0));
        return items;
    }

    private static Grid Lineup(RecapOpener opener)
    {
        var tiles = new List<FrameworkElement>();
        for (var at = 0; at < opener.Tiles.Count; at++)
        {
            var row = opener.Tiles[at];
            var rank = Kit.Text(row.Note, 15, Kit.Faint, mono: true);
            tiles.Add(Tile("white", Kit.Column(
                (Kit.Ends(Kit.Glyph(row.Icon, row.Letter, 56, Kit.Ink), rank), 0), (null, 0),
                (Kit.Fit(Kit.Text(row.Name, 19, Kit.Secondary)), 0),
                (Kit.Text(row.Text, 44, Kit.Ink, Kit.Bold, tracking: -30), 0)), 28, 22, 22));
        }
        var summary = opener.Summary;
        tiles.Add(Tile("lime", Kit.Column(
            (Kit.Text(summary.Label, 19, Kit.LimeInk), 0), (null, 0),
            (Kit.Figure(new RecapNumber(summary.Value, summary.Unit), 58, 24, weight: Kit.Heavy,
                unitWeight: Kit.Bold, gap: 6), 0),
            (Below(8, Kit.Fit(Kit.Text(summary.Note, 18, Kit.LimeInk))), 0)), 28, 22, 22));

        // Up to two each take a row; three or four sit in pairs.
        var each = tiles.Count <= 2 ? 1 : 2;
        var rows = new Grid { RowSpacing = 14, Height = 430 };
        for (var at = 0; at < tiles.Count; at += each)
        {
            rows.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
            var line = Kit.Even(14, tiles.GetRange(at, Math.Min(each, tiles.Count - at)));
            Grid.SetRow(line, rows.RowDefinitions.Count - 1);
            rows.Children.Add(line);
        }

        if (opener.Lead is not { } lead)
        {
            return rows;
        }
        var number = Kit.Text("01", 18, Kit.Paper, mono: true, opacity: 0.55);
        var first = Tile("ink", Kit.Column(
            (Kit.Ends(Kit.Glyph(lead.Icon, lead.Letter, 120, Kit.Lime), number), 0), (null, 0),
            (Kit.Fit(Kit.Text(lead.Name, 26, Kit.Paper, opacity: 0.7)), 0),
            (Below(8, Kit.Figure(new RecapNumber(lead.Text, "%"), 110, 50, Kit.Lime, gap: 4)), 0),
            (Below(8, Kit.Fit(Kit.Text(lead.Note, 20, Kit.Paper, opacity: 0.6))), 0)), 44, 36, 36);
        first.Height = 430;
        return Kit.Across(14, (430, first), (-1, rows));
    }

    private static StackPanel Roster(RecapOpener opener)
    {
        var roster = opener.Roster;
        var stack = Kit.Down(0, Below(0, SectionHead(roster.Title, roster.Note)));
        ((FrameworkElement)stack.Children[0]).Margin = new Thickness(0, 0, 0, 12);
        for (var at = 0; at < roster.Rows.Count; at++)
        {
            var row = roster.Rows[at];
            var lead = at == 0;
            var mark = Kit.Box(
                Kit.Glyph(row.Icon, row.Letter, 34, lead ? Kit.Lime : Kit.Ink), lead ? Kit.Ink : Kit.White, 16,
                stroke: lead ? Kit.Ink : Kit.Hairline);
            mark.Width = 64;
            mark.Height = 64;

            var name = Kit.Fit(Kit.Text(row.Name, lead ? 34 : 30, Kit.Ink, lead ? Kit.Bold : Kit.Medium));
            var middle = Kit.Down(10, name, row.Marks.Count > 0 ? Strip(row.Marks) : null);
            middle.VerticalAlignment = VerticalAlignment.Center;

            var days = Kit.Fit(Kit.Text(row.Text, 20, Quiet), HorizontalAlignment.Right);
            days.VerticalAlignment = VerticalAlignment.Center;
            var share = Kit.Box(
                Kit.Text(row.Note, 20, lead ? Kit.Ink : Kit.Tertiary, mono: true), lead ? Kit.Lime : Kit.Paper, 0,
                lead ? new Thickness(8, 2, 8, 2) : default);
            share.HorizontalAlignment = HorizontalAlignment.Right;
            share.VerticalAlignment = VerticalAlignment.Center;

            stack.Children.Add(Kit.Line());
            stack.Children.Add(Below(0, Kit.Across(20, (64, mark), (-1, middle), (110, days), (110, share))));
            ((FrameworkElement)stack.Children[^1]).Margin = new Thickness(0, 20, 0, 20);
        }
        if (opener.More is { } more)
        {
            var names = Kit.Wrapped(Kit.Text(more.Name, 20, Quiet));
            var share = Kit.Text(more.Text, 20, Kit.Tertiary, mono: true);
            share.HorizontalAlignment = HorizontalAlignment.Right;
            stack.Children.Add(Kit.Line());
            var line = Kit.Across(20, (-1, names), (110, share));
            line.Margin = new Thickness(0, 16, 0, 16);
            stack.Children.Add(line);
        }
        return stack;
    }

    /// <summary>A day or a month of the period to a cell, as wide together whatever their number.</summary>
    private static Grid Strip(List<string> marks)
    {
        var gap = marks.Count > 12 ? 3 : 4;
        var radius = marks.Count > 12 ? 3 : 5;
        var cells = new List<FrameworkElement>();
        foreach (var mark in marks)
        {
            cells.Add(mark switch
            {
                "used" => Kit.Strip(22, Kit.Ink, radius),
                "other" => Kit.Strip(22, Kit.Pale, radius),
                "weekend" => Kit.Strip(22, Kit.HeatZero, radius),
                "toCome" => Kit.Dashed(22, radius),
                _ => Kit.Box(null, Kit.Paper, radius, stroke: 0xDCDCD5),
            });
            cells[^1].Height = 22;
        }
        var strip = Kit.Even(gap, cells);
        strip.Width = 390;
        strip.HorizontalAlignment = HorizontalAlignment.Left;
        return strip;
    }

    // The months of a year.

    private static List<(UIElement?, double)> Months(RecapMonths months)
    {
        var items = new List<(UIElement?, double)>
        {
            (Below(52, Kit.Text(months.Title, 34, Quiet)), 0),
            (Kit.Fit(Kit.Text(months.Name, 230, Kit.Ink, Kit.Bold, tracking: -50)), 0),
            (Below(34, Kit.Line(true)), 0),
        };
        // The rows share what height the rest leaves.
        var rows = new Grid { MaxHeight = 96 * months.Rows.Count, Margin = new Thickness(0, 12, 0, 12) };
        foreach (var month in months.Rows)
        {
            var name = Kit.Text(month.Name, 22, month.Tone == "best" ? Kit.Ink : Kit.Secondary,
                month.Tone == "best" ? Kit.Bold : Kit.Regular);
            name.VerticalAlignment = VerticalAlignment.Center;
            FrameworkElement bar;
            if (month.Tone == "toCome")
            {
                bar = Kit.Dashed(30, 4, width: 30);
            }
            else
            {
                var best = month.Tone == "best";
                bar = Kit.Block((StoryWidth - 104 - 16 - 150) * Math.Max(month.Fraction, 0.02), best ? 42 : 30,
                    best ? Kit.Ink : Kit.RestBar, 4);
            }
            bar.VerticalAlignment = VerticalAlignment.Center;
            var tokens = Kit.Text(month.Text, 18, Kit.Ink, mono: true);
            tokens.VerticalAlignment = VerticalAlignment.Center;
            var line = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 12 };
            line.Children.Add(bar);
            line.Children.Add(tokens);
            var row = Kit.Across(16, (104, name), (-1, line));
            rows.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
            Grid.SetRow(row, rows.RowDefinitions.Count - 1);
            rows.Children.Add(row);
        }
        items.Add((rows, 45 * months.Rows.Count));
        if (months.Split is { } split)
        {
            items.Add((Split(split), 0));
        }
        return items;
    }

    /// <summary>Weekdays against the weekend: one bar and a line under each end.</summary>
    private static StackPanel Split(RecapSplit split)
    {
        var bar = new Grid { ColumnSpacing = 4, Height = 44 };
        foreach (var part in split.Parts)
        {
            var width = StoryWidth * part.Fraction;
            var ink = part.Tone == "ink";
            var label = Kit.Text(
                width >= 180 ? part.Name : width >= 64 ? part.Text : "", 19, ink ? Kit.Paper : Kit.Ink);
            label.VerticalAlignment = VerticalAlignment.Center;
            label.HorizontalAlignment = ink ? HorizontalAlignment.Left : HorizontalAlignment.Right;
            label.Margin = new Thickness(14, 0, 14, 0);
            var slice = Kit.Box(label, Kit.Tone(part.Tone), 12);
            bar.ColumnDefinitions.Add(new ColumnDefinition
            {
                Width = new GridLength(Math.Max(part.Fraction, 0.001), GridUnitType.Star),
                MinWidth = 6,
            });
            Grid.SetColumn(slice, bar.ColumnDefinitions.Count - 1);
            bar.Children.Add(slice);
        }
        var right = Kit.Wrapped(Kit.Text(split.Right, 16, Kit.Tertiary));
        right.TextAlignment = TextAlignment.Right;
        var under = Kit.Even(24, new FrameworkElement[]
        {
            Kit.Wrapped(Kit.Text(split.Left, 16, Kit.Tertiary)), right,
        });
        var head = SectionHead(split.Title, split.Note);
        head.Margin = new Thickness(0, 10, 0, 0);
        return Kit.Down(12, Kit.Line(true), head, bar, under);
    }
}

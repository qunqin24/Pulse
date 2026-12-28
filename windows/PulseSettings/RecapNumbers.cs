using System;
using System.Collections.Generic;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.Foundation;

namespace Pulse.Settings;

/// <summary>Payback and the scorecard.</summary>
internal static partial class RecapCards
{
    private const double Ruler = 690;

    private static List<(UIElement?, double)> Payback(RecapPayback payback)
    {
        // As large as the room beside the box allows: a figure is wider than a comma.
        var ems = 0.0;
        foreach (var letter in payback.Cost)
        {
            ems += char.IsDigit(letter) || letter == '$' ? 0.56 : 0.3;
        }
        var cost = Kit.Fit(Kit.Text(payback.Cost, Math.Min(250, 656 / Math.Max(ems, 0.1)), Kit.Ink, Kit.Bold,
            tracking: -40));
        cost.VerticalAlignment = VerticalAlignment.Bottom;
        var box = Kit.Box(
            Kit.Down(4, Kit.Text(payback.Label, 20, Kit.LimeInk, Kit.Bold),
                Kit.Text(payback.Multiple, 84, Kit.Ink, Kit.Heavy, tracking: -30)),
            Kit.Lime, 20, new Thickness(24, 16, 24, 18));
        box.VerticalAlignment = VerticalAlignment.Bottom;

        var items = new List<(UIElement?, double)>
        {
            (Below(44, Kit.Wrapped(Kit.Text(payback.Line, 32, Quiet))), 0),
            (Kit.Across(20, (-1, cost), (0, box)), 0),
            (Below(34, Kit.Wrapped(Kit.Text(payback.Ratio, 20, Kit.Tertiary))), 0),
            (null, 20),
            (RulerOf(payback), 0),
            (null, 20),
        };

        var tiles = new List<FrameworkElement>();
        foreach (var tile in payback.Tiles)
        {
            var ink = tile.Tone == "ink";
            tiles.Add(Tile(tile.Tone, Kit.Column(
                (Kit.Fit(Kit.Text(tile.Label, 17, Caption(tile.Tone))), 0), (null, 0),
                (Kit.Fit(Kit.Text(tile.Value, 52, ink ? Kit.Lime : Kit.Ink, Kit.Bold, tracking: -30)), 0), (null, 0),
                (Kit.Fit(Kit.Text(tile.Note, 16, ink ? 0xB9B9B2 : Kit.Tertiary)), 0))));
        }
        if (tiles.Count > 0)
        {
            var row = Kit.Even(14, tiles);
            row.Height = 160;
            items.Add((row, 0));
            items.Add((null, 20));
        }

        if (payback.Cache is { } cache)
        {
            var list = Kit.Down(12, SectionHead(cache.Title, cache.Note));
            foreach (var row in cache.Rows)
            {
                var with = row.Tone == "with";
                list.Children.Add(Kit.Across(14,
                    (170, Kit.Fit(Kit.Text(row.Name, 19, Kit.Ink))),
                    (-1, Kit.Share(row.Fraction, 26, with ? Kit.Lime : Kit.RestBar, null, 6, 6)),
                    (120, Kit.Fit(Kit.Text(row.Text, 19, Kit.Ink, mono: true), HorizontalAlignment.Right))));
            }
            items.Add((list, 0));
            items.Add((null, 20));
        }

        if (payback.Models is { } models)
        {
            var list = Kit.Down(0, SectionHead(models.Title, models.Note));
            foreach (var row in models.Rows)
            {
                var mark = Kit.Box(Kit.Glyph(row.Icon, row.Letter, 24, Kit.Ink), Kit.White, 11, stroke: Kit.Hairline);
                mark.Width = 44;
                mark.Height = 44;
                var name = Kit.Fit(Kit.Text(row.Name, 24, Kit.Ink, Kit.Medium));
                var bar = Kit.Share(row.Fraction, 12, Kit.Tone(row.Tone), Kit.HeatZero, 4, 4);
                var value = Kit.Fit(Kit.Text(row.Text, 24, Kit.Ink, Kit.Semibold), HorizontalAlignment.Right);
                foreach (var part in new FrameworkElement[] { name, bar, value })
                {
                    part.VerticalAlignment = VerticalAlignment.Center;
                }
                var line = Kit.Across(16, (44, mark), (250, name), (-1, bar), (110, value));
                line.Margin = new Thickness(0, 13, 0, 0);
                list.Children.Add(line);
            }
            items.Add((list, 0));
            items.Add((null, 20));
        }

        if (payback.Daily is { } daily)
        {
            items.Add((Daily(daily), 0));
        }

        if (payback.Notes.Count > 0)
        {
            var notes = Kit.Down(4);
            foreach (var note in payback.Notes)
            {
                notes.Children.Add(Kit.Wrapped(Kit.Text(note, 15, Kit.Tertiary)));
            }
            items.Add((Below(16, notes), 0));
        }
        return items;
    }

    /// <summary>What was paid and what was used, on one scale.</summary>
    private static Canvas RulerOf(RecapPayback payback)
    {
        const double left = 110;
        var canvas = new Canvas { Width = StoryWidth, Height = 190 };
        void Label(RecapRow row, double top)
        {
            var name = Kit.Fit(Kit.Text(row.Name, 20, Kit.Secondary));
            var holder = new Grid { Width = left - 8, Height = 56 };
            name.VerticalAlignment = VerticalAlignment.Center;
            holder.Children.Add(name);
            Kit.Put(canvas, holder, 0, top);
        }
        void Amount(string text, double end, double top)
        {
            var holder = new Grid { Height = 56 };
            var amount = Kit.Text(text, 24, Kit.Ink, Kit.Semibold);
            amount.VerticalAlignment = VerticalAlignment.Center;
            holder.Children.Add(amount);
            Kit.Put(canvas, holder, left + end + 10, top);
        }

        var paid = Ruler * Math.Clamp(payback.Paid.Fraction, 0, 1);
        Label(payback.Paid, 0);
        var outline = Kit.Box(null, Kit.Paper, 8, stroke: Kit.Ink, line: 2);
        outline.Width = Math.Max(paid, 8);
        outline.Height = 56;
        Kit.Put(canvas, outline, left, 0);
        Amount(payback.Paid.Text, outline.Width, 0);

        var used = Ruler * Math.Clamp(payback.Used.Fraction, 0, 1);
        Label(payback.Used, 68);
        var at = left;
        var room = used - 2 * Math.Max(payback.Segments.Count - 1, 0);
        foreach (var segment in payback.Segments)
        {
            var width = Math.Max(1, room * (segment.Fraction ?? 0));
            Kit.Put(canvas, Kit.Block(width, 56, Kit.Tone(segment.Tone), 4), at, 68);
            at += width + 2;
        }
        Amount(payback.Used.Text, used, 68);

        Kit.Put(canvas, Kit.Block(Ruler, 1.5, Kit.Ink), left, 140);
        foreach (var tick in payback.Ticks)
        {
            var x = left + Ruler * (tick.Fraction ?? 0);
            var labelled = tick.Label.Length > 0;
            Kit.Put(canvas, Kit.Block(1.5, labelled ? 14 : 7, Kit.Ink), x - 0.75, 140);
            if (labelled)
            {
                Kit.Centre(canvas, Kit.Text(tick.Label, 14, Kit.Tertiary, mono: true), x, 170);
            }
        }
        return canvas;
    }

    private static StackPanel Daily(RecapChart daily)
    {
        var bars = new List<FrameworkElement>();
        foreach (var mark in daily.Bars)
        {
            FrameworkElement bar = mark.Fraction is { } share
                ? Kit.Strip(Math.Max(3, share * 90), Kit.Tone(mark.Tone), 3)
                : Kit.Dashed(12, 3);
            bar.VerticalAlignment = VerticalAlignment.Bottom;
            bars.Add(bar);
        }
        var row = Kit.Even(4, bars);
        row.Height = 90;
        var axis = new Canvas { Width = StoryWidth, Height = 18 };
        foreach (var label in daily.Axis)
        {
            // Kept inside the card at either end.
            var x = Math.Clamp(StoryWidth * (label.Fraction ?? 0), 24, StoryWidth - 24);
            Kit.Centre(axis, Kit.Text(label.Label, 14, Kit.Tertiary, mono: true), x, 9);
        }
        return Kit.Down(8, Kit.Line(true), Below(10, SectionHead(daily.Title, daily.Note)), row, axis);
    }

    // The scorecard.

    private static List<(UIElement?, double)> Scorecard(RecapScorecard score)
    {
        var headline = Kit.Down(0);
        foreach (var line in score.Headline)
        {
            var text = Kit.Rich(line, 84, Kit.Ink, Kit.Black, Kit.Black, true);
            text.LineHeight = 100;
            text.LineStackingStrategy = LineStackingStrategy.BlockLineHeight;
            // A day's or a week's headline is one sentence, which takes a second line rather than
            // being set small.
            if (score.Headline.Count == 1)
            {
                headline.Children.Add(text);
                continue;
            }
            text.TextWrapping = TextWrapping.NoWrap;
            headline.Children.Add(Kit.Fit(text));
        }
        var items = new List<(UIElement?, double)> { (Below(52, headline), 0), (null, 12) };
        void Section(FrameworkElement content)
        {
            content.Margin = new Thickness(0, 16, 0, 16);
            items.Add((Kit.Down(0, Kit.Line(), content), 0));
            items.Add((null, 0));
        }

        var total = Kit.Box(
            Kit.Figure(score.Total, score.Total.Number.Length > 4 ? 160 : 210,
                (score.Total.Number.Length > 4 ? 160 : 210) * 0.45, gap: 8),
            Kit.Lime, 8, new Thickness(14, 14, 14, 14));
        total.HorizontalAlignment = HorizontalAlignment.Left;
        var side = Kit.Down(10);
        if (score.Change.Length > 0)
        {
            var pill = Kit.Pill(Kit.Text(score.Change, 18, Kit.Lime, Kit.Semibold), Kit.Ink, 18, 14, 7);
            pill.HorizontalAlignment = HorizontalAlignment.Right;
            side.Children.Add(pill);
        }
        var label = Kit.Text(score.TotalLabel, 20, Kit.Secondary);
        label.HorizontalAlignment = HorizontalAlignment.Right;
        side.Children.Add(label);
        side.VerticalAlignment = VerticalAlignment.Bottom;
        Section(Kit.Across(20, (-1, Kit.Fit(total)), (0, side)));

        if (score.Money is { } money)
        {
            var amount = Kit.Text(money.Value, money.Value.Length > 6 ? 116 : 150, Kit.Ink, Kit.Bold,
                tracking: -40);
            amount.TextLineBounds = TextLineBounds.Tight;
            amount.Margin = new Thickness(0, 14, 0, 14);
            var value = Kit.Fit(amount);
            value.VerticalAlignment = VerticalAlignment.Bottom;
            var beside = Kit.Down(8, ScoreLine(money.Line), Kit.Text(money.Label, 20, Kit.Secondary));
            beside.VerticalAlignment = VerticalAlignment.Bottom;
            Section(Kit.Across(24, (-1, value), (0, beside)));
        }

        if (score.Cells.Count > 0)
        {
            var cells = new Grid { ColumnSpacing = 40, RowSpacing = 30 };
            cells.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            cells.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            for (var at = 0; at < score.Cells.Count; at++)
            {
                if (at % 2 == 0)
                {
                    cells.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
                }
                var cell = ScoreCellOf(score.Cells[at]);
                Grid.SetColumn(cell, at % 2);
                Grid.SetRow(cell, at / 2);
                // An odd one out takes the whole row.
                if (at % 2 == 0 && at == score.Cells.Count - 1)
                {
                    Grid.SetColumnSpan(cell, 2);
                }
                cells.Children.Add(cell);
            }
            Section(cells);
        }

        if (score.Strip is { } strip)
        {
            Section(ScoreStrip(strip));
        }

        if (score.Tools is { } tools)
        {
            var share = new Grid { ColumnSpacing = 3, Height = 16 };
            var legend = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 22 };
            foreach (var row in tools.Rows)
            {
                share.ColumnDefinitions.Add(new ColumnDefinition
                {
                    Width = new GridLength(Math.Max(row.Fraction, 0.012), GridUnitType.Star),
                });
                var slice = Kit.Strip(16, Kit.Tone(row.Tone), 8);
                slice.MinWidth = 16;
                Grid.SetColumn(slice, share.ColumnDefinitions.Count - 1);
                share.Children.Add(slice);
                var dot = Kit.Block(12, 12, Kit.Tone(row.Tone), 2);
                dot.VerticalAlignment = VerticalAlignment.Center;
                legend.Children.Add(Kit.Across(8, (0, dot), (0, Kit.Text(row.Name, 18, Kit.Ink)),
                    (0, Kit.Text(row.Text, 18, Kit.Secondary, mono: true))));
            }
            Section(Kit.Down(12, SectionHead(tools.Title, tools.Note), share, Kit.Fit(legend)));
        }

        var bottom = new List<FrameworkElement>();
        if (score.Model is { } model)
        {
            var name = Kit.Fit(Kit.Text(model.Name, 40, Kit.Ink, Kit.Bold));
            var part = Kit.Text(model.Text, 22, Kit.Secondary, mono: true);
            part.VerticalAlignment = VerticalAlignment.Bottom;
            bottom.Add(Kit.Down(6, Kit.Text(model.Note, 20, Kit.Secondary), Kit.Across(12, (-1, name), (0, part))));
        }
        if (score.Persona is { } persona)
        {
            var pill = Kit.Pill(Kit.Text(persona.Name, 22, Kit.Lime, Kit.Medium), Kit.Ink, 22, 18, 10);
            bottom.Add(Kit.Down(6, Kit.Text(persona.Text, 20, Kit.Secondary), pill));
        }
        if (bottom.Count > 0)
        {
            Section(Kit.Even(40, bottom));
        }

        var notes = Kit.Down(4);
        foreach (var note in score.Notes)
        {
            notes.Children.Add(Kit.Wrapped(Kit.Text(note, 15, Kit.Tertiary)));
        }
        items.Add((notes, 0));

        var pulse = Kit.Down(4, Kit.Text("Pulse", 32, Kit.Ink, Kit.Semibold),
            Kit.Text("github.com/qunqin24/Pulse", 17, Quiet, mono: true));
        pulse.VerticalAlignment = VerticalAlignment.Center;
        var closing = Kit.Wrapped(Kit.Text(score.Closing, 20, Kit.Tertiary));
        closing.MaxWidth = 260;
        closing.TextAlignment = TextAlignment.Right;
        closing.HorizontalAlignment = HorizontalAlignment.Right;
        closing.VerticalAlignment = VerticalAlignment.Center;
        items.Add((Below(16, Kit.Down(20, Kit.Line(true),
            Kit.Across(18, (0, Kit.Mark(72)), (-1, pulse), (0, closing)))), 0));
        return items;
    }

    private static Canvas ScoreLine(IReadOnlyList<double?> values)
    {
        const double width = 200;
        const double height = 54;
        var canvas = new Canvas { Width = width, Height = height };
        var step = values.Count > 1 ? width / (values.Count - 1) : width;
        Polyline? line = null;
        for (var at = 0; at < values.Count; at++)
        {
            if (values[at] is not { } value)
            {
                line = null;
                continue;
            }
            var point = new Point(at * step, height - 6 - Math.Clamp(value, 0, 1) * (height - 12));
            if (line is null)
            {
                line = new Polyline
                {
                    Stroke = Kit.Brush(Kit.Ink),
                    StrokeThickness = 2.5,
                    StrokeLineJoin = PenLineJoin.Round,
                };
                canvas.Children.Add(line);
                Kit.Circle(canvas, point.X, point.Y, 3, Kit.Paper, Kit.Ink, 2);
            }
            line.Points.Add(point);
            if (at == values.Count - 1)
            {
                Kit.Circle(canvas, point.X, point.Y, 3, Kit.Paper, Kit.Ink, 2);
            }
        }
        return canvas;
    }

    private static StackPanel ScoreCellOf(RecapScoreCell cell)
    {
        var size = cell.Word ? 56 : cell.Figure.Number.Length > 4 ? 76 : 110;
        var figure = Kit.Fit(Kit.Figure(cell.Figure, size, size * 0.45, gap: 6));
        figure.Height = 84;
        var picture = cell.Picture switch
        {
            "pips" => Pips(cell.Bars),
            "note" => Kit.Wrapped(Kit.Text(cell.Note, 18, Kit.Tertiary)),
            "hours" => MiniHours(cell.Bars),
            "meter" => Meter(cell.Meter),
            _ => (FrameworkElement?)null,
        };
        var holder = new Grid { Height = 56 };
        if (picture is not null)
        {
            picture.VerticalAlignment = VerticalAlignment.Bottom;
            picture.HorizontalAlignment = HorizontalAlignment.Left;
            holder.Children.Add(picture);
        }
        return Kit.Down(8, figure, holder, Kit.Wrapped(Kit.Text(cell.Label, 20, Kit.Secondary)));
    }

    /// <summary>A dot a day, or a month.</summary>
    private static FrameworkElement Pips(List<RecapMark> marks)
    {
        var columns = marks.Count <= 7 ? Math.Max(marks.Count, 1) : marks.Count <= 12 ? 6 : 11;
        var side = marks.Count <= 7 ? 16 : marks.Count <= 12 ? 14 : 9;
        var canvas = new Canvas
        {
            Width = columns * (side + 5) - 5,
            Height = (marks.Count + columns - 1) / columns * (side + 5) - 5,
        };
        for (var at = 0; at < marks.Count; at++)
        {
            var tone = marks[at].Tone;
            var x = at % columns * (side + 5);
            var y = at / columns * (side + 5);
            if (tone == "future")
            {
                Kit.Circle(canvas, x + side / 2.0, y + side / 2.0, side / 2.0, null, 0xCFCFC8, 1.5);
            }
            else
            {
                Kit.Circle(canvas, x + side / 2.0, y + side / 2.0, side / 2.0,
                    tone == "quiet" ? Kit.Pale : tone == "best" ? Kit.Lime : Kit.Ink, null);
            }
        }
        return canvas;
    }

    private static FrameworkElement MiniHours(List<RecapMark> marks)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 2, Height = 54 };
        foreach (var mark in marks)
        {
            var bar = Kit.Block(5, Math.Max(2, (mark.Fraction ?? 0) * 54), Kit.Tone(mark.Tone), 2);
            bar.VerticalAlignment = VerticalAlignment.Bottom;
            row.Children.Add(bar);
        }
        return row;
    }

    private static FrameworkElement Meter(double share)
    {
        const double width = 200;
        var canvas = new Canvas { Width = width, Height = 12 };
        var filled = width * Math.Clamp(share, 0, 1);
        Kit.Put(canvas, Kit.Block(width, 12, Kit.HeatZero, 6), 0, 0);
        if (filled > 0)
        {
            Kit.Put(canvas, Kit.Block(Math.Max(filled, 12), 12, Kit.Lime, 6), 0, 0);
            Kit.Put(canvas, Kit.Block(2, 12, Kit.Ink), Math.Max(filled, 12) - 2, 0);
        }
        return canvas;
    }

    private static StackPanel ScoreStrip(RecapChart strip)
    {
        var year = strip.Bars.Count <= 12;
        var gap = year ? 12 : 5;
        var radius = year ? 8 : 5;
        var bars = new List<FrameworkElement>();
        foreach (var mark in strip.Bars)
        {
            var area = new Grid { Height = 116 };
            if (mark.Tone == "future")
            {
                var dashed = Kit.Dashed(116, radius, 0xCFCFC8);
                area.Children.Add(dashed);
            }
            else
            {
                area.Children.Add(Kit.Strip(116, 0xE6E6DF, radius));
                if (mark.Fraction is { } share && share > 0)
                {
                    var bar = Kit.Strip(Math.Max(6, share * 116), mark.Tone == "best" ? Kit.Ink : Kit.Lime, radius);
                    bar.VerticalAlignment = VerticalAlignment.Bottom;
                    area.Children.Add(bar);
                }
            }
            bars.Add(area);
        }
        var axis = new Canvas { Width = StoryWidth, Height = 20 };
        var step = (StoryWidth + gap) / Math.Max(strip.Bars.Count, 1);
        foreach (var label in strip.Axis)
        {
            var x = Math.Clamp((label.Fraction ?? 0) * step + (step - gap) / 2, 14, StoryWidth - 14);
            Kit.Centre(axis, Kit.Text(label.Label, 16, Kit.Tertiary, mono: true), x, 10);
        }
        return Kit.Down(12, SectionHead(strip.Title, strip.Note), Kit.Even(gap, bars), axis);
    }
}

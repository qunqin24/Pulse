using System;
using System.Collections.Generic;
using System.Globalization;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Pulse.Settings;

/// <summary>The one-page summary. A row is drawn only when the core sends its facts, and the rows that are
/// drawn share the height between them.</summary>
internal static partial class RecapCards
{
    private const double PosterWidth = 952;

    private static Grid Poster(RecapCard card, RecapPoster poster)
    {
        var items = new List<(UIElement?, double)>
        {
            (PosterHeader(poster), 0),
            (PosterHero(poster), 0),
        };
        void Row(UIElement? row)
        {
            if (row is not null)
            {
                items.Add((null, 20));
                items.Add((row, 0));
            }
        }
        Row(PosterMoney(poster));
        Row(PosterShape(poster));
        Row(poster.Models is { } models ? PosterModels(models) : null);
        Row(PosterTiles(poster));
        Row(PosterLow(poster));
        items.Add((null, 20));

        var feet = Kit.Down(2);
        foreach (var note in card.Footnotes)
        {
            feet.Children.Add(Kit.Wrapped(Kit.Text(note, 14, Kit.Tertiary)));
        }
        var sign = Kit.Text("PULSE · RECAP", 14, Kit.Tertiary, mono: true, tracking: 86);
        sign.VerticalAlignment = VerticalAlignment.Bottom;
        items.Add((Kit.Across(16, (-1, feet), (0, sign)), 0));

        var page = new Grid();
        page.Children.Add(new Shrink(Kit.Column(items.ToArray())) { Margin = new Thickness(64, 64, 64, 56) });
        return page;
    }

    private static Grid PosterHeader(RecapPoster poster)
    {
        var name = Kit.Text("Pulse", 26, Kit.Ink, Kit.Semibold);
        name.Margin = new Thickness(14, 0, 0, 0);
        name.VerticalAlignment = VerticalAlignment.Center;
        var period = Kit.Text(poster.Label, 16, Kit.Secondary, mono: true, tracking: 81);
        period.Margin = new Thickness(20, 0, 0, 0);
        period.VerticalAlignment = VerticalAlignment.Center;
        var left = new StackPanel { Orientation = Orientation.Horizontal };
        left.Children.Add(Kit.Mark(46));
        left.Children.Add(name);
        left.Children.Add(period);
        Border? persona = null;
        if (poster.Persona.Length > 0)
        {
            var glyph = Kit.Persona(poster.PersonaKind, 16);
            glyph.VerticalAlignment = VerticalAlignment.Center;
            var title = Kit.Text(poster.Persona, 17, Kit.Paper, Kit.Medium);
            title.VerticalAlignment = VerticalAlignment.Center;
            persona = Kit.Pill(Kit.Across(8, (0, glyph), (0, title)), Kit.Ink, 17, 18, 10);
            persona.VerticalAlignment = VerticalAlignment.Center;
        }
        return Kit.Ends(left, persona);
    }

    private static StackPanel PosterHero(RecapPoster poster)
    {
        var kicker = Kit.Wrapped(Kit.Text(poster.Kicker, 22, Kit.Secondary));

        var figure = Kit.Figure(poster.Total, 230, 110, gap: 14);
        var bar = Kit.Strip(86, Kit.Lime, 6);
        bar.VerticalAlignment = VerticalAlignment.Bottom;
        bar.Margin = new Thickness(-8, 0, -14, 4);
        var total = new Grid { VerticalAlignment = VerticalAlignment.Bottom };
        total.Children.Add(bar);
        total.Children.Add(figure);

        var beside = Kit.Down(10, Kit.Text("TOKENS", 18, Kit.Secondary, mono: true, tracking: 78));
        if (poster.Change is { } change)
        {
            var value = Kit.Text(change.Value, 17, Kit.Lime, Kit.Semibold);
            var versus = Kit.Text(change.Versus, 17, Kit.Paper);
            beside.Children.Add(Kit.Pill(Kit.Across(5, (0, value), (0, versus)), Kit.Ink, 17, 12, 6));
        }
        beside.VerticalAlignment = VerticalAlignment.Bottom;
        beside.Margin = new Thickness(0, 0, 0, 14);

        // A long unit or comparison shrinks itself, and not the whole line.
        var figures = Kit.Fit(total);
        figures.MaxWidth = 660;
        figures.VerticalAlignment = VerticalAlignment.Bottom;
        var comparison = Kit.Fit(beside);
        comparison.VerticalAlignment = VerticalAlignment.Bottom;
        var line = Kit.Across(30, (0, figures), (-1, comparison));

        var summary = Kit.Wrapped(Kit.Text(poster.Summary, 20, Kit.BodyInk));
        summary.Margin = new Thickness(0, 30, 0, 0);

        var hero = Kit.Down(30, kicker, line, summary);
        hero.Margin = new Thickness(0, 34, 0, 0);
        return hero;
    }

    /// <summary>A white or coloured box with a hairline, as every part of the poster has.</summary>
    private static Border PosterBox(UIElement child, uint fill = Kit.White, double padding = 24, double sides = 26) =>
        Kit.Box(child, fill, 28, new Thickness(sides, padding, sides, padding),
            stroke: fill == Kit.White ? Kit.Hairline : fill);

    private static Grid? PosterMoney(RecapPoster poster)
    {
        if (poster.Money is not { } money)
        {
            return null;
        }
        var label = Kit.Text(money.Label, 17, Kit.Secondary);
        var amount = Kit.Text(money.Value, 72, Kit.Ink, Kit.Semibold, tracking: -30);
        amount.TextLineBounds = TextLineBounds.Tight;
        amount.Margin = new Thickness(0, 4, 0, 4);
        var value = Kit.Fit(amount);
        var line = Spark(money.Line, poster.Payback is null ? PosterWidth - 56 : (PosterWidth - 20) * 1.25 / 2.25 - 56, 46);
        var inside = Kit.Column((label, 0), (null, 4), (value, 0), (null, 4), (line, 0));
        var box = PosterBox(inside, padding: 26, sides: 28);

        Grid row;
        if (poster.Payback is { } payback)
        {
            var title = Kit.Text(payback.Label, 17, Kit.LimeInk);
            var multiple = Kit.Figure(
                new RecapNumber(payback.Value, payback.Unit), 84, 44, unitWeight: Kit.Semibold, tracking: -40, gap: 6);
            var bars = Kit.Down(7, Kit.Strip(8, Kit.Ink, 4), Kit.Share(poster.PaidShare, 8, Kit.Ink, null, 4));
            ((FrameworkElement)bars.Children[1]).Opacity = 0.28;
            bars.Children.Add(Kit.Fit(Kit.Text(payback.Note, 14, Kit.LimeInk)));
            var lime = PosterBox(
                Kit.Column((title, 0), (null, 6), (multiple, 0), (null, 12), (bars, 0)), Kit.Lime, 22, 28);
            row = Kit.Across(20, (-1.25, box), (-1, lime));
        }
        else
        {
            row = Kit.Across(0, (-1, box));
        }
        row.Height = 200;
        return row;
    }

    /// <summary>The cost of each day as an area under a line; a day with no figure breaks it.</summary>
    private static Canvas Spark(IReadOnlyList<double?> values, double width, double height)
    {
        var canvas = new Canvas { Width = width, Height = height };
        var step = values.Count > 1 ? width / (values.Count - 1) : width;
        var run = new List<Windows.Foundation.Point>();
        void Draw()
        {
            if (run.Count == 1)
            {
                run.Add(new Windows.Foundation.Point(run[0].X + 2, run[0].Y));
            }
            if (run.Count > 1)
            {
                var area = new Microsoft.UI.Xaml.Shapes.Polygon { Fill = Kit.Brush(Kit.Lime, 0.55) };
                area.Points.Add(new Windows.Foundation.Point(run[0].X, height));
                var line = new Microsoft.UI.Xaml.Shapes.Polyline
                {
                    Stroke = Kit.Brush(Kit.Ink),
                    StrokeThickness = 3,
                    StrokeLineJoin = Microsoft.UI.Xaml.Media.PenLineJoin.Round,
                };
                foreach (var point in run)
                {
                    area.Points.Add(point);
                    line.Points.Add(point);
                }
                area.Points.Add(new Windows.Foundation.Point(run[^1].X, height));
                canvas.Children.Add(area);
                canvas.Children.Add(line);
            }
            run.Clear();
        }
        for (var at = 0; at < values.Count; at++)
        {
            if (values[at] is { } value)
            {
                run.Add(new Windows.Foundation.Point(at * step, height - 6 - Math.Clamp(value, 0, 1) * (height - 12)));
            }
            else
            {
                Draw();
            }
        }
        Draw();
        return canvas;
    }

    private static Grid PosterTitle(string title, string note, uint color = Kit.Ink, double size = 20)
    {
        var name = Kit.Fit(Kit.Text(title, size, color, Kit.Semibold));
        var beside = Kit.Text(note, 14, color == Kit.Ink ? Kit.Tertiary : color, opacity: color == Kit.Ink ? 1 : 0.6);
        var side = Kit.Fit(beside);
        side.MaxWidth = 240;
        side.VerticalAlignment = VerticalAlignment.Bottom;
        return Kit.Ends(name, side);
    }

    private static Grid? PosterShape(RecapPoster poster)
    {
        var wide = poster.Calendar is not null && poster.Rhythm is null;
        FrameworkElement? shape = poster.Calendar is { } calendar ? PosterCalendar(calendar, wide)
            : poster.Week is { } week ? PosterWeek(week, poster.Rhythm is null)
            : poster.Months is { } months ? PosterMonths(months)
            : null;
        var rhythm = poster.Rhythm is { } hours ? PosterRhythm(hours) : null;
        if (shape is null && rhythm is null)
        {
            return null;
        }
        var row = shape is not null && rhythm is not null
            ? Kit.Across(20, (-1, shape), (-1, rhythm))
            : Kit.Across(0, (-1, shape ?? rhythm));
        row.Height = poster.Rhythm is null && poster.Calendar is not null ? 520 : 330;
        return row;
    }

    private static Border PosterCalendar(RecapGrid calendar, bool wide)
    {
        var rows = (calendar.Cells.Count + 6) / 7;
        var height = wide ? 54 : rows > 5 ? 30 : 36;
        var gap = wide ? 12 : rows > 5 ? 6 : 8;
        var days = CalendarCells(calendar, height, gap, 9, false);
        var inside = Kit.Column((PosterTitle(calendar.Title, calendar.Note), 0), (null, 8), (days, 0));
        return PosterBox(inside);
    }

    /// <summary>A week's seven days in a row, in the week's own order, each under its weekday and over its
    /// date.</summary>
    private static Border PosterWeek(RecapGrid week, bool wide)
    {
        double side = wide ? 104 : 52;
        double text = wide ? 18 : 13;
        var row = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = wide ? 18 : 6,
            HorizontalAlignment = HorizontalAlignment.Center,
        };
        for (var at = 0; at < week.Cells.Count; at++)
        {
            var day = week.Cells[at];
            var heading = Kit.Fit(
                Kit.Text(at < week.Headings.Count ? week.Headings[at] : "", text, Kit.Secondary),
                HorizontalAlignment.Center);
            var square = new Grid { Width = side, Height = side };
            if (day.Kind is "toCome" or "before")
            {
                square.Children.Add(Kit.Dashed(side, 9));
            }
            else
            {
                square.Children.Add(Kit.Strip(side, day.Kind == "quiet" ? Kit.HeatZero : Kit.HeatColor(day.Heat), 9));
            }
            if (day.Busiest)
            {
                var ring = Kit.Box(null, Kit.Paper, 11, stroke: Kit.Ink, line: 2);
                ring.Background = null;
                ring.Margin = new Thickness(-4);
                square.Children.Add(ring);
            }
            var number = Kit.Text(day.Day.ToString(CultureInfo.InvariantCulture), text, Kit.Tertiary, mono: true);
            number.HorizontalAlignment = HorizontalAlignment.Center;
            var column = Kit.Down(10, heading, square, number);
            column.Width = side;
            row.Children.Add(column);
        }
        return PosterBox(Kit.Column((PosterTitle(week.Title, week.Note), 0), (null, 8), (row, 0), (null, 0)));
    }

    private static Border PosterMonths(RecapChart months)
    {
        var bars = new List<FrameworkElement>();
        foreach (var month in months.Bars)
        {
            var column = new Grid();
            column.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
            column.RowDefinitions.Add(new RowDefinition { Height = new GridLength(22) });
            FrameworkElement bar = month.Fraction is { } share
                ? Kit.Strip(Math.Max(3, share * 196), Kit.Tone(month.Tone), 5)
                : Kit.Dashed(24, 5);
            bar.VerticalAlignment = VerticalAlignment.Bottom;
            column.Children.Add(bar);
            var label = Kit.Text(month.Label, 14, Kit.Tertiary);
            label.HorizontalAlignment = HorizontalAlignment.Center;
            label.VerticalAlignment = VerticalAlignment.Bottom;
            Grid.SetRow(label, 1);
            column.Children.Add(label);
            bars.Add(column);
        }
        var chart = Kit.Even(6, bars);
        chart.Height = 228;
        return PosterBox(Kit.Column((PosterTitle(months.Title, months.Note), 0), (null, 8), (chart, 0)));
    }

    private static Border PosterRhythm(RecapRhythm rhythm)
    {
        var clock = new Canvas { Width = 236, Height = 236 };
        Kit.Circle(clock, 118, 118, 28, null, Kit.Paper, 1, 0.12);
        for (var hour = 0; hour < rhythm.Hours.Count; hour++)
        {
            var mark = rhythm.Hours[hour];
            var share = mark.Fraction ?? 0;
            var lit = mark.Tone == "lit";
            clock.Children.Add(Kit.Spoke(
                118, 118, 54, 54 + 62 * (0.12 + 0.88 * share), hour * 15 - 90, lit ? Kit.Lime : Kit.DarkRest,
                7, true, lit ? 1 : 0.38 + 0.62 * share));
        }
        for (var quarter = 0; quarter < 4; quarter++)
        {
            var angle = (quarter * 90 - 90) * Math.PI / 180;
            Kit.Centre(clock, Kit.Text((quarter * 6).ToString(CultureInfo.InvariantCulture), 11, Kit.RestLabel, mono: true),
                118 + 40 * Math.Cos(angle), 118 + 40 * Math.Sin(angle));
        }
        Kit.Put(clock, Kit.Persona(rhythm.Persona, 30), 103, 103);
        var line = Kit.Fit(Kit.Text(rhythm.Line, 16, Kit.Paper, opacity: 0.72), HorizontalAlignment.Center);
        line.VerticalAlignment = VerticalAlignment.Bottom;
        var title = PosterTitle(rhythm.Title, rhythm.Peak, Kit.Paper);
        title.VerticalAlignment = VerticalAlignment.Top;
        // The circle reaches into the title's line, between the title and the hour.
        var dial = new Viewbox { Child = clock, Margin = new Thickness(0, 8, 0, 26) };
        var inside = new Grid();
        inside.Children.Add(dial);
        inside.Children.Add(title);
        inside.Children.Add(line);
        return PosterBox(inside, Kit.Ink);
    }

    private static Border PosterModels(RecapBlock models)
    {
        var rows = Kit.Down(16, PosterTitle(models.Title, models.Note));
        for (var at = 0; at < models.Rows.Count; at++)
        {
            var row = models.Rows[at];
            var rank = Kit.Text((at + 1).ToString("00", CultureInfo.InvariantCulture), 15, Kit.Faint, mono: true);
            var name = Kit.Text(row.Name, 19, Kit.Ink, Kit.Medium);
            name.TextTrimming = TextTrimming.CharacterEllipsis;
            var bar = Kit.Share(row.Fraction, 14, Kit.Tone(row.Tone), Kit.Track, 7, 4);
            var share = Kit.Text(row.Text, 16, Kit.Ink, mono: true);
            share.HorizontalAlignment = HorizontalAlignment.Right;
            foreach (var part in new FrameworkElement[] { rank, name, bar, share })
            {
                part.VerticalAlignment = VerticalAlignment.Center;
            }
            rows.Children.Add(Kit.Across(12, (28, rank), (210, name), (-1, bar), (58, share)));
        }
        return PosterBox(rows);
    }

    private static Grid? PosterTiles(RecapPoster poster)
    {
        var tiles = new List<FrameworkElement>();
        if (poster.Agents is { } agents)
        {
            tiles.Add(PosterAgents(agents));
        }
        if (poster.Cache is { } cache)
        {
            var saved = Kit.Rich(cache.Saved, 15, Kit.Paper, Kit.Regular, Kit.Bold, false, 0.72);
            var value = Kit.Fit(Kit.Text(cache.Value, 76, Kit.Lime, Kit.Semibold, tracking: -30));
            tiles.Add(PosterBox(Kit.Column(
                (Kit.Fit(Kit.Text(cache.Title, 18, Kit.Paper, Kit.Semibold)), 0), (value, 0),
                (new Shrink(saved), 20)), Kit.Ink, 22, 24));
        }
        if (poster.Streak is { } streak)
        {
            var figure = Kit.Figure(
                new RecapNumber(streak.Value, streak.Unit), 76, 28, weight: Kit.Semibold, unitWeight: Kit.Semibold);
            var flame = Kit.Flame(36);
            flame.VerticalAlignment = VerticalAlignment.Bottom;
            tiles.Add(PosterBox(Kit.Column(
                (Kit.Fit(Kit.Text(streak.Label, 18, Kit.Ink, Kit.Semibold)), 0), (null, 0),
                (Kit.Ends(figure, flame), 0), (null, 0),
                (Kit.Wrapped(Kit.Text(streak.Note, 15, Kit.Secondary)), 0)), Kit.White, 22, 24));
        }
        if (tiles.Count == 0)
        {
            return null;
        }
        var row = Kit.Even(20, tiles);
        row.Height = 236;
        return row;
    }

    private static Border PosterAgents(RecapBlock agents)
    {
        var ring = new Canvas { Width = 96, Height = 96, VerticalAlignment = VerticalAlignment.Center };
        var from = -90.0;
        foreach (var row in agents.Rows)
        {
            var sweep = Math.Clamp(row.Fraction, 0, 1) * 360;
            var gap = agents.Rows.Count > 1 ? Math.Min(3, sweep / 2) : 0;
            if (sweep > 0)
            {
                ring.Children.Add(Kit.Arc(
                    48, 48, 41.5, from + gap / 2, from + Math.Min(sweep - gap / 2, 359.9), Kit.Tone(row.Tone), 13,
                    false));
            }
            from += sweep;
        }
        Kit.Centre(ring, Kit.Text(agents.Note, 13, Kit.Ink, mono: true), 48, 48);
        var legend = Kit.Down(8);
        legend.VerticalAlignment = VerticalAlignment.Center;
        foreach (var row in agents.Rows)
        {
            var dot = Kit.Block(10, 10, Kit.Tone(row.Tone), 5);
            dot.VerticalAlignment = VerticalAlignment.Center;
            var name = Kit.Text(row.Name, 14, Kit.Ink);
            name.TextTrimming = TextTrimming.CharacterEllipsis;
            legend.Children.Add(Kit.Across(7, (0, dot), (-1, name), (0, Kit.Text(row.Text, 14, Kit.Secondary, mono: true))));
        }
        return PosterBox(Kit.Column(
            (Kit.Fit(Kit.Text(agents.Title, 18, Kit.Ink, Kit.Semibold)), 0), (null, 8),
            (Kit.Across(14, (0, ring), (-1, legend)), 0), (null, 0)), Kit.White, 22, 24);
    }

    private static Grid? PosterLow(RecapPoster poster)
    {
        var tiles = new List<FrameworkElement>();
        if (poster.Busiest is { } busiest)
        {
            var figure = Kit.Figure(busiest.Figure, 46, 24, weight: Kit.Semibold, gap: 4);
            var cost = Kit.Text(busiest.Cost, 20, Kit.Secondary);
            cost.VerticalAlignment = VerticalAlignment.Bottom;
            var left = Kit.Down(12, Kit.Across(10, (0, figure), (0, cost)));
            left.VerticalAlignment = VerticalAlignment.Bottom;
            var bars = new List<FrameworkElement>();
            foreach (var mark in busiest.Bars)
            {
                var bar = Kit.Strip(Math.Max(3, (mark.Fraction ?? 0) * 72), mark.Tone == "lime" ? Kit.Lime : 0xE9E9E3, 6);
                bar.VerticalAlignment = VerticalAlignment.Bottom;
                bars.Add(bar);
            }
            var chart = Kit.Even(5, bars);
            chart.Height = 72;
            tiles.Add(PosterBox(Kit.Column(
                (PosterTitle(busiest.Title, busiest.Day, size: 18), 0), (null, 8),
                (Kit.Across(18, (0, left), (-1, chart)), 0)), Kit.White, 22, 24));
        }
        if (poster.Projects is { } projects)
        {
            var rows = Kit.Down(8, PosterTitle(projects.Title, "", size: 18));
            for (var at = 0; at < projects.Rows.Count; at++)
            {
                var row = projects.Rows[at];
                var rank = Kit.Text((at + 1).ToString("00", CultureInfo.InvariantCulture), 14, Kit.Faint, mono: true);
                var name = Kit.Text(row.Name, 18, Kit.Ink, Kit.Medium);
                name.TextTrimming = TextTrimming.CharacterEllipsis;
                var sessions = Kit.Text(row.Note, 15, Kit.Tertiary);
                var share = Kit.Text(row.Text, 15, Kit.Ink, mono: true);
                share.HorizontalAlignment = HorizontalAlignment.Right;
                rows.Children.Add(Kit.Across(10, (24, rank), (-1, name), (0, sessions), (48, share)));
            }
            tiles.Add(PosterBox(rows, Kit.White, 22, 24));
        }
        if (tiles.Count == 0)
        {
            return null;
        }
        var line = Kit.Even(20, tiles);
        line.Height = 206;
        return line;
    }
}

using System;
using System.Collections.Generic;
using System.Globalization;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Pulse.Settings;

/// <summary>The calendar of a month or a year and the timetable.</summary>
internal static partial class RecapCards
{
    /// <summary>Seven columns of days under their weekdays.</summary>
    /// <param name="side">The width of a cell, or NaN for the width there is.</param>
    /// <param name="card">The calendar card, whose cells carry the date and the tokens.</param>
    private static Grid CalendarCells(
        RecapGrid month, double height, double gap, double radius, bool card, double side = double.NaN,
        bool square = true)
    {
        if (square && double.IsNaN(side))
        {
            side = height;
        }
        var grid = new Grid { RowSpacing = gap, ColumnSpacing = gap };
        for (var column = 0; column < 7; column++)
        {
            grid.ColumnDefinitions.Add(new ColumnDefinition
            {
                Width = double.IsNaN(side) ? new GridLength(1, GridUnitType.Star) : new GridLength(side),
            });
        }
        grid.HorizontalAlignment = double.IsNaN(side) ? HorizontalAlignment.Stretch : HorizontalAlignment.Center;
        var head = month.Headings.Count > 0 ? 1 : 0;
        var rows = (month.Cells.Count + 6) / 7;
        for (var row = 0; row < rows + head; row++)
        {
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        }
        for (var column = 0; column < month.Headings.Count && column < 7; column++)
        {
            var heading = Kit.Fit(
                Kit.Text(month.Headings[column], card ? 16 : 13, card ? Kit.Tertiary : Kit.Secondary),
                HorizontalAlignment.Center);
            Grid.SetColumn(heading, column);
            grid.Children.Add(heading);
        }
        for (var at = 0; at < month.Cells.Count; at++)
        {
            var cell = CalendarCell(month.Cells[at], height, radius, card);
            Grid.SetColumn(cell, at % 7);
            Grid.SetRow(cell, at / 7 + head);
            grid.Children.Add(cell);
        }
        return grid;
    }

    private static FrameworkElement CalendarCell(RecapCell day, double height, double radius, bool card)
    {
        var holder = new Grid { Height = height };
        if (day.Kind == "blank")
        {
            return holder;
        }
        if (day.Kind == "before" || (card && day.Kind == "quiet"))
        {
            holder.Children.Add(Kit.Dashed(height, radius));
        }
        else
        {
            holder.Children.Add(Kit.Strip(height, day.Busiest && card ? Kit.Ink
                : day.Kind == "quiet" ? Kit.HeatZero : Kit.HeatColor(day.Heat), radius));
        }
        if (day.Busiest && !card)
        {
            var ring = Kit.Box(null, Kit.Paper, radius + 2, stroke: Kit.Ink, line: 2);
            ring.Background = null;
            ring.Margin = new Thickness(-4);
            ring.Height = height + 8;
            holder.Children.Add(ring);
        }
        if (card)
        {
            var quiet = day.Kind != "used";
            // The busiest day is on ink, and so is any other day with as many tokens.
            var dark = day.Busiest || (!quiet && day.Heat >= 4);
            var color = dark ? Kit.Lime : quiet ? Kit.Faint : Kit.Ink;
            var number = Kit.Text(day.Day.ToString(CultureInfo.InvariantCulture), 20, color, Kit.Semibold);
            var inside = Kit.Column(
                (number, 0), (null, 0),
                (Kit.Fit(Kit.Text(day.Text, 13, color, mono: true, opacity: dark ? 1 : 0.75)), 0));
            inside.Margin = new Thickness(12, 8, 8, 8);
            holder.Children.Add(inside);
        }
        return holder;
    }

    private static Grid Hero(RecapHero hero, double size, double unit, double top)
    {
        var bar = Kit.Strip(size * 0.38, Kit.Lime, 6);
        bar.VerticalAlignment = VerticalAlignment.Bottom;
        bar.Margin = new Thickness(-8, 0, -14, 4);
        var total = new Grid { HorizontalAlignment = HorizontalAlignment.Left };
        total.Children.Add(bar);
        total.Children.Add(Kit.Figure(hero.Total, size, unit, gap: 10));

        var side = Kit.Down(10);
        if (hero.Change.Length > 0)
        {
            var pill = Kit.Pill(Kit.Text(hero.Change, 18, Kit.Lime, Kit.Semibold), Kit.Ink, 18, 14, 7);
            pill.HorizontalAlignment = HorizontalAlignment.Right;
            side.Children.Add(pill);
        }
        var tokens = Kit.Text(hero.Tokens, 20, Quiet, mono: true, tracking: 40);
        tokens.HorizontalAlignment = HorizontalAlignment.Right;
        side.Children.Add(tokens);
        side.VerticalAlignment = VerticalAlignment.Bottom;
        side.Margin = new Thickness(0, 0, 0, 14);

        var line = Kit.Down(30, Kit.Wrapped(Kit.Text(hero.Line, 32, Quiet)),
            Kit.Across(24, (-1, Kit.Fit(total)), (0, side)));
        line.Margin = new Thickness(0, top, 0, 0);
        var grid = new Grid();
        grid.Children.Add(line);
        return grid;
    }

    private static Grid Tiles(RecapTiles tiles)
    {
        var all = new List<FrameworkElement>();
        var active = tiles.Active;
        var ring = new Canvas { Width = 84, Height = 84, VerticalAlignment = VerticalAlignment.Center };
        var slice = 360.0 / Math.Max(active.Segments, 1);
        var gap = Math.Min(3.5, slice * 0.3);
        for (var at = 0; at < active.Segments; at++)
        {
            var from = -90 + at * slice;
            ring.Children.Add(Kit.Arc(42, 42, 37.5, from + gap / 2, from + Math.Min(slice - gap / 2, 359.9),
                at < active.Filled ? Kit.Ink : Kit.Pale, 9, false));
        }
        var figure = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
        figure.Children.Add(Kit.Text(active.Number, 48, Kit.Ink, Kit.Bold, tracking: -30));
        var total = Kit.Text(active.Total, 22, Kit.Tertiary);
        total.VerticalAlignment = VerticalAlignment.Bottom;
        total.Margin = new Thickness(0, 0, 0, 7);
        figure.Children.Add(total);
        var words = Kit.Down(4, Kit.Fit(Kit.Text(active.Label, 17, Kit.Secondary)), Kit.Fit(figure));
        words.VerticalAlignment = VerticalAlignment.Center;
        all.Add(Tile("white", Kit.Across(14, (84, ring), (-1, words))));

        if (tiles.Streak is { } chain)
        {
            var days = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 5 };
            // Only as many as the tile has room for, ending with the last.
            var shown = Math.Min(chain.Days.Count, 9);
            for (var at = chain.Days.Count - shown; at < chain.Days.Count; at++)
            {
                days.Children.Add(Kit.Box(null, chain.Days[at] ? Kit.Lime : Kit.HeatZero, 6,
                    stroke: chain.Days[at] ? Kit.Ink : null, line: 2));
                var square = (FrameworkElement)days.Children[^1];
                square.Width = 22;
                square.Height = 22;
            }
            var dates = Kit.Ends(
                Kit.Text(chain.First, 14, Kit.Tertiary, mono: true), Kit.Text(chain.Last, 14, Kit.Tertiary, mono: true));
            all.Add(Tile("white", Kit.Column(
                (Kit.Fit(Kit.Text(chain.Label, 17, Kit.Secondary)), 0),
                (Below(10, Kit.Figure(new RecapNumber(chain.Number, chain.Unit), 48, 24, unitWeight: Kit.Bold,
                    gap: 6)), 0),
                (null, 4), (Kit.Fit(days), 0), (Below(4, dates), 0))));
        }
        if (tiles.Busiest is { } busiest)
        {
            all.Add(Tile("ink", Kit.Column(
                (Kit.Fit(Kit.Text(busiest.Label, 17, Caption("ink"))), 0),
                (Below(10, Kit.Figure(new RecapNumber(busiest.Value, busiest.Unit), 48, 24, Kit.Lime,
                    unitWeight: Kit.Bold, gap: 6)), 0),
                (null, 4), (Kit.Fit(Kit.Text(busiest.Note, 16, Kit.Paper, opacity: 0.72)), 0))));
        }
        var grid = Kit.Even(14, all);
        grid.Height = 190;
        return grid;
    }

    private static List<(UIElement?, double)> Calendar(RecapCalendar calendar)
    {
        var month = calendar.Grid;
        var rows = (month.Cells.Count + 6) / 7;
        var items = new List<(UIElement?, double)>
        {
            (Hero(calendar.Hero, 240, 116, 44), 0),
            (null, 24),
            (Kit.Down(12, SectionHead(month.Title, month.Note),
                CalendarCells(month, rows > 5 ? 74 : 86, 8, 12, true, square: false)), 0),
            (null, 24),
            (Tiles(calendar.Tiles), 0),
            (null, 24),
        };
        if (calendar.Weeks is { } weeks)
        {
            var list = Kit.Down(12, SectionHead(weeks.Title, weeks.Note));
            foreach (var week in weeks.Rows)
            {
                var best = week.Tone == "best";
                var color = best ? Kit.Ink : Kit.Secondary;
                var weight = best ? Kit.Bold : Kit.Regular;
                var range = Kit.Fit(Kit.Text(week.Name, 17, color, weight, mono: true));
                var bar = Kit.Share(week.Fraction, 22, best ? Kit.Ink : Kit.Lime, Kit.HeatZero, 6, 8);
                var value = Kit.Fit(Kit.Text(week.Text, 17, color, weight, mono: true), HorizontalAlignment.Right);
                list.Children.Add(Kit.Across(16, (170, range), (-1, bar), (110, value)));
            }
            items.Add((list, 0));
        }
        items.Add((null, 24));
        if (calendar.Split is { } split)
        {
            items.Add((Split(split), 0));
        }
        return items;
    }

    private static List<(UIElement?, double)> YearCalendar(RecapYearCalendar year)
    {
        var months = new Grid { ColumnSpacing = 30, RowSpacing = 18 };
        for (var column = 0; column < 3; column++)
        {
            months.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        }
        for (var at = 0; at < year.Months.Count; at++)
        {
            if (at % 3 == 0)
            {
                months.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            }
            var month = year.Months[at];
            var block = Kit.Down(8, Kit.Text(month.Title, 22, Kit.Ink, Kit.Semibold),
                CalendarCells(month, 33, 5, 8, false));
            // Six rows for every month, so that the three of a line are level.
            block.Height = 30 + 8 + 6 * 33 + 5 * 5;
            Grid.SetColumn(block, at % 3);
            Grid.SetRow(block, at / 3);
            months.Children.Add(block);
        }
        return new List<(UIElement?, double)>
        {
            (Hero(year.Hero, 190, 92, 40), 0),
            (null, 20),
            (Kit.Down(14, SectionHead(year.Title, year.Note), months), 0),
            (null, 20),
            (Tiles(year.Tiles), 0),
        };
    }

    // The timetable.

    private static List<(UIElement?, double)> Timetable(RecapTimetable timetable)
    {
        var peak = Kit.Figure(timetable.Peak, 230, 100, gap: 10);
        var glyphTitle = Kit.Text(timetable.Persona, 20, Kit.Lime, Kit.Medium);
        Border? persona = null;
        if (timetable.Persona.Length > 0)
        {
            persona = Kit.Pill(glyphTitle, Kit.Ink, 20, 18, 10);
            persona.Margin = new Thickness(0, 0, 0, 14);
        }
        var head = Kit.Across(20, (-1, Kit.Fit(peak)), (0, persona));

        var items = new List<(UIElement?, double)>
        {
            (Below(44, head), 0),
            (Below(26, Kit.Wrapped(Kit.Text(timetable.Line, 42, Kit.Ink, Kit.Heavy))), 0),
            (null, 20),
        };

        var stats = Kit.Down(0);
        foreach (var stat in timetable.Stats)
        {
            var block = Kit.Down(2, Kit.Fit(Kit.Text(stat.Label, 18, Kit.Secondary)),
                Kit.Fit(Kit.Text(stat.Value, 52, Kit.Ink, Kit.Bold, tracking: -30)),
                Kit.Wrapped(Kit.Text(stat.Note, 16, Kit.Tertiary)));
            block.Margin = new Thickness(0, 18, 0, 18);
            stats.Children.Add(Kit.Line());
            stats.Children.Add(block);
        }
        stats.VerticalAlignment = VerticalAlignment.Center;
        items.Add((Kit.Across(34, (460, Dial(timetable)), (-1, stats)), 0));
        items.Add((null, 20));

        if (timetable.Quarters is { } quarters)
        {
            var tiles = new List<FrameworkElement>();
            for (var at = 0; at < quarters.Rows.Count; at++)
            {
                var row = quarters.Rows[at];
                var lead = row.Tone == "lead";
                var color = lead ? Kit.Paper : Kit.Ink;
                var glyph = Kit.DayGlyph(at, 30, lead ? Kit.Lime : Kit.Ink);
                glyph.HorizontalAlignment = HorizontalAlignment.Left;
                var tile = Tile(lead ? "ink" : "white", Kit.Column(
                    (glyph, 0), (null, 2),
                    (Kit.Text(row.Note, 15, lead ? 0xB9B9B2 : Kit.Tertiary, mono: true), 0),
                    (Kit.Fit(Kit.Text(row.Name, 20, color, Kit.Medium)), 0),
                    (Below(10, Kit.Figure(new RecapNumber(row.Text, "%"), 54, 26, color, unitWeight: Kit.Bold, gap: 3)), 0),
                    (Below(10, Kit.Share(row.Fraction, 8, Kit.Lime, lead ? 0x34343Au : Kit.Track, 4)), 0)),
                    20, 18, 18);
                tile.Height = 194;
                tiles.Add(tile);
            }
            items.Add((Kit.Down(12, SectionHead(quarters.Title, quarters.Note), Kit.Even(14, tiles)), 0));
            items.Add((null, 20));
        }

        items.Add((HourBars(timetable.Bars), 0));
        items.Add((null, 20));

        if (timetable.Week is { } week)
        {
            var days = new List<FrameworkElement>();
            for (var at = 0; at < week.Bars.Count; at++)
            {
                var bar = week.Bars[at];
                var value = Kit.Fit(
                    Kit.Text(at < week.Axis.Count ? week.Axis[at].Label : "", 15, Kit.Secondary, mono: true),
                    HorizontalAlignment.Center);
                var area = new Grid { Height = 120 };
                FrameworkElement drawn = bar.Fraction is { } share
                    ? Kit.Strip(Math.Max(4, share * 120), Kit.Tone(bar.Tone), 8)
                    : Kit.Dashed(24, 8);
                drawn.VerticalAlignment = VerticalAlignment.Bottom;
                area.Children.Add(drawn);
                var name = Kit.Fit(Kit.Text(bar.Label, 20, Kit.Ink), HorizontalAlignment.Center);
                days.Add(Kit.Down(8, value, area, name));
            }
            items.Add((Kit.Down(12, Kit.Line(true), Below(10, SectionHead(week.Title, week.Note)),
                Kit.Even(14, days)), 0));
        }
        return items;
    }

    private static StackPanel HourBars(RecapChart chart)
    {
        var bars = new List<FrameworkElement>();
        var labels = new Canvas { Width = StoryWidth, Height = 18 };
        var step = (StoryWidth - 23 * 5) / 24;
        for (var hour = 0; hour < chart.Bars.Count; hour++)
        {
            var mark = chart.Bars[hour];
            var bar = Kit.Strip(Math.Max(3, (mark.Fraction ?? 0) * 120), Kit.Tone(mark.Tone), 4);
            bar.VerticalAlignment = VerticalAlignment.Bottom;
            bars.Add(bar);
            if (mark.Label.Length > 0)
            {
                Kit.Centre(labels, Kit.Text(mark.Label, 14, Kit.Tertiary, mono: true), hour * (step + 5) + step / 2, 9);
            }
        }
        var row = Kit.Even(5, bars);
        row.Height = 120;
        return Kit.Down(8, SectionHead(chart.Title, chart.Note), row, labels);
    }

    /// <summary>The day as a clock: a wedge an hour, as long as the hour was busy.</summary>
    private static Canvas Dial(RecapTimetable timetable)
    {
        var dial = new Canvas { Width = 460, Height = 460 };
        Kit.Circle(dial, 230, 230, 204, Kit.White, Kit.Hairline);
        for (var tick = 0; tick < 96; tick++)
        {
            var hour = tick % 4 == 0;
            dial.Children.Add(Kit.Spoke(230, 230, 196, hour ? 203 : 199, tick * 3.75 - 90,
                hour ? Kit.Ink : 0xC9C9C2, hour ? 2 : 1, false));
        }
        var top = 0.0;
        foreach (var value in timetable.Hours)
        {
            top = Math.Max(top, value);
        }
        for (var hour = 0; hour < timetable.Hours.Count; hour++)
        {
            var value = timetable.Hours[hour];
            var share = top > 0 ? value / top : 0;
            var outer = Math.Max(118 + 4, 118 + (182 - 118) * share);
            var color = hour == timetable.PeakHour ? Kit.Ink : value > 0 ? Kit.Lime : Kit.RestBar;
            dial.Children.Add(Kit.Wedge(230, 230, 118, outer, hour * 15 - 90 + 1.2, hour * 15 - 90 + 13.8, color));
        }
        dial.Children.Add(Kit.Spoke(230, 230, 0, 78, timetable.PeakHour * 15 - 90 + 7.5, Kit.Ink, 7, true));
        Kit.Circle(dial, 230, 230, 16, Kit.Ink, null);
        Kit.Circle(dial, 230, 230, 6, Kit.Lime, null);
        for (var quarter = 0; quarter < 4; quarter++)
        {
            var angle = (quarter * 90 - 90) * Math.PI / 180;
            Kit.Centre(dial, Kit.Text((quarter * 6).ToString("00", CultureInfo.InvariantCulture), 20, Kit.Tertiary,
                mono: true), 230 + 94 * Math.Cos(angle), 230 + 94 * Math.Sin(angle));
        }
        return dial;
    }
}

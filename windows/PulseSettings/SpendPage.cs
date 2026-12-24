using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text.Json;
using System.Threading.Tasks;
using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;

namespace Pulse.Settings;

/// <summary>
/// What the agents on this computer used, below the switches of the Token spend page. The core says what is on
/// it, block by block, and only a block that changed is drawn again.
/// </summary>
internal sealed class SpendPage
{
    private readonly Action<object> send;
    private readonly UIElement switches;

    // ---- Where the user is
    private readonly Grid back = new() { ColumnSpacing = 12, Margin = new Thickness(0, 4, 0, 0) };
    private readonly Button leave = Clear("back");
    private readonly TextBlock leaveTo = Parts.Text("", "BodyTextBlockStyle");
    private readonly ContentControl icon = new() { IsTabStop = false, VerticalAlignment = VerticalAlignment.Center };
    private readonly TextBlock name = Parts.Text("", "SubtitleTextBlockStyle");

    // ---- The span, which stays the same controls
    private readonly TextBlock title = Parts.Heading("");
    private readonly TextBlock counting = Parts.Text("", "BodyTextBlockStyle");
    private readonly TextBlock countingNote = Parts.Text("", "Note");
    private readonly ComboBox span = new() { MinWidth = 160 };
    private readonly Button rescan = new();
    private readonly StackPanel dates = new();
    private readonly TextBlock datesName = Parts.Text("", "BodyTextBlockStyle");
    private readonly CalendarDatePicker first = new();
    private readonly CalendarDatePicker last = new();
    private readonly StackPanel progress = new() { Spacing = 4, Margin = new Thickness(0, 8, 0, 0) };
    private readonly TextBlock step = Parts.Text("", "Note");
    private readonly TextBlock note = Parts.Text("", "Note");
    private readonly StackPanel busy = new()
    {
        Orientation = Orientation.Horizontal, Spacing = 12, Margin = new Thickness(0, 24, 0, 0),
    };
    private readonly ProgressRing ring = new() { Width = 20, Height = 20, IsActive = false };
    private readonly TextBlock busyWith = Parts.Text("", "BodyTextBlockStyle");

    private readonly StackPanel blocks = new();
    private readonly List<(string Text, SpendBlock Block, FrameworkElement Element)> drawn = new();

    private Spend? now;
    private bool telling;

    /// <summary>How far each page above this one was scrolled, and what this one still is to be scrolled to.</summary>
    private readonly Dictionary<int, double> offsets = new();
    private double? wanted;

    /// <summary>The row that was pressed on each page above this one, which gets the focus back.</summary>
    private readonly Dictionary<int, string> pressed = new();

    /// <summary>The four fields of the price being typed.</summary>
    private readonly List<TextBox> typed = new();

    public StackPanel Element { get; } = new() { Visibility = Visibility.Collapsed };

    /// <summary>What the page scrolls in.</summary>
    public ScrollViewer? Scroll { get; set; }

    /// <param name="switches">Shown above the page of every agent, and not above that of one.</param>
    public SpendPage(Action<object> send, UIElement switches)
    {
        this.send = send;
        this.switches = switches;

        var direction = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        direction.Children.Add(Marks.Draw("line-chevron-left", 16));
        direction.Children.Add(leaveTo);
        leave.Content = direction;
        leave.Padding = new Thickness(8, 6, 12, 6);
        leave.Click += (_, _) => Do("back", "");
        name.VerticalAlignment = VerticalAlignment.Center;
        name.TextTrimming = TextTrimming.CharacterEllipsis;
        back.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        back.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        back.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        back.Children.Add(leave);
        Grid.SetColumn(icon, 1);
        back.Children.Add(icon);
        Grid.SetColumn(name, 2);
        back.Children.Add(name);

        span.SelectionChanged += (_, _) =>
        {
            if (!telling && span.SelectedItem is ComboBoxItem { Tag: string chosen } && chosen != now?.Span.Value)
            {
                Do("span", chosen);
            }
        };
        rescan.Click += (_, _) => Do("rescan", "");
        var controls = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        controls.Children.Add(span);
        controls.Children.Add(rescan);
        counting.TextWrapping = TextWrapping.Wrap;
        var line = Parts.Line(Marks.Draw("line-calendar", 20), counting, countingNote, controls);
        line.Padding = new Thickness(16, 10, 16, 10);
        line.MinHeight = 56;

        Pick(first, "firstDay");
        Pick(last, "lastDay");
        var days = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        days.Children.Add(first);
        days.Children.Add(last);
        var none = Parts.Text("", "Note");
        none.Visibility = Visibility.Collapsed;
        var pair = Parts.Line(Marks.Draw("line-calendar-clock", 20), datesName, none, days);
        pair.Padding = new Thickness(16, 10, 16, 10);
        pair.MinHeight = 56;
        dates.Children.Add(new Border { Style = Parts.Look("Divider") });
        dates.Children.Add(pair);
        var card = new StackPanel();
        card.Children.Add(line);
        card.Children.Add(dates);

        progress.Children.Add(step);
        AutomationProperties.SetLiveSetting(step, AutomationLiveSetting.Polite);
        progress.Children.Add(new ProgressBar { IsIndeterminate = true });
        note.Margin = new Thickness(0, 8, 0, 0);
        busyWith.VerticalAlignment = VerticalAlignment.Center;
        busy.Children.Add(ring);
        busy.Children.Add(busyWith);

        foreach (var part in new UIElement[] { back, title, Parts.Card(card, new Thickness(0)), progress, note, busy, blocks })
        {
            Element.Children.Add(part);
        }
    }

    private void Do(string id, string value) => send(new { @do = "spend", id, value });

    /// <summary>The page is on screen: from now on the core says what is on it.</summary>
    public void Open()
    {
        // Sunday is 0 for both.
        var weekday = (int)CultureInfo.CurrentCulture.DateTimeFormat.FirstDayOfWeek;
        Do("open", weekday.ToString(CultureInfo.InvariantCulture));
    }

    public void Close() => Do("close", "");

    public void Tell(Spend? told)
    {
        var before = now;
        now = told;
        Show(Element, told is not null);
        Show(switches, told is null || told.Depth == 0);
        if (told is null)
        {
            ring.IsActive = false;
            offsets.Clear();
            pressed.Clear();
            wanted = null;
            Draw([]);
            return;
        }
        var moved = before is not null && before.At != told.At;
        if (moved && before is not null)
        {
            if (told.Depth > before.Depth)
            {
                offsets[before.Depth] = Scroll?.VerticalOffset ?? 0;
                wanted = 0;
            }
            else
            {
                wanted = offsets.GetValueOrDefault(told.Depth);
            }
        }

        Show(back, told.Back is not null);
        if (told.Back is { } way && way != before?.Back)
        {
            leaveTo.Text = way.To;
            AutomationProperties.SetName(leave, way.To);
            name.Text = way.Name;
            icon.Content = way.Icon is null ? null : Marks.Draw(way.Icon, 22);
        }
        telling = true;
        TellSpan(told.Span);
        telling = false;

        Show(progress, told.Progress is not null);
        if (told.Progress is { } reading)
        {
            step.Text = $"{reading.Label}  {reading.Value}";
        }
        Show(note, told.Note is not null);
        note.Text = told.Note ?? "";
        Show(busy, told.Busy is not null);
        ring.IsActive = told.Busy is not null;
        busyWith.Text = told.Busy ?? "";
        Draw(told.Blocks);

        if (wanted is { } offset && (told.Busy is null || offset == 0))
        {
            wanted = null;
            Element.UpdateLayout();
            Scroll?.ChangeView(null, offset, null, true);
            Element.DispatcherQueue.TryEnqueue(() =>
            {
                var row = pressed.TryGetValue(told.Depth, out var tag) ? Find(blocks, tag) : null;
                pressed.Remove(told.Depth);
                (row ?? (told.Back is null ? null : leave))?.Focus(FocusState.Programmatic);
            });
        }
    }

    private void TellSpan(SpendSpan told)
    {
        title.Text = told.Title;
        counting.Text = told.Name;
        countingNote.Text = told.Note;
        Fill(span, told.Choices, told.Value);
        AutomationProperties.SetName(span, told.Name);
        rescan.Content = told.Rescan;
        rescan.IsEnabled = told.CanRescan;
        Show(dates, told.Dates is not null);
        if (told.Dates is { } range)
        {
            datesName.Text = range.Name;
            first.MaxDate = last.MaxDate = Noon(range.Today).AddHours(11);
            Tell(first, range.First, range.FirstName);
            Tell(last, range.Last, range.LastName);
        }
    }

    private static void Tell(CalendarDatePicker picker, string day, string name)
    {
        AutomationProperties.SetName(picker, name);
        ToolTipService.SetToolTip(picker, name);
        if (picker.Date is not { } shown || Day(shown) != day)
        {
            picker.Date = Noon(day);
        }
    }

    private void Pick(CalendarDatePicker picker, string id)
    {
        picker.FirstDayOfWeek =
            (Windows.Globalization.DayOfWeek)(int)CultureInfo.CurrentCulture.DateTimeFormat.FirstDayOfWeek;
        picker.DateChanged += (_, change) =>
        {
            var known = id == "firstDay" ? now?.Span.Dates?.First : now?.Span.Dates?.Last;
            if (!telling && change.NewDate is { } chosen && Day(chosen) != known)
            {
                Do(id, Day(chosen));
            }
        };
    }

    /// <summary>The middle of the day, so that no change of the clock moves it into another.</summary>
    private static DateTimeOffset Noon(string day) =>
        new(DateTime.SpecifyKind(DateTime.ParseExact(day, "yyyy-MM-dd", CultureInfo.InvariantCulture), DateTimeKind.Local)
            .AddHours(12));

    private static string Day(DateTimeOffset at) => at.ToLocalTime().ToString("yyyy-MM-dd", CultureInfo.InvariantCulture);

    private static void Show(UIElement element, bool visible) =>
        element.Visibility = visible ? Visibility.Visible : Visibility.Collapsed;

    private static void Fill(ComboBox list, List<Choice> choices, string value)
    {
        var items = list.Items.OfType<ComboBoxItem>().ToList();
        if (!items.Select(item => new Choice((string)item.Tag, (string)item.Content)).SequenceEqual(choices))
        {
            list.Items.Clear();
            items = choices.Select(choice => new ComboBoxItem { Content = choice.Name, Tag = choice.Id }).ToList();
            foreach (var item in items)
            {
                list.Items.Add(item);
            }
        }
        list.SelectedItem = items.FirstOrDefault(item => (string)item.Tag == value);
    }

    // ---- Blocks

    private void Draw(List<SpendBlock> told)
    {
        var focused = blocks.XamlRoot is { } root && FocusManager.GetFocusedElement(root) is FrameworkElement { Tag: string tag }
            ? tag
            : null;
        var lost = false;
        for (var at = 0; at < told.Count; at++)
        {
            var text = JsonSerializer.Serialize(told[at]);
            var same = drawn.FindIndex(at, one => one.Block.Id == told[at].Id);
            if (same > at)
            {
                // Those before it are gone.
                Drop(at, same - at);
                lost = true;
            }
            if (same < 0)
            {
                var added = Make(told[at], null);
                drawn.Insert(at, (text, told[at], added));
                blocks.Children.Insert(at, added);
            }
            else if (drawn[at].Text != text)
            {
                var changed = Make(told[at], drawn[at].Block);
                drawn[at] = (text, told[at], changed);
                blocks.Children[at] = changed;
                lost = true;
            }
        }
        if (drawn.Count > told.Count)
        {
            Drop(told.Count, drawn.Count - told.Count);
        }
        if (lost && focused is not null)
        {
            blocks.DispatcherQueue.TryEnqueue(() => Find(blocks, focused)?.Focus(FocusState.Programmatic));
        }
    }

    private void Drop(int from, int count)
    {
        drawn.RemoveRange(from, count);
        for (var gone = 0; gone < count; gone++)
        {
            blocks.Children.RemoveAt(from);
        }
    }

    private static Control? Find(DependencyObject under, string tag)
    {
        for (var at = 0; at < VisualTreeHelper.GetChildrenCount(under); at++)
        {
            var child = VisualTreeHelper.GetChild(under, at);
            if (child is Control { Tag: string known, IsEnabled: true } control && known == tag)
            {
                return control;
            }
            if (Find(child, tag) is { } found)
            {
                return found;
            }
        }
        return null;
    }

    private FrameworkElement Make(SpendBlock block, SpendBlock? before)
    {
        var whole = new StackPanel();
        if (block.Title is not null)
        {
            var heading = Parts.Heading(block.Title);
            AutomationProperties.SetHeadingLevel(heading, AutomationHeadingLevel.Level2);
            whole.Children.Add(heading);
        }
        if (block.Bare)
        {
            var lines = new StackPanel { Spacing = 4, Margin = new Thickness(0, 12, 0, 0) };
            foreach (var said in block.Notes)
            {
                lines.Children.Add(Words(said, "Note"));
            }
            whole.Children.Add(lines);
            return whole;
        }

        var card = new StackPanel();
        void Add(UIElement part) => card.Children.Add(part);
        if (block.Total is { } total)
        {
            Add(Inside(Total(total)));
        }
        if (block.Message is not null)
        {
            Add(Inside(Parts.Text(block.Message, "Note")));
        }
        if (block.Chart is { } chart)
        {
            Add(Inside(Chart(chart)));
        }
        if (block.Activity is { } activity)
        {
            Add(Inside(Activity(activity)));
        }
        if (block.Trends.Count > 0)
        {
            Add(Inside(Trends(block.Trends)));
        }
        if (block.Facts.Count > 0)
        {
            Add(Inside(Facts(block.Facts)));
        }
        if (block.Table is { } table)
        {
            Add(Inside(Table(table)));
        }
        foreach (var row in block.Rows)
        {
            if (card.Children.Count > 0)
            {
                Add(new Border { Style = Parts.Look("Divider") });
            }
            Add(Row(row));
        }
        if (block.Form is { } form)
        {
            Add(new Border { Style = Parts.Look("Divider") });
            Add(Inside(Form(form, before?.Form)));
        }
        if (block.Pager is { } pager)
        {
            Add(new Border { Style = Parts.Look("Divider") });
            Add(Pager(pager));
        }
        foreach (var said in block.Notes)
        {
            Add(Inside(Words(said, "Note")));
        }
        whole.Children.Add(Parts.Card(card, new Thickness(0)));
        return whole;
    }

    private static FrameworkElement Inside(FrameworkElement part)
    {
        part.Margin = new Thickness(16, 12, 16, 12);
        return part;
    }

    /// <summary>A figure, with the exact one behind it.</summary>
    private static TextBlock Words(SpendSaid said, string look)
    {
        var text = Parts.Text(said.Text, look);
        if (said.Tip is not null)
        {
            ToolTipService.SetToolTip(text, said.Tip);
            AutomationProperties.SetHelpText(text, said.Tip);
        }
        return text;
    }

    private static StackPanel Total(SpendTotal total)
    {
        var top = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10 };
        top.Children.Add(Words(total.Amount, total.Amount.Quiet ? "BodyStrongTextBlockStyle" : "TitleTextBlockStyle"));
        if (total.Note is not null)
        {
            var beside = Parts.Text(total.Note, "Note");
            beside.VerticalAlignment = VerticalAlignment.Bottom;
            beside.Margin = new Thickness(0, 0, 0, 5);
            top.Children.Add(beside);
        }
        var all = new StackPanel { Spacing = 2 };
        all.Children.Add(top);
        foreach (var line in total.Lines)
        {
            all.Children.Add(Words(line, "Note"));
        }
        return all;
    }

    private static StackPanel Chart(SpendChart chart)
    {
        var all = new StackPanel { Spacing = 4 };
        all.Children.Add(Plot.Bars(chart.Label, chart.Label, chart.Bars, chart.Full, 110));
        all.Children.Add(Spread(chart.Marks));
        return all;
    }

    /// <summary>Texts from one end to the other: the first on the left, the last on the right.</summary>
    private static Grid Spread(IReadOnlyList<string> marks)
    {
        var line = new Grid();
        for (var at = 0; at < marks.Count; at++)
        {
            var mark = Parts.Text(marks[at], "Note");
            mark.HorizontalAlignment = at == 0 ? HorizontalAlignment.Left
                : at == marks.Count - 1 ? HorizontalAlignment.Right
                : HorizontalAlignment.Center;
            line.Children.Add(mark);
        }
        return line;
    }

    private StackPanel Activity(SpendActivity activity)
    {
        const double Tall = 104;
        var top = new Grid { ColumnSpacing = 16 };
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var text = Parts.Text(activity.Text, "BodyTextBlockStyle");
        text.VerticalAlignment = VerticalAlignment.Center;
        text.TextWrapping = TextWrapping.Wrap;
        top.Children.Add(text);
        var views = new ComboBox { MinWidth = 120, Tag = "activity" };
        Fill(views, activity.Choices, activity.View);
        views.SelectionChanged += (_, _) =>
        {
            if (views.SelectedItem is ComboBoxItem { Tag: string chosen } && chosen != activity.View)
            {
                Do("activity", chosen);
            }
        };
        AutomationProperties.SetName(views, activity.Choices.FirstOrDefault(one => one.Id == activity.View)?.Name ?? "");
        Grid.SetColumn(views, 1);
        top.Children.Add(views);

        var months = new Canvas { Height = 18 };
        var names = activity.Months.Select(month => Parts.Text(month.Name, "Note")).ToList();
        foreach (var month in names)
        {
            month.TextWrapping = TextWrapping.NoWrap;
            months.Children.Add(month);
        }
        months.SizeChanged += (_, size) =>
        {
            var across = size.NewSize.Width / Math.Max(1, activity.Columns);
            var free = double.NegativeInfinity;
            for (var at = 0; at < names.Count; at++)
            {
                var left = activity.Months[at].At * across;
                // One without room for its name is left out.
                var fits = left >= free && left + names[at].ActualWidth <= size.NewSize.Width;
                names[at].Opacity = fits ? 1 : 0;
                Canvas.SetLeft(names[at], left);
                free = fits ? left + names[at].ActualWidth + 6 : free;
            }
        };

        var all = new StackPanel { Spacing = 8 };
        all.Children.Add(top);
        all.Children.Add(activity.View switch
        {
            "weekly" => Plot.Bars(activity.Summary, " ", activity.Weeks, false, Tall),
            "cumulative" => Plot.Line(activity.Summary, " ", activity.Line, null, Tall),
            _ => Plot.Calendar(activity.Summary, " ", activity.Columns, activity.Days, Tall),
        });
        all.Children.Add(months);
        if (activity.Days.Count > 0)
        {
            var steps = new StackPanel
            {
                Orientation = Orientation.Horizontal, Spacing = 4, HorizontalAlignment = HorizontalAlignment.Right,
            };
            steps.Children.Add(Parts.Text(activity.Less, "Note"));
            for (var step = 0; step <= 4; step++)
            {
                var sample = Plot.Day(step);
                sample.Width = sample.Height = 10;
                sample.RadiusX = sample.RadiusY = 2;
                sample.VerticalAlignment = VerticalAlignment.Center;
                steps.Children.Add(sample);
            }
            steps.Children.Add(Parts.Text(activity.More, "Note"));
            all.Children.Add(steps);
        }
        return all;
    }

    /// <summary>Two beside each other.</summary>
    private static Grid Trends(List<SpendTrend> trends)
    {
        var grid = new Grid { ColumnSpacing = 24, RowSpacing = 20 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        for (var at = 0; at < trends.Count; at++)
        {
            if (at % 2 == 0)
            {
                grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            }
            var trend = Trend(trends[at]);
            Grid.SetRow(trend, at / 2);
            Grid.SetColumn(trend, at % 2);
            grid.Children.Add(trend);
        }
        return grid;
    }

    private static StackPanel Trend(SpendTrend trend)
    {
        var all = new StackPanel { Spacing = 2 };
        all.Children.Add(Parts.Text(trend.Title, "BodyStrongTextBlockStyle"));
        if (trend.Message is not null)
        {
            var message = Parts.Text(trend.Message, "Note");
            message.Margin = new Thickness(0, 8, 0, 0);
            all.Children.Add(message);
            return all;
        }
        // Each is seen well on a light and on a dark card.
        var color = trend.Tint switch
        {
            "orange" => ColorHelper.FromArgb(255, 0xD9, 0x77, 0x06),
            "purple" => ColorHelper.FromArgb(255, 0x9B, 0x5D, 0xE5),
            "teal" => ColorHelper.FromArgb(255, 0x14, 0x9C, 0x9C),
            _ => ColorHelper.FromArgb(255, 0x2F, 0x7D, 0xE1),
        };
        all.Children.Add(Plot.Line(
            $"{trend.Title}, {trend.Figure}", trend.Figure, trend.Points, new SolidColorBrush(color), 80));
        all.Children.Add(Spread([trend.First, trend.Last]));
        return all;
    }

    private static Grid Facts(List<SpendFact> facts)
    {
        var grid = new Grid { ColumnSpacing = 16 };
        foreach (var fact in facts)
        {
            var value = Parts.Text(fact.Value, "BodyStrongTextBlockStyle");
            value.TextTrimming = TextTrimming.CharacterEllipsis;
            ToolTipService.SetToolTip(value, fact.Tip ?? fact.Value);
            var pair = new StackPanel();
            pair.Children.Add(Parts.Text(fact.Label, "Note"));
            pair.Children.Add(value);
            Grid.SetColumn(pair, grid.ColumnDefinitions.Count);
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            grid.Children.Add(pair);
        }
        return grid;
    }

    private Grid Table(SpendTable table)
    {
        var grid = new Grid { ColumnSpacing = 8, RowSpacing = 6 };
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        for (var at = 0; at < table.Columns.Count; at++)
        {
            var column = table.Columns[at];
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            var words = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
            words.Children.Add(Parts.Text(column.Name, "Note"));
            if (column.Sorted != "")
            {
                words.Children.Add(Marks.Draw(column.Sorted == "up" ? "line-chevron-up" : "line-chevron-down", 12));
            }
            var head = Clear($"sort {column.Id}");
            head.Content = words;
            head.Padding = new Thickness(4, 2, 4, 2);
            head.HorizontalAlignment = at == 0 ? HorizontalAlignment.Left : HorizontalAlignment.Right;
            head.Click += (_, _) => Do("sort", column.Id);
            AutomationProperties.SetName(head, column.Name);
            ToolTipService.SetToolTip(head, column.Name);
            Grid.SetColumn(head, at);
            grid.Children.Add(head);
        }
        foreach (var row in table.Rows)
        {
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            for (var at = 0; at < row.Count && at < table.Columns.Count; at++)
            {
                var cell = Words(row[at], row[at].Quiet ? "Note" : "BodyTextBlockStyle");
                cell.TextWrapping = TextWrapping.NoWrap;
                cell.TextTrimming = TextTrimming.CharacterEllipsis;
                cell.Margin = new Thickness(4, 0, 4, 0);
                cell.VerticalAlignment = VerticalAlignment.Center;
                cell.HorizontalAlignment = at == 0 ? HorizontalAlignment.Left : HorizontalAlignment.Right;
                AutomationProperties.SetName(cell, $"{table.Columns[at].Name} {row[at].Text}");
                Grid.SetRow(cell, grid.RowDefinitions.Count - 1);
                Grid.SetColumn(cell, at);
                grid.Children.Add(cell);
            }
        }
        return grid;
    }

    private FrameworkElement Row(SpendRow row)
    {
        var line = new Grid { ColumnSpacing = 14 };
        void Add(FrameworkElement part, bool wide = false)
        {
            part.VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(part, line.ColumnDefinitions.Count);
            line.ColumnDefinitions.Add(new ColumnDefinition
            {
                Width = wide ? new GridLength(1, GridUnitType.Star) : GridLength.Auto,
            });
            line.Children.Add(part);
        }

        if (row.Icon is not null)
        {
            Add(Marks.Draw(row.Icon, 20));
        }
        var words = new StackPanel { Spacing = 2 };
        var called = Parts.Text(row.Name, "BodyTextBlockStyle");
        called.TextWrapping = TextWrapping.Wrap;
        words.Children.Add(called);
        if (row.Note is not null)
        {
            words.Children.Add(Parts.Text(row.Note, "Note"));
        }
        if (row.Share is { } share)
        {
            var bar = new ProgressBar { Maximum = 1, Value = share, Margin = new Thickness(0, 4, 0, 2) };
            // The figures beside it say the same.
            AutomationProperties.SetAccessibilityView(bar, AccessibilityView.Raw);
            words.Children.Add(bar);
        }
        Add(words, wide: true);
        foreach (var figure in row.Figures)
        {
            var text = Words(figure, figure.Quiet ? "Note" : "BodyTextBlockStyle");
            text.TextWrapping = TextWrapping.NoWrap;
            text.TextAlignment = TextAlignment.Right;
            text.MinWidth = 72;
            Add(text);
        }
        foreach (var press in row.Buttons)
        {
            Add(Button(press, row.Name));
        }
        if (row.End is not null)
        {
            Add(Marks.Draw(row.End, 14));
        }
        if (row.Press is not { } opens)
        {
            line.Padding = new Thickness(16, 10, 16, 10);
            return line;
        }
        var button = Clear($"{opens.Id} {opens.Value}");
        button.Content = line;
        button.Padding = new Thickness(16, 10, 16, 10);
        button.HorizontalAlignment = HorizontalAlignment.Stretch;
        button.HorizontalContentAlignment = HorizontalAlignment.Stretch;
        button.Click += (_, _) =>
        {
            pressed[now?.Depth ?? 0] = (string)button.Tag;
            Do(opens.Id, opens.Value);
        };
        var says = new[] { row.Name, row.Note ?? "" }.Concat(row.Figures.Select(figure => figure.Text));
        AutomationProperties.SetName(button, string.Join(", ", says.Where(text => text != "")));
        AutomationProperties.SetHelpText(button, opens.Name);
        return button;
    }

    /// <summary>A button without a frame until the pointer is on it. The tag finds it again once it is drawn anew.</summary>
    private static Button Clear(string tag) => new()
    {
        Tag = tag,
        Background = new SolidColorBrush(Colors.Transparent),
        BorderThickness = new Thickness(0),
    };

    private Button Button(SpendPress press, string about)
    {
        var button = new Button { Content = press.Name, Tag = $"{press.Id} {press.Value}" };
        AutomationProperties.SetName(button, $"{press.Name} {about}");
        button.Click += (_, _) => Do(press.Id, press.Value);
        return button;
    }

    private StackPanel Form(SpendForm form, SpendForm? before)
    {
        // Drawn again while somebody types: what stands in the fields stays.
        var kept = before is not null && typed.Count == form.Fields.Count ? typed.Select(field => field.Text).ToList() : null;
        typed.Clear();
        var fields = new Grid { ColumnSpacing = 12, RowSpacing = 12 };
        void Save() => Do(form.Save.Id, string.Join('\n', typed.Select(field => field.Text.Trim())));
        for (var at = 0; at < form.Fields.Count; at++)
        {
            var field = form.Fields[at];
            var box = new TextBox
            {
                Header = field.Name,
                PlaceholderText = field.Note ?? "",
                Text = kept is null ? field.Value : kept[at],
                IsSpellCheckEnabled = false,
                Tag = $"field {at}",
            };
            box.KeyDown += (_, key) =>
            {
                if (key.Key == Windows.System.VirtualKey.Enter)
                {
                    key.Handled = true;
                    Save();
                }
            };
            typed.Add(box);
            Grid.SetColumn(box, at);
            fields.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            fields.Children.Add(box);
        }
        var buttons = new StackPanel
        {
            Orientation = Orientation.Horizontal, Spacing = 8, HorizontalAlignment = HorizontalAlignment.Right,
        };
        var cancel = new Button { Content = form.Cancel.Name, Tag = form.Cancel.Id };
        cancel.Click += (_, _) => Do(form.Cancel.Id, form.Cancel.Value);
        var save = new Button { Content = form.Save.Name, Tag = form.Save.Id, Style = Parts.Look("AccentButtonStyle") };
        save.Click += (_, _) => Save();
        buttons.Children.Add(cancel);
        buttons.Children.Add(save);

        var says = Parts.Text(form.Note, "Note");
        AutomationProperties.SetLiveSetting(says, AutomationLiveSetting.Polite);
        var all = new StackPanel { Spacing = 12 };
        all.Children.Add(fields);
        all.Children.Add(says);
        all.Children.Add(buttons);
        return all;
    }

    private Grid Pager(SpendPager pager)
    {
        var line = new Grid { ColumnSpacing = 8, Padding = new Thickness(16, 8, 16, 8) };
        void Add(FrameworkElement part, bool wide = false)
        {
            part.VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(part, line.ColumnDefinitions.Count);
            line.ColumnDefinitions.Add(new ColumnDefinition
            {
                Width = wide ? new GridLength(1, GridUnitType.Star) : GridLength.Auto,
            });
            line.Children.Add(part);
        }

        var sizes = new ComboBox { Tag = $"{pager.Id}Size" };
        Fill(sizes, pager.Sizes, pager.Size);
        AutomationProperties.SetName(sizes, pager.Label);
        sizes.SelectionChanged += (_, _) =>
        {
            if (sizes.SelectedItem is ComboBoxItem { Tag: string chosen } && chosen != pager.Size)
            {
                Do($"{pager.Id}Size", chosen);
            }
        };
        Add(sizes);
        var range = Parts.Text(pager.Range, "Note");
        range.HorizontalAlignment = HorizontalAlignment.Right;
        Add(range, wide: true);
        Add(Turn("line-chevron-left", pager.Previous, pager.Page - 1));
        Add(Turn("line-chevron-right", pager.Next, pager.Page + 1));
        return line;

        Button Turn(string mark, string says, int to)
        {
            var button = new Button
            {
                Content = Marks.Draw(mark, 16),
                Padding = new Thickness(8),
                Tag = $"{pager.Id} {mark}",
                IsEnabled = to >= 0 && to < pager.Pages,
            };
            AutomationProperties.SetName(button, says);
            ToolTipService.SetToolTip(button, says);
            button.Click += (_, _) => Do($"{pager.Id}Page", to.ToString(CultureInfo.InvariantCulture));
            return button;
        }
    }

    // ---- For pictures of the page

    /// <summary>Opens the first agent, or the first model of what is open. False when there is none.</summary>
    public async Task<bool> Deeper(string block)
    {
        if (now?.Blocks.FirstOrDefault(one => one.Id == block)?.Rows.FirstOrDefault()?.Press is not { } press)
        {
            return false;
        }
        var from = now.At;
        Do(press.Id, press.Value);
        return await Ready(from);
    }

    /// <summary>Goes back to every agent.</summary>
    public async Task Return()
    {
        while (now is { Depth: > 0 } deep)
        {
            Do("back", "");
            if (!await Ready(deep.At))
            {
                return;
            }
        }
    }

    /// <summary>Waits until something is shown, and not the place it was at.</summary>
    public async Task<bool> Ready(string? from = null)
    {
        for (var tries = 0; tries < 100; tries++)
        {
            if (now is { Busy: null, Progress: null, Blocks.Count: > 0 } && now.At != from)
            {
                return true;
            }
            await Task.Delay(100);
        }
        return false;
    }
}

using System.Collections.Generic;

namespace Pulse.Settings;

/// <summary>
/// The Token spend page as the core sends it (core/crates/pulse-shell/src/spend.rs), on a line of its own
/// beside the picture and only while the page is open. Null when nothing is counted.
/// </summary>
internal sealed record SpendMessage(Spend? Spend)
{
    /// <summary>How such a line begins, and no other.</summary>
    public const string Start = "{\"spend\":";
}

internal sealed record Spend(
    string At,
    int Depth,
    SpendBack? Back,
    SpendSpan Span,
    SpendFact? Progress,
    string? Note,
    string? Busy,
    List<SpendBlock> Blocks);

internal sealed record SpendBack(string To, string? Icon, string Name);

internal sealed record SpendSpan(
    string Title,
    string Name,
    string Note,
    string Value,
    List<Choice> Choices,
    string Rescan,
    bool CanRescan,
    SpendDates? Dates);

internal sealed record SpendDates(
    string Name,
    string First,
    string FirstName,
    string Last,
    string LastName,
    string Today);

/// <summary>One card. What is null or empty is not drawn; the rest comes in this order.</summary>
internal sealed record SpendBlock(
    string Id,
    string? Title,
    bool Bare,
    SpendTotal? Total,
    string? Message,
    SpendChart? Chart,
    SpendActivity? Activity,
    List<SpendTrend> Trends,
    List<SpendFact> Facts,
    SpendTable? Table,
    List<SpendRow> Rows,
    SpendForm? Form,
    SpendPager? Pager,
    List<SpendSaid> Notes);

internal sealed record SpendSaid(string Text, string? Tip, bool Quiet);

internal sealed record SpendFact(string Label, string Value, string? Tip);

internal sealed record SpendTotal(SpendSaid Amount, string? Note, List<SpendSaid> Lines);

internal sealed record SpendChart(string Label, List<SpendBar> Bars, List<string> Marks, bool Full);

internal sealed record SpendBar(string Title, string Value, double Height);

internal sealed record SpendActivity(
    string View,
    List<Choice> Choices,
    string Text,
    string Summary,
    int Columns,
    List<SpendCell> Days,
    List<SpendBar?> Weeks,
    List<SpendPoint> Line,
    List<SpendPlace> Months,
    string Less,
    string More);

internal sealed record SpendCell(int Step, string Title, string Value);

internal sealed record SpendPlace(string Name, double At);

internal sealed record SpendPoint(double X, double Y, string Title, string Value);

internal sealed record SpendTrend(
    string Title,
    string Figure,
    string Tint,
    List<SpendPoint> Points,
    string? Message,
    string First,
    string Last);

internal sealed record SpendTable(List<SpendColumn> Columns, List<List<SpendSaid>> Rows);

internal sealed record SpendColumn(string Id, string Name, string Sorted);

internal sealed record SpendRow(
    string? Icon,
    string Name,
    string? Note,
    double? Share,
    List<SpendSaid> Figures,
    SpendPress? Press,
    string? End,
    List<SpendPress> Buttons);

internal sealed record SpendPress(string Id, string Value, string Name);

internal sealed record SpendForm(List<SpendField> Fields, string Note, SpendPress Cancel, SpendPress Save);

internal sealed record SpendField(string Name, string? Note, string Value);

internal sealed record SpendPager(
    string Id,
    string Label,
    List<Choice> Sizes,
    string Size,
    string Range,
    int Page,
    int Pages,
    string Previous,
    string Next);

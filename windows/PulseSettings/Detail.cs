using System.Collections.Generic;

namespace Pulse.Settings;

/// <summary>
/// What a provider's page shows beyond the picture (core/crates/pulse-shell/src/detail.rs). It comes only
/// while the page is open. <c>Detail</c> is the account it is about.
/// </summary>
public sealed record PageDetail(
    string Detail,
    CardContents? Card,
    UsageCurve? Curve,
    ServiceStatus? Status,
    Diagnostics? Diagnostics,
    MetricsSeries? Metrics,
    PromptCaches? Caches,
    CreditHistory? Credits,
    CurrentUsage? Usage,
    CopiedText? Copy);

/// <summary>Claude Code's conversations that still hold a prompt cache, or a message instead of them.</summary>
public sealed record PromptCaches(string Title, List<PromptCacheRow> Rows, string? Message, string? Reason, string Note);

/// <summary><c>Late</c> in its last five minutes.</summary>
public sealed record PromptCacheRow(string Name, string Note, string Left, bool Late);

/// <summary>The account's reading now (core/crates/pulse-shell/src/usage_now.rs).</summary>
public sealed record CurrentUsage(
    string Title,
    UsageFact? Message,
    UsageFact? LastRead,
    string? Refresh,
    List<UsageLimit> Limits,
    WeekShare? Share,
    string ShareNote,
    List<UsageFact> Facts);

public sealed record WeekShare(string Title, List<WeekShareRow> Rows);

public sealed record WeekShareRow(string Name, string Percent, double Fraction);

public sealed record UsageFact(string Name, string Value);

/// <summary>The fraction is how much of the bar is filled.</summary>
public sealed record UsageLimit(string Name, string Figure, string Reset, double Fraction, string Tone);

/// <summary>Qoder's usage history in credits (core/crates/pulse-shell/src/credits.rs).</summary>
public sealed record CreditHistory(
    string Title,
    string? Message,
    List<CreditFigure> Figures,
    string Chart,
    List<CreditDay> Days,
    string From,
    string Until,
    string About,
    string Note,
    string? Button);

public sealed record CreditFigure(string Label, string Used, string Charged, string Spoken);

/// <summary>The height is of the busiest day, 0 to 1.</summary>
public sealed record CreditDay(double Height, string At, string Value);

/// <summary>An extension's figures that are not limits (core/crates/pulse-shell/src/metrics.rs).</summary>
public sealed record MetricsSeries(string Title, List<MetricSeries> Rows);

/// <summary>The points are placed by Pulse; there are none for a figure without a series.</summary>
public sealed record MetricSeries(
    string Label,
    string Value,
    List<CurvePoint> Points,
    string From,
    string Until,
    string Spoken);

/// <summary>Text the user has just asked for, to put on the clipboard: the "report" or the "replies".</summary>
public sealed record CopiedText(string What, string Text);

public sealed record CardContents(string Title, string Name, string Note, List<Option> Rows);

public sealed record UsageCurve(
    string Title,
    string Span,
    List<Choice> Spans,
    string Limit,
    string Window,
    List<Choice> Windows,
    string? Summary,
    string Figure,
    string Tone,
    List<List<CurvePoint>> Lines,
    List<string> Levels,
    List<string> Ticks,
    string? Message,
    string Spoken);

/// <summary>A reading: across and up, 0 to 1, and what is said about it.</summary>
public sealed record CurvePoint(double X, double Y, string At, string Value);

public sealed record ServiceStatus(
    string Title,
    string Name,
    string? Value,
    string? Colour,
    string? Message,
    string? Reason,
    bool Reading,
    List<StatusRow> Rows,
    double Bar,
    double Gap,
    double Radius,
    double Faint,
    string Page,
    string Host,
    string Address,
    string Refresh,
    string Open,
    string Note);

public sealed record StatusRow(
    string Name,
    string State,
    string? Colour,
    List<StatusDay> Days,
    string From,
    string? Uptime,
    string Until);

public sealed record StatusDay(string? Colour, bool Empty, string Text);

public sealed record Diagnostics(
    string Title,
    string Name,
    string Message,
    string Retry,
    bool CanRetry,
    List<Fact> Facts,
    Routes? Routes,
    Replies? Replies,
    Fact Share,
    string Copied,
    Fact Help,
    string HelpAddress,
    NextStep? Next);

public sealed record Fact(string Name, string? Note, string Value);

public sealed record Routes(string Title, List<Fact> Rows);

/// <summary>Without rows until the user opens them.</summary>
public sealed record Replies(string Title, string Note, List<Reply> Rows, string Copy);

public sealed record Reply(string Status, string Tone, string Address, string Detail, string Body);

/// <summary><c>Button</c> is empty when there is nothing to press.</summary>
public sealed record NextStep(
    string Title, string Text, string Button, string Action, string Value, string? After, Option? Confirm);

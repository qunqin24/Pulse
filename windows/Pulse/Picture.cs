using System.Collections.Generic;

namespace Pulse;

/// <summary>
/// Everything the window shows, as the core describes it (core/crates/pulse-shell/src/view.rs).
/// The texts are already in the user's language; nothing is worked out on this side.
/// </summary>
public sealed record Picture(
    string Language,
    string? Font,
    Dictionary<string, string> Labels,
    string? Notice,
    List<Notice> Notices,
    bool Refreshing,
    RailPlace Rail,
    List<SettingsPage> Pages,
    string Tooltip,
    TrayReading? Tray,
    Today? Today,
    List<Account> Accounts,
    List<Service> Services)
{
    /// <summary>One of the fixed texts, by its English form.</summary>
    public string Label(string english) =>
        Labels.TryGetValue(english, out var text) ? text : english;
}

/// <summary>A notification to post now. Each comes once.</summary>
public sealed record Notice(string Title, string Text);

/// <summary>Where the rings are at the edge of the screen: <c>Along</c> is how far down, 0 to 1.</summary>
public sealed record RailPlace(
    bool Shown,
    bool Left,
    double Along,
    string? Screen,
    double Size,
    double Spacing,
    bool Round,
    bool Light,
    bool Moves,
    bool Segmented,
    bool Figures,
    bool LabelAbove,
    bool Clock,
    bool HidesInFullScreen,
    bool Collapses,
    bool FollowsPointer);

public sealed record TrayReading(string Account, int Percent, string Tone);

public sealed record Account(
    string Id,
    string Name,
    string Icon,
    string? Plan,
    string Figure,
    bool Alert,
    string? Detail,
    string? Updated,
    string? Message,
    List<Limit> Limits,
    int? Lead,
    Balance? Balance,
    string Title,
    Ring? Ring,
    Ring? Second,
    double? Clock,
    bool Refreshing,
    History? History,
    CardCurve? Curve,
    List<List<double[]>> Trace,
    Share? Share,
    List<Balance> Credits);

public sealed record Ring(double Fraction, string Tone);

/// <summary>What the tools on this computer recorded.</summary>
public sealed record History(
    string Title,
    string? Message,
    List<Figure> Figures,
    List<double> Days,
    int Slots,
    List<Row> Rows);

/// <summary><c>Span</c> is how many of the last days it adds up.</summary>
public sealed record Figure(string Label, int Span, string Tokens, string? Cost);

/// <summary>What every tool on this computer used today.</summary>
public sealed record Today(string Title, string Tokens, string Note);

public sealed record Row(string Label, string Value, bool Quiet, string? Note);

public sealed record Limit(string Name, string Reset, double Fraction, string Tone, string Used, string Percent, string Word, string? Value, Forecast? Forecast, string? Amount);

/// <summary>Whether a limit is expected to last. Never a figure the provider gave.</summary>
public sealed record Forecast(string Text, bool Warns);

/// <summary>The usage curve on the card: each line's points are across and up, 0 to 1.</summary>
public sealed record CardCurve(
    string Title,
    string Tone,
    List<List<double[]>> Lines,
    string From,
    string Until,
    string? Message,
    string Spoken);

/// <summary>How a week's use splits between the provider's products.</summary>
public sealed record Share(string Title, List<ShareRow> Rows);

public sealed record ShareRow(string Name, string Percent, double Fraction);

public sealed record Balance(string Title, string Text);

public sealed record Service(
    string Id,
    string Name,
    string Icon,
    bool Enabled,
    bool Api,
    List<Option> Rows,
    List<Section> Groups,
    string Needs,
    string Note,
    string? Saved,
    string Address);

/// <summary>A page of the settings window (core/crates/pulse-shell/src/options.rs).</summary>
public sealed record SettingsPage(string Id, string Place, string Icon, string Title, List<Section> Sections);

public sealed record Section(string? Title, List<Option> Rows);

/// <summary>One setting, already in words: <c>Kind</c> says which control it has.</summary>
public sealed record Option(
    string Id,
    string? Account,
    string Kind,
    string Icon,
    string Name,
    string? Note,
    string Value,
    List<Choice> Choices,
    bool Enabled);

public sealed record Choice(string Id, string Name);

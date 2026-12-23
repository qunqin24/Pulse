using System.Collections.Generic;

namespace Pulse;

/// <summary>
/// Everything the window shows, as the core describes it (core/crates/pulse-shell/src/view.rs).
/// The texts are already in the user's language; nothing is worked out on this side.
/// </summary>
public sealed record Picture(
    string Language,
    Dictionary<string, string> Labels,
    string? Notice,
    bool Refreshing,
    RailPlace Rail,
    bool LocalUsage,
    string Tooltip,
    TrayReading? Tray,
    List<Account> Accounts,
    List<Service> Services)
{
    /// <summary>One of the fixed texts, by its English form.</summary>
    public string Label(string english) =>
        Labels.TryGetValue(english, out var text) ? text : english;
}

/// <summary>Where the rings are at the edge of the screen: <c>Along</c> is how far down, 0 to 1.</summary>
public sealed record RailPlace(bool Shown, bool Left, double Along, string? Screen);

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
    Balance? Balance,
    string Title,
    Ring? Ring,
    bool Refreshing,
    History? History);

public sealed record Ring(double Fraction, string Tone);

/// <summary>What the tools on this computer recorded.</summary>
public sealed record History(
    string Title,
    string? Message,
    List<Figure> Figures,
    List<double> Days,
    int Slots,
    List<Row> Rows);

public sealed record Figure(string Label, string Tokens, string? Cost);

public sealed record Row(string Label, string Value, bool Quiet, string? Note);

public sealed record Limit(string Name, string Reset, double Fraction, string Tone, string Used, string? Value);

public sealed record Balance(string Title, string Text);

public sealed record Service(
    string Id,
    string Name,
    string Icon,
    bool Enabled,
    string? Detected,
    string Needs,
    string Note,
    string? Saved,
    string Address,
    string? Site,
    List<Site> Sites);

public sealed record Site(string Id, string Name);

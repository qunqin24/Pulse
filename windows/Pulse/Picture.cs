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
    string Tooltip,
    TrayReading? Tray,
    List<Account> Accounts,
    List<Service> Services)
{
    /// <summary>One of the fixed texts, by its English form.</summary>
    public string Label(string english) =>
        Labels.TryGetValue(english, out var text) ? text : english;
}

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
    Balance? Balance);

public sealed record Limit(string Name, string Reset, double Fraction, string Tone, string Used);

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

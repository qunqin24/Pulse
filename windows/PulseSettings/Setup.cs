using System.Collections.Generic;

namespace Pulse.Settings;

/// <summary>The first-run window as the core words it (core/crates/pulse-shell/src/service/setup.rs). No view
/// means that it is to be closed.</summary>
internal sealed record SetupMessage(SetupView? Setup)
{
    /// <summary>How its line begins.</summary>
    public const string Start = "{\"setup\":";
}

public sealed record SetupView(
    int Raised, bool Initial, string Title, string Explanation, List<SetupGroup> Groups, string Ready, string NotNow,
    string Done, SetupPlace? Place);

public sealed record SetupGroup(string Title, List<SetupRow> Rows);

public sealed record SetupRow(string Id, string Name, string Icon, string? Detected, string Access, bool Ready);

public sealed record SetupPlace(string Title, string Text, string Settings, string Done, string Edge, bool Docked);

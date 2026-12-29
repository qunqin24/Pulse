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
    string? Open,
    bool Refreshing,
    RailPlace Rail,
    List<string> Tools,
    List<Shortcut>? Shortcuts,
    List<SettingsPage> Pages,
    string Tooltip,
    DeveloperMessage? Message,
    Today? Today,
    YearOffer? Year,
    StarRequest? Star,
    bool InstallWaits,
    List<Account> Accounts,
    List<Account>? Rings,
    List<Service> Services)
{
    /// <summary>The rings of the rail: the accounts, or one for each model group of those that are split.</summary>
    public List<Account> Ringed => Rings ?? Accounts;

    /// <summary>One of the fixed texts, by its English form.</summary>
    public string Label(string english) =>
        Labels.TryGetValue(english, out var text) ? text : english;
}

/// <summary>The developer's note after an update (core/crates/pulse-shell/src/message.rs).</summary>
public sealed record DeveloperMessage(
    string Title, string Heading, string Dismiss, string Close, List<List<MessagePart>> Paragraphs);

/// <summary>A run of text drawn one way. <c>Link</c> is opened by the core, not here.</summary>
public sealed record MessagePart(string Text, bool Bold, bool Italic, bool Code, string? Link);

/// <summary>A notification to post now. Each comes once.</summary>
public sealed record Notice(string Title, string Text, string Recap);

/// <summary>A key combination that works in any program: a virtual key, and RegisterHotKey's modifiers.</summary>
public sealed record Shortcut(string Id, int Key, int Modifiers);

/// <summary>Where the rings are: <c>Across</c> and <c>Down</c> are shares of the room they can move in.</summary>
public sealed record RailPlace(
    bool Shown,
    string Dock,
    double Across,
    double Down,
    bool Snaps,
    string? Screen,
    double Size,
    double Spacing,
    bool Round,
    bool Light,
    bool Moves,
    bool Segmented,
    bool Figures,
    bool FiguresAcross,
    bool FiguresBeside,
    bool LabelAbove,
    bool Clock,
    bool HidesInFullScreen,
    bool HidesFromCapture,
    bool Collapses,
    bool FollowsPointer,
    string? Alert,
    int Tools);

public sealed record Account(
    string Id,
    string? Owner,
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
    bool Working,
    bool Robot,
    History? History,
    CardCurve? Curve,
    List<List<double[]>> Trace,
    Share? Share,
    List<Balance> Credits,
    List<Metric> Metrics,
    string? UsagePage)
{
    /// <summary>The account this is about: a ring of one model group has an id of its own.</summary>
    public string Whole => Owner ?? Id;
}

/// <summary>An extension's figure that is not a limit, with its series where the card draws one.</summary>
public sealed record Metric(string Label, string Value, List<List<double[]>> Line, string Spoken);

/// <param name="Colour">The user's own, in place of the tone's.</param>
public sealed record Ring(double Fraction, string Tone, string? Colour);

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

/// <summary>The request for a star on GitHub, made once (service/star.rs).</summary>
public sealed record StarRequest(string Text, string Button, string Address);

/// <summary>The animated year in review, in the weeks it can be played (service/year_recap.rs).</summary>
public sealed record YearOffer(string Title, string Text, string Play, string Close, bool Banner);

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

/// <summary>Signing in on the provider's own page (core/crates/pulse-shell/src/service/web_sign_in.rs).</summary>
public sealed record WebSignIn(
    string Url,
    string? Host,
    string? Shared,
    string? Origin,
    List<string> Keys,
    string Folder,
    string Button,
    string Note,
    string Title,
    string Instruction,
    string Save,
    string Cancel,
    string Missing,
    string Stopped,
    long Turn,
    bool Saved,
    string? Said);

public sealed record Service(
    string Id,
    string Name,
    string Icon,
    bool Enabled,
    bool Api,
    List<Option> Rows,
    List<Section> Groups,
    string Needs,
    WebSignIn? Web,
    string KeyName,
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

using System.Collections.Generic;

namespace Pulse.Settings;

/// <summary>
/// The usage recap as the core sends it (core/crates/pulse-shell/src/recap.rs), on a line of its own and
/// only while the recap window is open. Every text is ready to set and every share is 0 to 1.
/// </summary>
internal sealed record RecapMessage(RecapView Recap)
{
    /// <summary>How such a line begins, and no other.</summary>
    public const string Start = "{\"recap\":";
}

internal sealed record RecapView(
    string Title,
    string State,
    string Heading,
    string Detail,
    string Button,
    double? Progress,
    string Step,
    RecapLabels Labels,
    List<Choice> Kinds,
    string Kind,
    List<Choice> Periods,
    string Period,
    string Earlier,
    string Later,
    string Price,
    bool Hides,
    int Raised,
    List<RecapCard> Cards);

internal sealed record RecapLabels(
    string Period,
    string Earlier,
    string Later,
    string Price,
    string PriceNote,
    string Privacy,
    string HideProjects,
    string Save,
    string SaveAll,
    string Copy,
    string Share,
    string Saved,
    string Copied,
    string Failed,
    string Previous,
    string Next);

internal sealed record RecapCard(
    string Id,
    string File,
    string Caption,
    string Page,
    string Stamp,
    List<string> Footnotes,
    RecapPoster? Poster,
    RecapOpener? Opener,
    RecapCalendar? Calendar,
    RecapYearCalendar? YearCalendar,
    RecapMonths? Months,
    RecapTimetable? Timetable,
    RecapPayback? Payback,
    RecapScorecard? Scorecard);

internal sealed record RecapRow(
    string Name,
    string Text,
    string Note,
    double Fraction,
    string Tone,
    string Icon,
    string Letter,
    List<string> Marks);

internal sealed record RecapMark(string Label, double? Fraction, string Tone);

internal sealed record RecapBlock(string Title, string Note, List<RecapRow> Rows);

internal sealed record RecapChart(string Title, string Note, List<RecapMark> Bars, List<RecapMark> Axis);

internal sealed record RecapTile(string Tone, string Label, string Value, string Unit, string Note);

internal sealed record RecapCell(int Day, string Kind, int Heat, bool Busiest, string Text);

internal sealed record RecapGrid(string Title, string Note, List<string> Headings, List<RecapCell> Cells);

internal sealed record RecapNumber(string Number, string Unit);

internal sealed record RecapSegment(string Text, bool Strong);

internal sealed record RecapChange(string Value, string Versus);

internal sealed record RecapMoney(string Label, string Value, List<double?> Line);

internal sealed record RecapRhythm(string Title, string Peak, List<RecapMark> Hours, string Persona, string Line);

internal sealed record RecapCache(string Title, string Value, List<RecapSegment> Saved);

internal sealed record RecapBusiest(string Title, string Day, RecapNumber Figure, string Cost, List<RecapMark> Bars);

internal sealed record RecapPoster(
    string Label,
    string Persona,
    string PersonaKind,
    string Kicker,
    RecapNumber Total,
    RecapChange? Change,
    string Summary,
    RecapMoney? Money,
    RecapTile? Payback,
    double PaidShare,
    RecapGrid? Calendar,
    RecapGrid? Week,
    RecapChart? Months,
    RecapRhythm? Rhythm,
    RecapBlock? Models,
    RecapBlock? Agents,
    RecapCache? Cache,
    RecapTile? Streak,
    RecapBusiest? Busiest,
    RecapBlock? Projects);

internal sealed record RecapOpener(
    string Big,
    string Year,
    string Weekday,
    string Line,
    string Headline,
    RecapRow? Lead,
    List<RecapRow> Tiles,
    RecapTile Summary,
    RecapBlock Roster,
    RecapRow? More,
    string Turn);

internal sealed record RecapHero(string Line, RecapNumber Total, string Change, string Tokens);

internal sealed record RecapActive(string Label, string Number, string Total, int Segments, int Filled);

internal sealed record RecapChain(string Label, string Number, string Unit, List<bool> Days, string First, string Last);

internal sealed record RecapTiles(RecapActive Active, RecapChain? Streak, RecapTile? Busiest);

internal sealed record RecapSplit(string Title, string Note, List<RecapRow> Parts, string Left, string Right);

internal sealed record RecapCalendar(
    RecapHero Hero, RecapGrid Grid, RecapTiles Tiles, RecapBlock? Weeks, RecapSplit? Split);

internal sealed record RecapYearCalendar(
    RecapHero Hero, string Title, string Note, List<RecapGrid> Months, RecapTiles Tiles);

internal sealed record RecapMonths(string Title, string Name, List<RecapRow> Rows, RecapSplit? Split);

internal sealed record RecapTimetable(
    RecapNumber Peak,
    string Persona,
    string Line,
    List<double> Hours,
    int PeakHour,
    List<RecapTile> Stats,
    RecapBlock? Quarters,
    RecapChart Bars,
    RecapChart? Week);

internal sealed record RecapPayback(
    string Line,
    string Cost,
    string Label,
    string Multiple,
    string Ratio,
    RecapRow Paid,
    RecapRow Used,
    List<RecapMark> Segments,
    List<RecapMark> Ticks,
    List<RecapTile> Tiles,
    RecapBlock? Cache,
    RecapBlock? Models,
    RecapChart? Daily,
    List<string> Notes);

internal sealed record RecapScoreCell(
    RecapNumber Figure,
    bool Word,
    string Label,
    string Picture,
    List<RecapMark> Bars,
    string Note,
    double Meter);

internal sealed record RecapScorecard(
    List<List<RecapSegment>> Headline,
    RecapNumber Total,
    string TotalLabel,
    string Change,
    RecapMoney? Money,
    List<RecapScoreCell> Cells,
    RecapChart? Strip,
    RecapBlock? Tools,
    RecapRow? Model,
    RecapRow? Persona,
    List<string> Notes,
    string Closing);

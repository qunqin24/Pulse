using System;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Pulse.Settings;

/// <summary>What the account's card shows: one row that opens to a switch for each part (CardContentsGroup on the Mac).</summary>
internal sealed class ContentsSection
{
    private readonly TextBlock title = Parts.Heading("");
    private readonly TextBlock name = Parts.Text("", "BodyTextBlockStyle");
    private readonly TextBlock note = Parts.Text("", "Note");
    private readonly SectionList list;
    private readonly Expander fold;

    public StackPanel Element { get; } = new() { Spacing = 4, Visibility = Visibility.Collapsed };

    public ContentsSection(Action<object> send)
    {
        list = new SectionList(send);
        var header = Parts.Line(Marks.Draw("line-sliders", 20), name, note, null);
        header.Padding = new Thickness(0, 10, 0, 10);
        fold = InsightSections.Folded(header, list.Element);
        Element.Children.Add(title);
        Element.Children.Add(fold);
    }

    public void Tell(CardContents? told)
    {
        Element.Visibility = told is null ? Visibility.Collapsed : Visibility.Visible;
        if (told is null)
        {
            return;
        }
        title.Text = told.Title;
        name.Text = told.Name;
        note.Text = told.Note;
        AutomationProperties.SetName(fold, told.Name);
        list.Tell(new[] { new Section(null, told.Rows) });
    }

    public void Open() => fold.IsExpanded = true;
}

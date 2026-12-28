using System;
using System.Runtime.InteropServices;
using System.Text.Json;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Pulse.Settings;

/// <summary>
/// How the account's last check went (Sources/Pulse/Settings/ConnectionDiagnosticsView.swift). The servers'
/// replies are asked for once their part is opened, with the credentials already hidden by the core, and
/// are dropped again when it is closed or the page is left.
/// </summary>
internal sealed class DiagnosticsSection
{
    private readonly string account;
    private readonly Action<object> send;
    private readonly Action<string> focus;
    private readonly Action watch;
    private readonly TextBlock title = Parts.Heading("");
    private readonly TextBlock name = Parts.Text("", "BodyTextBlockStyle");
    private readonly TextBlock message = Parts.Text("", "Note");
    private readonly Button retry = new();
    private readonly Expander fold;
    private readonly StackPanel facts = new();
    private readonly TextBlock routesTitle = Parts.Text("", "BodyTextBlockStyle");
    private readonly StackPanel routes = new() { Spacing = 10, Padding = new Thickness(16, 12, 16, 12) };
    private readonly Expander routesFold;
    private readonly TextBlock repliesTitle = Parts.Text("", "BodyTextBlockStyle");
    private readonly TextBlock repliesNote = Parts.Text("", "Note");
    private readonly StackPanel replies = new() { Spacing = 12 };
    private readonly Button copyReplies = new();
    private readonly Expander repliesFold;
    private readonly TextBlock share = Parts.Text("", "BodyTextBlockStyle");
    private readonly TextBlock shareNote = Parts.Text("", "Note");
    private readonly Button copyReport = new();
    private readonly TextBlock help = Parts.Text("", "BodyTextBlockStyle");
    private readonly HyperlinkButton openHelp = new();
    private readonly Border next = new() { Visibility = Visibility.Collapsed };
    private string built = "";
    private string step = "";
    private Diagnostics? now;

    public StackPanel Element { get; } = new() { Spacing = 4, Visibility = Visibility.Collapsed };

    public bool RepliesOpen => fold.IsExpanded && repliesFold.IsExpanded;

    public DiagnosticsSection(string account, Action<object> send, Action<string> focus, Action watch)
    {
        this.account = account;
        this.send = send;
        this.focus = focus;
        this.watch = watch;

        retry.Click += (_, _) => send(new { @do = "refreshAccount", id = account });
        copyReport.Click += (_, _) => send(new { @do = "copy", what = "report" });
        copyReplies.Click += (_, _) => send(new { @do = "copy", what = "replies" });

        routesFold = Inner(routesTitle, routes);
        var answers = new StackPanel { Spacing = 12, Padding = new Thickness(16, 12, 16, 12) };
        answers.Children.Add(repliesNote);
        answers.Children.Add(replies);
        answers.Children.Add(copyReplies);
        repliesFold = Inner(repliesTitle, answers);

        var inside = new StackPanel();
        inside.Children.Add(facts);
        inside.Children.Add(routesFold);
        inside.Children.Add(repliesFold);
        inside.Children.Add(InsightSections.Row(share, shareNote, copyReport));
        inside.Children.Add(InsightSections.Divider());
        inside.Children.Add(InsightSections.Row(help, null, openHelp));
        var header = InsightSections.Row(name, message, retry);
        header.Padding = new Thickness(0, 10, 0, 10);
        fold = InsightSections.Folded(header, inside);

        repliesFold.Expanding += (_, _) => Queue();
        repliesFold.Collapsed += (_, _) => Shut();
        fold.Expanding += (_, _) => Queue();
        fold.Collapsed += (_, _) => Shut();

        Element.Children.Add(title);
        Element.Children.Add(fold);
        Element.Children.Add(next);
    }

    private static Expander Inner(TextBlock title, UIElement content)
    {
        var inner = InsightSections.Folded(title, content);
        inner.Margin = new Thickness(12, 8, 12, 8);
        return inner;
    }

    /// <summary>After the change, when the fold knows that it is open.</summary>
    private void Queue() => Element.DispatcherQueue.TryEnqueue(() => watch());

    private void Shut()
    {
        if (!RepliesOpen)
        {
            replies.Children.Clear();
            built = "";
        }
        Queue();
    }

    public void CloseReplies()
    {
        repliesFold.IsExpanded = false;
        replies.Children.Clear();
        built = "";
    }

    public void Open()
    {
        fold.IsExpanded = true;
        routesFold.IsExpanded = true;
        repliesFold.IsExpanded = true;
    }

    public void Tell(Diagnostics? told)
    {
        now = told;
        Element.Visibility = told is null ? Visibility.Collapsed : Visibility.Visible;
        if (told is null)
        {
            return;
        }
        title.Text = told.Title;
        name.Text = told.Name;
        InsightSections.Say(message, told.Message);
        AutomationProperties.SetName(fold, $"{told.Name}, {told.Message}");
        retry.Content = told.Retry;
        retry.IsEnabled = told.CanRetry;

        // Not for whether it can be tried again, which changes with every refresh.
        var wanted = JsonSerializer.Serialize(told with { CanRetry = false });
        if (wanted == built)
        {
            return;
        }
        built = wanted;
        facts.Children.Clear();
        foreach (var fact in told.Facts)
        {
            var value = Parts.Text(fact.Value, "Note");
            value.IsTextSelectionEnabled = true;
            facts.Children.Add(InsightSections.Row(Parts.Text(fact.Name, "BodyTextBlockStyle"), Note(fact.Note), value));
            facts.Children.Add(InsightSections.Divider());
        }

        routesFold.Visibility = told.Routes is null ? Visibility.Collapsed : Visibility.Visible;
        routes.Children.Clear();
        if (told.Routes is { } tried)
        {
            routesTitle.Text = tried.Title;
            AutomationProperties.SetName(routesFold, tried.Title);
            foreach (var route in tried.Rows)
            {
                var both = new StackPanel();
                both.Children.Add(Parts.Text(route.Name, "BodyTextBlockStyle"));
                if (Note(route.Note) is { } said)
                {
                    both.Children.Add(said);
                }
                routes.Children.Add(both);
            }
        }

        repliesFold.Visibility = told.Replies is null ? Visibility.Collapsed : Visibility.Visible;
        replies.Children.Clear();
        if (told.Replies is { } answers)
        {
            repliesTitle.Text = answers.Title;
            AutomationProperties.SetName(repliesFold, answers.Title);
            repliesNote.Text = answers.Note;
            copyReplies.Content = answers.Copy;
            copyReplies.IsEnabled = answers.Rows.Count > 0;
            foreach (var reply in answers.Rows)
            {
                replies.Children.Add(Draw(reply));
            }
        }

        share.Text = told.Share.Name;
        InsightSections.Say(shareNote, told.Share.Note);
        copyReport.Content = told.Share.Value;
        help.Text = told.Help.Name;
        openHelp.Content = told.Help.Value;
        openHelp.NavigateUri = new Uri(told.HelpAddress);
        AutomationProperties.SetName(openHelp, $"{told.Help.Value} {told.Help.Name}");
        Suggest(told.Next);
    }

    private static TextBlock? Note(string? text) => text is null ? null : Parts.Text(text, "Note");

    /// <summary>What would put a failing check right. Stays in sight while the rest is folded.</summary>
    private void Suggest(NextStep? told)
    {
        var wanted = JsonSerializer.Serialize(told);
        if (wanted == step)
        {
            return;
        }
        step = wanted;
        next.Visibility = told is null ? Visibility.Collapsed : Visibility.Visible;
        if (told is null)
        {
            next.Child = null;
            return;
        }
        var text = Parts.Text(told.Text, "Note");
        FrameworkElement? control = null;
        if (told.Button != "" && told.Action == "open")
        {
            control = new HyperlinkButton { Content = told.Button, NavigateUri = new Uri(told.Value) };
        }
        else if (told.Button != "")
        {
            var press = new Button { Content = told.Button };
            press.Click += (_, _) =>
            {
                switch (told.Action)
                {
                    case "signIn":
                        // The page opens in the browser, which only the window in front can let come forward.
                        OptionRow.LetOthersForward();
                        send(new { @do = "signIn", id = account });
                        break;
                    case "readBrowser":
                        send(new { @do = "set", id = "readBrowser", account, value = "" });
                        break;
                    case "confirm":
                        if (told.Confirm is { } row)
                        {
                            _ = Agree(row, press);
                        }
                        break;
                    case "copy":
                        if (OptionRow.Copy(told.Value))
                        {
                            text.Text = told.After ?? told.Text;
                        }
                        break;
                    default:
                        focus(told.Action);
                        break;
                }
            };
            control = press;
        }
        next.Child = Parts.Card(
            InsightSections.Row(Parts.Text(told.Title, "BodyTextBlockStyle"), text, control), new Thickness(0));
    }

    /// <summary>The row's own question, asked beside the button that stands for it.</summary>
    private async Task Agree(Option row, Button beside)
    {
        try
        {
            if (await OptionRow.Confirmation(row, beside).ShowAsync() == ContentDialogResult.Primary)
            {
                send(new { @do = "set", id = row.Id, account = row.Account, value = "confirmed" });
            }
        }
        catch (COMException)
        {
            // Another question is already open, so this one is not agreed to.
        }
    }

    /// <summary>The text asked for has come.</summary>
    public void Take(CopiedText copy)
    {
        if (now is not null && OptionRow.Copy(copy.Text))
        {
            (copy.What == "report" ? copyReport : copyReplies).Content = now.Copied;
        }
    }

    private static StackPanel Draw(Reply reply)
    {
        var mono = new FontFamily("Consolas");
        var status = Parts.Text(reply.Status, "BodyStrongTextBlockStyle");
        if (reply.Tone != "moved")
        {
            status.Style = Parts.Look(reply.Tone switch
            {
                "fine" => "ReplyFine",
                "silent" => "ReplySilent",
                _ => "ReplyRefused",
            });
        }
        var address = Parts.Text(reply.Address, "CaptionTextBlockStyle");
        address.FontFamily = mono;
        address.IsTextSelectionEnabled = true;
        address.TextTrimming = TextTrimming.CharacterEllipsis;
        address.TextWrapping = TextWrapping.NoWrap;
        address.VerticalAlignment = VerticalAlignment.Center;
        var head = new Grid { ColumnSpacing = 8 };
        head.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        head.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        head.Children.Add(status);
        Grid.SetColumn(address, 1);
        head.Children.Add(address);

        var all = new StackPanel { Spacing = 4 };
        all.Children.Add(head);
        all.Children.Add(Parts.Text(reply.Detail, "Note"));
        if (reply.Body != "")
        {
            var body = Parts.Text(reply.Body, "CaptionTextBlockStyle");
            body.FontFamily = mono;
            body.IsTextSelectionEnabled = true;
            body.TextWrapping = TextWrapping.Wrap;
            body.Margin = new Thickness(8);
            all.Children.Add(new Border
            {
                Style = Parts.Look("Body"),
                Child = new ScrollViewer { MaxHeight = 160, Content = body },
            });
        }
        return all;
    }
}

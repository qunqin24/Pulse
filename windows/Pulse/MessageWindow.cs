using System;
using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Media;

namespace Pulse;

/// <summary>
/// "A note from the developer" after an update, laid out as on the Mac: the version, the text, which can be
/// selected, and two buttons. Closing it any other way than "Don't show again" brings it back on the next
/// start, which the core sees to (core/crates/pulse-shell/src/message.rs).
/// </summary>
internal sealed class MessageWindow
{
    private readonly Core core;
    private Window? window;
    private DeveloperMessage? shown;
    /// <summary>Closed by the person; a picture made before the core heard must not open it again.</summary>
    private bool gone;

    public MessageWindow(Core core) => this.core = core;

    public bool IsOpen => window is not null;

    public void Tell(Picture told)
    {
        if (told.Message is not { } message)
        {
            gone = false;
            shown = null;
            window?.Close();
            return;
        }
        if (gone)
        {
            return;
        }
        var opening = window is null;
        if (opening)
        {
            var made = new Window
            {
                Width = 440,
                Height = 360,
                ResizeMode = ResizeMode.CanMinimize,
                WindowStartupLocation = WindowStartupLocation.CenterScreen,
            };
            made.Closed += (_, _) =>
            {
                window = null;
                // Not when the core is why it closed.
                if (shown is not null)
                {
                    shown = null;
                    gone = true;
                    core.MessageClosed();
                }
            };
            window = made;
        }
        var open = window!;
        // Drawn once: every picture would take the selection away.
        if (opening || shown?.Title != message.Title || shown.Dismiss != message.Dismiss)
        {
            shown = message;
            Parts.Write(open, told, VisualTreeHelper.GetDpi(open).DpiScaleX);
            Fill(open, message);
        }
        if (opening)
        {
            open.Show();
            open.Activate();
        }
    }

    /// <summary>A picture of the window, for checking the design.</summary>
    public void Pose(Picture told, string folder)
    {
        if (told.Message is null)
        {
            return;
        }
        Tell(told);
        window!.UpdateLayout();
        Parts.Save(window!, Path.Combine(folder, "message.png"));
        shown = null;
        window?.Close();
    }

    private void Fill(Window open, DeveloperMessage message)
    {
        open.Title = message.Title;

        var heading = new TextBlock { Text = message.Heading, FontSize = 14, FontWeight = FontWeights.SemiBold };

        var document = new FlowDocument
        {
            FontFamily = open.FontFamily,
            FontSize = 13,
            PagePadding = new Thickness(0),
            TextAlignment = TextAlignment.Left,
        };
        foreach (var parts in message.Paragraphs)
        {
            var paragraph = new Paragraph { Margin = new Thickness(0, 0, 0, 10) };
            foreach (var part in parts)
            {
                paragraph.Inlines.Add(Draw(part));
            }
            document.Blocks.Add(paragraph);
        }
        var text = new FlowDocumentScrollViewer
        {
            Document = document,
            IsToolBarVisible = false,
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            Margin = new Thickness(0, 16, 0, 16),
        };

        var dismiss = new Button { Content = message.Dismiss, Padding = new Thickness(12, 4, 12, 4) };
        dismiss.Click += (_, _) =>
        {
            shown = null;
            gone = true;
            core.MessageDismissed();
            open.Close();
        };
        var close = new Button
        {
            Content = message.Close,
            Padding = new Thickness(12, 4, 12, 4),
            MinWidth = 80,
            IsDefault = true,
            IsCancel = true,
        };
        close.Click += (_, _) => open.Close();

        var buttons = new DockPanel { LastChildFill = false };
        DockPanel.SetDock(dismiss, Dock.Left);
        DockPanel.SetDock(close, Dock.Right);
        buttons.Children.Add(dismiss);
        buttons.Children.Add(close);

        var page = new DockPanel { Margin = new Thickness(20) };
        DockPanel.SetDock(heading, Dock.Top);
        DockPanel.SetDock(buttons, Dock.Bottom);
        page.Children.Add(heading);
        page.Children.Add(buttons);
        page.Children.Add(text);
        open.Content = page;
        // RenderTargetBitmap draws no background of the window's own.
        open.Background = SystemColors.WindowBrush;
    }

    private Inline Draw(MessagePart part)
    {
        Inline run = new Run(part.Text);
        if (part.Code)
        {
            run.FontFamily = new FontFamily("Consolas");
        }
        if (part.Bold)
        {
            run.FontWeight = FontWeights.Bold;
        }
        if (part.Italic)
        {
            run.FontStyle = FontStyles.Italic;
        }
        if (part.Link is not { } address)
        {
            return run;
        }
        var link = new Hyperlink(run) { ToolTip = address };
        link.Click += (_, _) => core.MessageLink(address);
        return link;
    }
}

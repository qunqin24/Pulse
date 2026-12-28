using System;
using System.Globalization;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.UI;

namespace Pulse.Settings;

/// <summary>
/// The lower part of a provider's page: what the card shows, the usage curve, the last check and the
/// service's status. Empty until Pulse says something about the page, which it does only while it is open.
/// </summary>
internal sealed class InsightSections
{
    private readonly ContentsSection contents;
    private readonly CurveSection curve;
    private readonly DiagnosticsSection diagnostics;
    private readonly StatusSection status;
    private readonly MetricsGroup metrics = new();
    private readonly CachesGroup caches = new();
    private readonly CreditsGroup credits;
    private readonly UsageGroup usage;

    public StackPanel Element { get; } = new() { Spacing = 4 };

    /// <summary>The servers' replies are open, so they are wanted.</summary>
    public bool Replies => diagnostics.RepliesOpen;

    /// <param name="focus">Puts the cursor in the field for the "editKey" or the "editAddress".</param>
    /// <param name="watch">What is wanted from Pulse has changed.</param>
    public InsightSections(string account, Action<object> send, Action<string> focus, Action watch)
    {
        contents = new ContentsSection(send);
        curve = new CurveSection(account, send);
        credits = new CreditsGroup(account, send);
        usage = new UsageGroup(account, send);
        diagnostics = new DiagnosticsSection(account, send, focus, watch);
        status = new StatusSection(send);
        Element.Children.Add(usage.Element);
        Element.Children.Add(contents.Element);
        Element.Children.Add(curve.Element);
        Element.Children.Add(metrics.Element);
        Element.Children.Add(credits.Element);
        Element.Children.Add(caches.Element);
        Element.Children.Add(diagnostics.Element);
        Element.Children.Add(status.Element);
    }

    public void Tell(PageDetail told)
    {
        usage.Tell(told.Usage);
        contents.Tell(told.Card);
        curve.Tell(told.Curve);
        metrics.Tell(told.Metrics);
        credits.Tell(told.Credits);
        caches.Tell(told.Caches);
        diagnostics.Tell(told.Diagnostics);
        status.Tell(told.Status);
        if (told.Copy is { } copy)
        {
            diagnostics.Take(copy);
        }
    }

    /// <summary>The page is left: the replies are not kept behind it.</summary>
    public void Leave() => diagnostics.CloseReplies();

    /// <summary>Everything open, for the pictures.</summary>
    public void Pose()
    {
        contents.Open();
        diagnostics.Open();
        status.Open();
    }

    // ---- What the sections are put together from

    /// <summary>A name with a note under it and something on the right, as wide as the card.</summary>
    public static Grid Row(TextBlock name, TextBlock? note, FrameworkElement? control)
    {
        name.TextWrapping = TextWrapping.Wrap;
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        words.Children.Add(name);
        if (note is not null)
        {
            words.Children.Add(note);
        }
        var row = new Grid { ColumnSpacing = 16, Padding = new Thickness(16, 10, 16, 10), MinHeight = 48 };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.Children.Add(words);
        if (control is not null)
        {
            control.VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(control, 1);
            row.Children.Add(control);
        }
        return row;
    }

    public static Border Divider() => new() { Style = Parts.Look("Divider") };

    /// <summary>A card that opens below its first row.</summary>
    public static Expander Folded(FrameworkElement header, UIElement content) => new()
    {
        Header = header,
        Content = content,
        Padding = new Thickness(0),
        HorizontalAlignment = HorizontalAlignment.Stretch,
        HorizontalContentAlignment = HorizontalAlignment.Stretch,
    };

    public static void Say(TextBlock block, string? text)
    {
        block.Text = text ?? "";
        block.Visibility = string.IsNullOrEmpty(text) ? Visibility.Collapsed : Visibility.Visible;
    }

    /// <summary>"#RRGGBB", as Pulse sends the colours of a page.</summary>
    public static SolidColorBrush Brush(string colour)
    {
        var rgb = int.Parse(colour.AsSpan(1), NumberStyles.HexNumber, CultureInfo.InvariantCulture);
        return new SolidColorBrush(Color.FromArgb(255, (byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb));
    }

    /// <summary>In the page's colour, or in the quiet one when it is a state Pulse does not know.</summary>
    public static void Paint(TextBlock block, string? colour)
    {
        if (colour is null)
        {
            // Back to the style's own.
            block.ClearValue(TextBlock.ForegroundProperty);
        }
        else
        {
            block.Foreground = Brush(colour);
        }
    }
}

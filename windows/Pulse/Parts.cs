using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Markup;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace Pulse;

/// <summary>An icon in one colour, from icons.txt or lines.txt (Scripts/windows-icons.py).</summary>
internal sealed class Mark : FrameworkElement
{
    private sealed record Shape(Rect Box, double Opacity, double Stroke, Geometry Outline);

    private static readonly Dictionary<string, List<Shape>> Shapes = Load();

    /// <summary>An extension's own picture, drawn in its own colours.</summary>
    private const string Own = "file:";

    private readonly List<Shape> shapes;
    private readonly Brush brush;
    private readonly ImageSource? picture;

    public Mark(string name, double size, Brush brush)
    {
        this.brush = brush;
        shapes = Shapes.TryGetValue(name, out var found) ? found : Shapes["extension"];
        picture = name.StartsWith(Own, StringComparison.Ordinal) ? Read(name[Own.Length..]) : null;
        Width = Height = size;
    }

    /// <summary>Null when it cannot be read, and then the puzzle piece is drawn.</summary>
    private static ImageSource? Read(string file)
    {
        try
        {
            var image = new BitmapImage();
            image.BeginInit();
            // Read now, so that the file can be replaced.
            image.CacheOption = BitmapCacheOption.OnLoad;
            image.UriSource = new Uri(file);
            image.EndInit();
            image.Freeze();
            return image;
        }
        catch (Exception problem) when (problem is IOException or NotSupportedException or FileFormatException
            or UnauthorizedAccessException or UriFormatException)
        {
            return null;
        }
    }

    protected override void OnRender(DrawingContext drawing)
    {
        if (picture is not null)
        {
            var fit = Math.Min(Width / picture.Width, Height / picture.Height);
            double wide = picture.Width * fit, high = picture.Height * fit;
            drawing.DrawImage(picture, new Rect((Width - wide) / 2, (Height - high) / 2, wide, high));
            return;
        }
        foreach (var shape in shapes)
        {
            var scale = Math.Min(Width / shape.Box.Width, Height / shape.Box.Height);
            var left = (Width - shape.Box.Width * scale) / 2 - shape.Box.X * scale;
            var top = (Height - shape.Box.Height * scale) / 2 - shape.Box.Y * scale;
            drawing.PushTransform(new MatrixTransform(scale, 0, 0, scale, left, top));
            drawing.PushOpacity(shape.Opacity);
            if (shape.Stroke > 0)
            {
                var pen = new Pen(brush, shape.Stroke)
                {
                    StartLineCap = PenLineCap.Round,
                    EndLineCap = PenLineCap.Round,
                    LineJoin = PenLineJoin.Round,
                };
                drawing.DrawGeometry(null, pen, shape.Outline);
            }
            else
            {
                drawing.DrawGeometry(brush, null, shape.Outline);
            }
            drawing.Pop();
            drawing.Pop();
        }
    }

    private static Dictionary<string, List<Shape>> Load()
    {
        var all = new Dictionary<string, List<Shape>>();
        Load(all, "icons.txt");
        Load(all, "lines.txt");
        return all;
    }

    private static void Load(Dictionary<string, List<Shape>> all, string file)
    {
        using var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream(file)
            ?? throw new InvalidOperationException($"{file} is not in the program");
        using var reader = new StreamReader(stream);
        while (reader.ReadLine() is { } line)
        {
            var parts = line.Split('|');
            if (parts.Length != 5)
            {
                continue;
            }
            var box = Array.ConvertAll(parts[1].Split(' '), Number);
            var outline = Geometry.Parse(parts[4]);
            outline.Freeze();
            if (!all.TryGetValue(parts[0], out var shapes))
            {
                all[parts[0]] = shapes = new List<Shape>();
            }
            shapes.Add(new Shape(new Rect(box[0], box[1], box[2], box[3]), Number(parts[2]), Number(parts[3]), outline));
        }
    }

    private static double Number(string text) => double.Parse(text, CultureInfo.InvariantCulture);
}

/// <summary>How much of a limit is used.</summary>
internal sealed class Bar : FrameworkElement
{
    private readonly double fraction;
    private readonly Brush fill;
    private readonly Brush track;

    public Bar(double fraction, Brush fill, Brush track)
    {
        this.fraction = fraction;
        this.fill = fill;
        this.track = track;
        Height = 5;
    }

    protected override void OnRender(DrawingContext drawing)
    {
        var radius = ActualHeight / 2;
        drawing.DrawRoundedRectangle(track, null, new Rect(0, 0, ActualWidth, ActualHeight), radius, radius);
        if (fraction > 0)
        {
            // Never narrower than its own round ends: something has been used.
            var width = Math.Max(ActualWidth * Math.Min(fraction, 1), Math.Min(ActualHeight, ActualWidth));
            drawing.DrawRoundedRectangle(fill, null, new Rect(0, 0, width, ActualHeight), radius, radius);
        }
    }
}

/// <summary>The fonts, a thin scroll bar, and pictures of a window.</summary>
internal static class Parts
{
    private const string Names =
        "xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" "
        + "xmlns:x=\"http://schemas.microsoft.com/winfx/2006/xaml\"";

    private static readonly ControlTemplate ScrollBarShape = (ControlTemplate)XamlReader.Parse($$$"""
        <ControlTemplate TargetType="ScrollBar" {{{Names}}}>
          <Grid Background="Transparent">
            <Track x:Name="PART_Track" IsDirectionReversed="True">
              <Track.DecreaseRepeatButton>
                <RepeatButton Command="ScrollBar.PageUpCommand" Opacity="0" Focusable="False" />
              </Track.DecreaseRepeatButton>
              <Track.IncreaseRepeatButton>
                <RepeatButton Command="ScrollBar.PageDownCommand" Opacity="0" Focusable="False" />
              </Track.IncreaseRepeatButton>
              <Track.Thumb>
                <Thumb Background="{Binding Foreground, RelativeSource={RelativeSource TemplatedParent}}">
                  <Thumb.Template>
                    <ControlTemplate TargetType="Thumb">
                      <Grid Background="Transparent">
                        <Border Margin="3,2" CornerRadius="2" Background="{TemplateBinding Background}" />
                      </Grid>
                    </ControlTemplate>
                  </Thumb.Template>
                </Thumb>
              </Track.Thumb>
            </Track>
          </Grid>
        </ControlTemplate>
        """);

    /// <summary>Saves a picture of a window as sharp as the screen is, so that it shows what a user sees.</summary>
    /// <param name="part">Only this much of it.</param>
    public static void Save(Window window, string file, Rect? part = null)
    {
        var scale = VisualTreeHelper.GetDpi(window).DpiScaleX;
        var bitmap = new RenderTargetBitmap(
            (int)Math.Ceiling(window.ActualWidth * scale),
            (int)Math.Ceiling(window.ActualHeight * scale),
            96 * scale,
            96 * scale,
            PixelFormats.Pbgra32);
        bitmap.Render(window);
        var encoder = new PngBitmapEncoder();
        BitmapSource picture = bitmap;
        if (part is { } wanted)
        {
            var left = (int)Math.Round(wanted.X * scale);
            var top = (int)Math.Round(wanted.Y * scale);
            picture = new CroppedBitmap(bitmap, new Int32Rect(
                left,
                top,
                Math.Min((int)Math.Round(wanted.Width * scale), bitmap.PixelWidth - left),
                Math.Min((int)Math.Round(wanted.Height * scale), bitmap.PixelHeight - top)));
        }
        encoder.Frames.Add(BitmapFrame.Create(picture));
        using var stream = File.Create(file);
        encoder.Save(stream);
    }

    /// <summary>A thin bar without arrows. Only the panel's vertical lists show one.</summary>
    public static Style ThinScrollBar(Theme theme)
    {
        var style = new Style(typeof(ScrollBar));
        style.Setters.Add(new Setter(Control.TemplateProperty, ScrollBarShape));
        style.Setters.Add(new Setter(Control.ForegroundProperty, theme.Secondary));
        style.Setters.Add(new Setter(FrameworkElement.WidthProperty, 10.0));
        style.Setters.Add(new Setter(FrameworkElement.MinWidthProperty, 10.0));
        return style;
    }

    /// <summary>
    /// The language, the font and how letters are drawn, for a window. Below 150% they are fitted to the pixels:
    /// small text, Chinese above all, blurs otherwise. Fitted letters look right only at their own size.
    /// ClearType is not to be had, since these windows are see-through.
    /// </summary>
    /// <param name="scale">Of the screen.</param>
    public static void Write(Window window, Picture told, double scale)
    {
        window.Language = XmlLanguage.GetLanguage(told.Language);
        window.FontFamily = Font(told.Language, told.Font);
        TextOptions.SetTextFormattingMode(
            window,
            scale < 1.5 ? TextFormattingMode.Display : TextFormattingMode.Ideal);
    }

    /// <summary>
    /// Letters where everything round them is drawn at <paramref name="size"/>: a whole size of their own,
    /// not shrunk with the rest, since only so they are sharp, and never too small to read Chinese in.
    /// </summary>
    /// <param name="height">At the usual size, on which <paramref name="size"/> is 1.</param>
    public static void Letters(TextBlock text, double height, double size)
    {
        text.FontSize = Math.Max(Math.Ceiling(height * size), size < 0.8 ? 10 : 11);
        text.LayoutTransform = size == 1 ? Transform.Identity : new ScaleTransform(1 / size, 1 / size);
    }

    /// <summary>Named for each language, since the same character is drawn differently in each.</summary>
    /// <param name="chosen">In front of the usual ones, which fill in what it lacks.</param>
    private static FontFamily Font(string language, string? chosen) => new(
        // A comma goes between names, so one inside a name is written twice.
        (chosen is null ? "" : chosen.Replace(",", ",,") + ", ") + "Segoe UI Variable Text, Segoe UI, " + language switch
    {
        "zh-Hant" => "Microsoft JhengHei UI",
        "ja" => "Yu Gothic UI, Meiryo UI",
        "ko" => "Malgun Gothic",
        _ => "Microsoft YaHei UI",
    });

    /// <summary>The fonts on this computer that can be read, by the name each has in the user's language.</summary>
    public static List<KeyValuePair<string, string>> Fonts(string culture)
    {
        var symbols = new[] { "Marlett", "Webdings", "Wingdings", "Symbol", "MDL2", "Icons", "Emoji" };
        var language = XmlLanguage.GetLanguage(culture);
        return System.Windows.Media.Fonts.SystemFontFamilies
            .Where(font => !symbols.Any(symbol => font.Source.Contains(symbol, StringComparison.OrdinalIgnoreCase)))
            .Select(font => KeyValuePair.Create(
                font.Source, font.FamilyNames.TryGetValue(language, out var name) ? name : font.Source))
            .OrderBy(font => font.Value, StringComparer.CurrentCultureIgnoreCase)
            .ToList();
    }
}

/// <summary>A button that is only its content and a rounded background.</summary>
internal sealed class Flat : Button
{
    public Flat(UIElement content, Brush background, Brush hover, double radius)
    {
        Content = content;
        Background = background;
        BorderThickness = new Thickness(0);
        Cursor = Cursors.Hand;
        HorizontalContentAlignment = HorizontalAlignment.Stretch;
        VerticalContentAlignment = VerticalAlignment.Center;
        Template = Rounded(radius);
        MouseEnter += (_, _) => Background = hover;
        MouseLeave += (_, _) => Background = background;
    }

    private static ControlTemplate Rounded(double radius)
    {
        var content = new FrameworkElementFactory(typeof(ContentPresenter));
        content.SetValue(HorizontalAlignmentProperty, new TemplateBindingExtension(HorizontalContentAlignmentProperty));
        content.SetValue(VerticalAlignmentProperty, new TemplateBindingExtension(VerticalContentAlignmentProperty));
        var border = new FrameworkElementFactory(typeof(Border));
        border.SetValue(Border.CornerRadiusProperty, new CornerRadius(radius));
        border.SetValue(Border.BackgroundProperty, new TemplateBindingExtension(BackgroundProperty));
        border.SetValue(Border.PaddingProperty, new TemplateBindingExtension(PaddingProperty));
        border.AppendChild(content);
        return new ControlTemplate(typeof(Button)) { VisualTree = border };
    }
}

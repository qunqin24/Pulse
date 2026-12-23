using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Reflection;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Markup;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace Pulse;

/// <summary>A provider's icon in one colour, from icons.txt (Scripts/windows-icons.py).</summary>
internal sealed class Mark : FrameworkElement
{
    private sealed record Shape(Rect Box, double Opacity, double Stroke, Geometry Outline);

    private static readonly Dictionary<string, List<Shape>> Shapes = Load();

    private readonly List<Shape> shapes;
    private readonly Brush brush;

    public Mark(string name, double size, Brush brush)
    {
        this.brush = brush;
        shapes = Shapes.TryGetValue(name, out var found) ? found : Shapes["extension"];
        Width = Height = size;
    }

    protected override void OnRender(DrawingContext drawing)
    {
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
        using var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("icons.txt")
            ?? throw new InvalidOperationException("icons.txt is not in the program");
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
        return all;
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

/// <summary>An on/off switch.</summary>
internal sealed class Switch : ToggleButton
{
    private readonly Theme theme;

    public Switch(Theme theme, bool on)
    {
        this.theme = theme;
        Template = null;
        Width = 36;
        Height = 20;
        IsChecked = on;
        Cursor = Cursors.Hand;
        Checked += (_, _) => InvalidateVisual();
        Unchecked += (_, _) => InvalidateVisual();
    }

    protected override void OnRender(DrawingContext drawing)
    {
        var on = IsChecked == true;
        var pen = on ? null : new Pen(theme.Secondary, 1);
        drawing.DrawRoundedRectangle(on ? theme.Accent : Brushes.Transparent, pen, new Rect(0.5, 0.5, 35, 19), 9.5, 9.5);
        drawing.DrawEllipse(on ? theme.OnAccent : theme.Secondary, null, new Point(on ? 26 : 10, 10), 6, 6);
    }
}

/// <summary>The fonts, and the standard controls in plainer shapes.</summary>
internal static class Parts
{
    private const string Names =
        "xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" "
        + "xmlns:x=\"http://schemas.microsoft.com/winfx/2006/xaml\"";

    public static readonly ControlTemplate RoundedTextBox = Field("TextBox");
    public static readonly ControlTemplate RoundedPasswordBox = Field("PasswordBox");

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

    private static ControlTemplate Field(string control) => (ControlTemplate)XamlReader.Parse($$"""
        <ControlTemplate TargetType="{{control}}" {{Names}}>
          <Border CornerRadius="4" Background="{TemplateBinding Background}"
                  BorderBrush="{TemplateBinding BorderBrush}" BorderThickness="{TemplateBinding BorderThickness}">
            <ScrollViewer x:Name="PART_ContentHost" Margin="{TemplateBinding Padding}" Focusable="False"
                          HorizontalScrollBarVisibility="Hidden" VerticalScrollBarVisibility="Hidden" />
          </Border>
        </ControlTemplate>
        """);

    /// <summary>Saves a picture of a window as sharp as the screen is, so that it shows what a user sees.</summary>
    public static void Save(Window window, string file)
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
        encoder.Frames.Add(BitmapFrame.Create(bitmap));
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

    /// <summary>Named for each language, since the same character is drawn differently in each.</summary>
    public static FontFamily Font(string language) => new("Segoe UI Variable Text, Segoe UI, " + language switch
    {
        "zh-Hant" => "Microsoft JhengHei UI",
        "ja" => "Yu Gothic UI, Meiryo UI",
        "ko" => "Malgun Gothic",
        _ => "Microsoft YaHei UI",
    });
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

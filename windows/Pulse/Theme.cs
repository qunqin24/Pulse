using System;
using System.Windows;
using System.Windows.Media;
using Microsoft.Win32;

namespace Pulse;

/// <summary>The colours, light or dark as Windows is set.</summary>
internal sealed class Theme
{
    public bool Dark { get; }
    public Brush Surface { get; }
    public Brush Edge { get; }
    public Brush Primary { get; }
    public Brush Secondary { get; }
    public Brush Track { get; }
    public Brush Hover { get; }
    public Brush Accent { get; }
    public Brush OnAccent { get; }
    public Brush Alert { get; }
    /// <summary>A bar for a day that is over.</summary>
    public Brush Past { get; }

    private Theme(bool dark)
    {
        Dark = dark;
        if (SystemParameters.HighContrast)
        {
            Surface = SystemColors.WindowBrush;
            Primary = Secondary = Edge = SystemColors.WindowTextBrush;
            Track = Hover = SystemColors.ControlBrush;
            Accent = SystemColors.HighlightBrush;
            OnAccent = SystemColors.HighlightTextBrush;
            Alert = Past = SystemColors.WindowTextBrush;
            return;
        }
        var ink = dark ? Colors.White : Colors.Black;
        Surface = Solid(dark ? Color.FromRgb(0x2B, 0x2B, 0x2B) : Color.FromRgb(0xF9, 0xF9, 0xF9));
        Edge = Solid(Faded(ink, dark ? 0.16 : 0.12));
        Primary = Solid(Faded(ink, 0.9));
        Secondary = Solid(Faded(ink, 0.62));
        Track = Solid(Faded(ink, 0.12));
        Hover = Solid(Faded(ink, 0.07));
        Past = Solid(Faded(ink, 0.36));
        var accent = SystemParameters.WindowGlassColor;
        accent.A = 255;
        Accent = Solid(accent);
        // White on a light accent colour cannot be read.
        var light = (0.299 * accent.R + 0.587 * accent.G + 0.114 * accent.B) > 160;
        OnAccent = Solid(light ? Colors.Black : Colors.White);
        Alert = Tone("warning");
    }

    public static Theme Current() => new(!IsLight("AppsUseLightTheme"));

    public static Theme Of(bool dark) => new(dark);

    /// <summary>The taskbar has a setting of its own.</summary>
    public static bool TaskbarIsDark() => !IsLight("SystemUsesLightTheme");

    private static bool IsLight(string name)
    {
        try
        {
            var value = Registry.GetValue(
                @"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", name, 1);
            return value is not int number || number != 0;
        }
        catch (Exception)
        {
            return true;
        }
    }

    /// <summary>The Mac's colours for how full a limit is (UsageTint.swift).</summary>
    public static Color ToneColor(string tone, bool dark) => (tone, dark) switch
    {
        ("good", true) => Color.FromRgb(0, 230, 140),
        ("good", false) => Color.FromRgb(0, 148, 89),
        ("caution", true) => Color.FromRgb(255, 194, 38),
        ("caution", false) => Color.FromRgb(194, 125, 0),
        ("warning", true) => Color.FromRgb(255, 79, 66),
        ("warning", false) => Color.FromRgb(222, 56, 43),
        (_, true) => Color.FromRgb(217, 23, 33),
        (_, false) => Color.FromRgb(173, 15, 26),
    };

    /// <summary>The user's colour for the ring, or that of how full it is.</summary>
    public static Color RingColor(Ring? ring, bool dark)
    {
        if (ring?.Colour is { } own)
        {
            // The core has checked that it is "#RRGGBB".
            return (Color)ColorConverter.ConvertFromString(own);
        }
        return ToneColor(ring?.Tone ?? "good", dark);
    }

    public Brush Tone(string tone) => Solid(ToneColor(tone, Dark));

    private static Color Faded(Color color, double opacity) =>
        Color.FromArgb((byte)Math.Round(opacity * 255), color.R, color.G, color.B);

    private static Brush Solid(Color color)
    {
        var brush = new SolidColorBrush(color);
        brush.Freeze();
        return brush;
    }
}

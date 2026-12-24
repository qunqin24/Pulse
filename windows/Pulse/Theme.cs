using System;
using System.Collections.Generic;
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
    /// <summary>The panel, below its colour, and what lies on it.</summary>
    public Brush Ground { get; }
    public Brush Tile { get; }
    public Brush Chosen { get; }
    public Brush OnChosen { get; }

    /// <summary>How far down the panel its colour reaches.</summary>
    private const double Reach = 210;

    private static readonly Color DarkGround = Color.FromRgb(0x10, 0x10, 0x12);
    private static readonly Color LightGround = Color.FromRgb(0xFA, 0xFA, 0xFB);
    private static readonly Color Plain = Color.FromRgb(0x8A, 0x8F, 0x9C);

    /// <summary>The colour each brand is known by, by its icon. The others are grey.</summary>
    private static readonly Dictionary<string, Color> Brands = new()
    {
        ["alibabacloud"] = Color.FromRgb(0xFF, 0x6A, 0x00),
        ["antigravity"] = Color.FromRgb(0x42, 0x85, 0xF4),
        ["claude"] = Color.FromRgb(0xD9, 0x77, 0x57),
        ["deepseek"] = Color.FromRgb(0x4D, 0x6B, 0xFE),
        ["gemini"] = Color.FromRgb(0x42, 0x85, 0xF4),
        ["geminicli"] = Color.FromRgb(0x42, 0x85, 0xF4),
        ["huggingface"] = Color.FromRgb(0xFF, 0x9D, 0x00),
        ["kimi"] = Color.FromRgb(0x17, 0x83, 0xFF),
        ["minimax"] = Color.FromRgb(0xE7, 0x35, 0x62),
        ["mistral"] = Color.FromRgb(0xFA, 0x52, 0x0F),
        ["moonshot"] = Color.FromRgb(0x17, 0x83, 0xFF),
        ["openai"] = Color.FromRgb(0x10, 0xA3, 0x7F),
        ["perplexity"] = Color.FromRgb(0x20, 0x80, 0x8D),
        ["qwen"] = Color.FromRgb(0x61, 0x5C, 0xED),
        ["tencent"] = Color.FromRgb(0x00, 0x52, 0xD9),
        ["volcengine"] = Color.FromRgb(0x00, 0x6E, 0xFF),
        ["xiaomimimo"] = Color.FromRgb(0xFF, 0x69, 0x00),
        ["zai"] = Color.FromRgb(0x2D, 0x6B, 0xFF),
    };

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
            Ground = SystemColors.WindowBrush;
            Tile = SystemColors.ControlBrush;
            Chosen = SystemColors.HighlightBrush;
            OnChosen = SystemColors.HighlightTextBrush;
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
        Ground = Solid(dark ? DarkGround : LightGround);
        Tile = Solid(Faded(ink, dark ? 0.075 : 0.05));
        Chosen = Solid(Faded(ink, dark ? 0.17 : 0.11));
        OnChosen = Primary;
    }

    /// <summary>The panel's own background: a provider's colour at the top, gone further down.</summary>
    /// <param name="icon">None for the overview.</param>
    public Brush Wash(string? icon)
    {
        if (SystemParameters.HighContrast)
        {
            return Ground;
        }
        var ground = Dark ? DarkGround : LightGround;
        var top = Mixed(ground, icon is null ? Plain : Brand(icon), Dark ? 0.3 : 0.22);
        var brush = new LinearGradientBrush(top, ground, new Point(0, 0), new Point(0, Reach))
        {
            MappingMode = BrushMappingMode.Absolute,
        };
        brush.Freeze();
        return brush;
    }

    /// <summary>For the bars of a provider's days.</summary>
    public Brush Bars(string icon) => SystemParameters.HighContrast
        ? Primary
        : Solid(Mixed(Brand(icon), Dark ? Colors.White : Colors.Black, Dark ? 0.18 : 0.08));

    private static Color Brand(string icon) => Brands.TryGetValue(icon, out var colour) ? colour : Plain;

    private static Color Mixed(Color from, Color to, double share)
    {
        byte Between(byte a, byte b) => (byte)Math.Round(a + (b - a) * share);
        return Color.FromRgb(Between(from.R, to.R), Between(from.G, to.G), Between(from.B, to.B));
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

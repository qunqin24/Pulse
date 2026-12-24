using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Reflection;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Markup;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Path = Microsoft.UI.Xaml.Shapes.Path;

namespace Pulse.Settings;

/// <summary>An icon in one colour: a provider's from icons.txt, or a line icon from lines.txt (Scripts/windows-icons.py).</summary>
internal static class Marks
{
    private sealed record Shape(double[] Box, double Opacity, double Stroke, string Outline);

    private static readonly Dictionary<string, List<Shape>> Shapes = Load();

    /// <param name="ink">One colour for it, in place of that of the theme.</param>
    public static FrameworkElement Draw(string name, double size, Brush? ink = null)
    {
        var mark = new Grid { Width = size, Height = size };
        // An extension's own picture, in its own colours. One that cannot be read leaves its place empty.
        if (name.StartsWith("file:", StringComparison.Ordinal))
        {
            mark.Children.Add(new Image { Source = new BitmapImage(new Uri(name["file:".Length..])) });
            return mark;
        }
        foreach (var shape in Shapes.TryGetValue(name, out var found) ? found : Shapes["extension"])
        {
            var path = new Path
            {
                Style = Parts.Look(shape.Stroke > 0 ? "Outlined" : "Filled"),
                Data = (Geometry)XamlBindingHelper.ConvertValue(typeof(Geometry), shape.Outline),
                Opacity = shape.Opacity,
                RenderTransform = new TranslateTransform { X = -shape.Box[0], Y = -shape.Box[1] },
            };
            if (shape.Stroke > 0)
            {
                path.StrokeThickness = shape.Stroke;
            }
            if (ink is not null && shape.Stroke > 0)
            {
                path.Stroke = ink;
            }
            else if (ink is not null)
            {
                path.Fill = ink;
            }
            var area = new Canvas { Width = shape.Box[2], Height = shape.Box[3] };
            area.Children.Add(path);
            mark.Children.Add(new Viewbox { Child = area });
        }
        return mark;
    }

    private static Dictionary<string, List<Shape>> Load()
    {
        var all = new Dictionary<string, List<Shape>>();
        foreach (var file in new[] { "icons.txt", "lines.txt" })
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
                if (!all.TryGetValue(parts[0], out var shapes))
                {
                    all[parts[0]] = shapes = new List<Shape>();
                }
                shapes.Add(new Shape(
                    Array.ConvertAll(parts[1].Split(' '), Number), Number(parts[2]), Number(parts[3]), parts[4]));
            }
        }
        return all;
    }

    private static double Number(string text) => double.Parse(text, CultureInfo.InvariantCulture);
}

using System;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.System;

namespace Pulse.Settings;

/// <summary>
/// The request for a star on GitHub, at the top of the window (StarRequestBanner.swift). It is made once:
/// the core is told as soon as it can be seen.
/// </summary>
internal sealed class StarBanner
{
    private readonly Action<object> send;
    private readonly Button open = new();
    private string address = "";
    private bool told;

    public InfoBar Element { get; } = new()
    {
        Severity = InfoBarSeverity.Informational,
        IsIconVisible = false,
        IsOpen = false,
        Margin = new Thickness(36, 16, 36, 0),
    };

    public StarBanner(Action<object> send)
    {
        this.send = send;
        open.Click += async (_, _) =>
        {
            Close();
            await Launcher.LaunchUriAsync(new Uri(address));
        };
        Element.ActionButton = open;
        Element.CloseButtonClick += (_, _) => Close();
    }

    private void Close() => send(new { @do = "star", id = "close" });

    /// <param name="seen">The window is on screen.</param>
    public void Tell(StarRequest? request, bool seen)
    {
        Element.IsOpen = request is not null;
        if (request is null)
        {
            return;
        }
        Element.Message = request.Text;
        open.Content = request.Button;
        address = request.Address;
        if (seen && !told)
        {
            told = true;
            send(new { @do = "star", id = "shown" });
        }
    }
}

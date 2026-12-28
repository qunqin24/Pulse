using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Text.Json;
using System.Threading.Tasks;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.Web.WebView2.Core;
using Windows.Graphics;

namespace Pulse.Settings;

/// <summary>
/// "Sign in…" on a provider's page: the provider's own page in a WebView2 with a profile made for this one
/// window and removed with it. When the person says they are signed in, what the profile holds for that
/// provider goes to Pulse, which keeps it as it keeps a pasted cookie (service/web_sign_in.rs). Nothing is
/// typed, read or clicked for them, and no address or cookie is written anywhere.
/// </summary>
internal sealed class SignInWindow
{
    /// <summary>One at a time.</summary>
    private static SignInWindow? open;

    private readonly Action<object> send;
    private readonly string account;
    private readonly string profile;
    private readonly Window window = new();
    private readonly WebView2 web = new();
    private readonly TextBlock address;
    private readonly TextBlock status;
    private readonly Button save;
    private readonly TaskCompletionSource<bool> browserGone = new();
    private WebSignIn offer;
    private CoreWebView2? core;
    private long turn;
    private bool finishing;
    private bool finished;

    /// <summary>Opens the window, or brings forward the one that is open.</summary>
    public static void Show(WebSignIn offer, string account, Action<object> send)
    {
        if (open is { } already)
        {
            already.window.Activate();
            return;
        }
        Sweep(offer.Folder);
        open = new SignInWindow(offer, account, send);
        _ = open.Begin();
    }

    /// <summary>What the core says now about the window that is open.</summary>
    public static void Hear(string account, WebSignIn? now)
    {
        if (open is not { } window || window.account != account || now is null)
        {
            return;
        }
        window.offer = now;
        if (now.Turn != window.turn)
        {
            return;
        }
        if (now.Saved)
        {
            _ = window.Finish();
        }
        else
        {
            window.status.Text = now.Said ?? "";
        }
    }

    /// <summary>Window.Close does not raise AppWindow.Closing, so whatever closes the window comes here.</summary>
    public static void Shut() => _ = open?.Finish();

    /// <summary>For the pictures of the design: the open window's own bars. A WebView2 is not drawn into one.</summary>
    public static UIElement? Drawn => open?.window.Content;

    /// <summary>Profiles left by a window that could not remove its own, as when Pulse was quit.</summary>
    public static void Sweep(string folder)
    {
        if (open is not null)
        {
            return;
        }
        try
        {
            foreach (var left in Directory.GetDirectories(Root(folder)))
            {
                Delete(left);
            }
        }
        catch (Exception problem) when (problem is IOException or UnauthorizedAccessException)
        {
            // Nothing was left.
        }
    }

    private static string Root(string folder) =>
        folder == "" ? Path.Combine(Path.GetTempPath(), "PulseSampleSignIn") : folder;

    private static void Delete(string folder)
    {
        try
        {
            Directory.Delete(folder, true);
        }
        catch (Exception problem) when (problem is IOException or UnauthorizedAccessException)
        {
            // A browser process still holds it; the next sweep takes it.
        }
    }

    private SignInWindow(WebSignIn offer, string account, Action<object> send)
    {
        this.offer = offer;
        this.account = account;
        this.send = send;
        profile = Path.Combine(Root(offer.Folder), Guid.NewGuid().ToString("N"));

        var instruction = Parts.Text(offer.Instruction, "BodyTextBlockStyle");
        address = Parts.Text(Shown(offer.Url), "Note");
        address.TextWrapping = TextWrapping.NoWrap;
        address.TextTrimming = TextTrimming.CharacterEllipsis;
        var top = new StackPanel { Spacing = 4, Padding = new Thickness(16, 12, 16, 12) };
        top.Children.Add(instruction);
        top.Children.Add(address);

        status = Parts.Text("", "Note");
        status.VerticalAlignment = VerticalAlignment.Center;
        var cancel = new Button { Content = offer.Cancel };
        cancel.Click += async (_, _) => await Finish();
        save = new Button { Content = offer.Save, Style = Parts.Look("AccentButtonStyle"), IsEnabled = false };
        save.Click += async (_, _) => await HandOver();
        var bottom = new Grid { ColumnSpacing = 8, Padding = new Thickness(16, 12, 16, 12) };
        bottom.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        bottom.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        bottom.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        bottom.Children.Add(status);
        Grid.SetColumn(cancel, 1);
        bottom.Children.Add(cancel);
        Grid.SetColumn(save, 2);
        bottom.Children.Add(save);

        var root = new Grid { Style = Parts.Look("Solid") };
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        root.Children.Add(top);
        Grid.SetRow(web, 1);
        root.Children.Add(web);
        Grid.SetRow(bottom, 2);
        root.Children.Add(bottom);
        AutomationProperties.SetName(web, offer.Title);

        window.Title = offer.Title;
        window.Content = root;
        window.AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Pulse.ico"));
        Place();
        window.AppWindow.Closing += (sender, closing) =>
        {
            if (!finished)
            {
                closing.Cancel = true;
                _ = Finish();
            }
        };
        window.Closed += (_, _) => open = null;
        window.Activate();
    }

    private void Place()
    {
        var scale = GetDpiForWindow(WinRT.Interop.WindowNative.GetWindowHandle(window)) / 96.0;
        var area = DisplayArea.GetFromWindowId(window.AppWindow.Id, DisplayAreaFallback.Nearest).WorkArea;
        var wide = Math.Min((int)(900 * scale), area.Width);
        var tall = Math.Min((int)(760 * scale), area.Height);
        window.AppWindow.MoveAndResize(
            new RectInt32(area.X + (area.Width - wide) / 2, area.Y + (area.Height - tall) / 2, wide, tall));
    }

    [DllImport("user32.dll")]
    private static extern uint GetDpiForWindow(IntPtr window);

    private async Task Begin()
    {
        try
        {
            var environment = await CoreWebView2Environment.CreateWithOptionsAsync(
                "", profile, new CoreWebView2EnvironmentOptions());
            environment.BrowserProcessExited += (_, _) => browserGone.TrySetResult(true);
            await web.EnsureCoreWebView2Async(environment);
        }
        catch (Exception)
        {
            // No WebView2 on this PC, or it would not start. The message of the error is not shown or kept.
            status.Text = offer.Missing;
            return;
        }
        if (finishing || web.CoreWebView2 is not { } ready)
        {
            return;
        }
        core = ready;
        ready.Settings.IsPasswordAutosaveEnabled = false;
        ready.Settings.IsGeneralAutofillEnabled = false;
        ready.Settings.AreDevToolsEnabled = false;
        // The page is the provider's. It has nothing to say to Pulse and nothing to ask of this PC.
        ready.Settings.IsWebMessageEnabled = false;
        ready.Settings.AreHostObjectsAllowed = false;
        ready.PermissionRequested += (_, asked) => asked.State = CoreWebView2PermissionState.Deny;
        ready.NavigationStarting += (_, going) => going.Cancel = !Allowed(going.Uri);
        ready.SourceChanged += (_, _) => address.Text = Shown(ready.Source);
        ready.NewWindowRequested += (_, wanted) => wanted.Handled = !Allowed(wanted.Uri);
        ready.LaunchingExternalUriScheme += (_, launching) => launching.Cancel = true;
        ready.DownloadStarting += (_, download) => download.Cancel = true;
        ready.ProcessFailed += (_, failed) =>
        {
            if (Trouble.Ended(failed) && !finishing)
            {
                save.IsEnabled = false;
                web.Visibility = Visibility.Collapsed;
                status.Text = offer.Stopped;
            }
        };
        ready.Navigate(offer.Url);
        save.IsEnabled = true;
    }

    /// <summary>Only pages sent encrypted, and the empty page a sign-in popup begins with.</summary>
    private static bool Allowed(string address) =>
        address.StartsWith("https://", StringComparison.OrdinalIgnoreCase) || address == "about:blank";

    /// <summary>The site and path, never what follows them: that can carry a sign-in code.</summary>
    private static string Shown(string address) =>
        Uri.TryCreate(address, UriKind.Absolute, out var at) && at.Scheme == Uri.UriSchemeHttps
            ? $"https://{at.Host}{at.AbsolutePath}"
            : "";

    private static bool Under(string domain, string host)
    {
        var bare = domain.TrimStart('.');
        return bare.Equals(host, StringComparison.OrdinalIgnoreCase)
            || bare.EndsWith("." + host, StringComparison.OrdinalIgnoreCase);
    }

    private async Task HandOver()
    {
        if (core is not { } page || finishing)
        {
            return;
        }
        status.Text = "";
        var cookies = new List<object>();
        var values = new Dictionary<string, string>();
        try
        {
            if (offer.Host is { } host)
            {
                // With no address, every cookie of this profile.
                foreach (var cookie in await page.CookieManager.GetCookiesAsync(""))
                {
                    if (Under(cookie.Domain, host) || cookie.Domain == "." + offer.Shared)
                    {
                        cookies.Add(new
                        {
                            name = cookie.Name,
                            value = cookie.Value,
                            domain = cookie.Domain,
                            path = cookie.Path,
                            secure = cookie.IsSecure,
                        });
                    }
                }
            }
            else if (offer.Origin is { } origin)
            {
                // Read only while the page is the provider's own: the script looks where it is first.
                var read = await page.ExecuteScriptAsync(
                    $"location.origin === {JsonSerializer.Serialize(origin)}"
                    + $" ? Object.fromEntries({JsonSerializer.Serialize(offer.Keys)}"
                    + ".map(key => [key, localStorage.getItem(key) ?? ''])) : {}");
                foreach (var (key, value) in JsonSerializer.Deserialize<Dictionary<string, string>>(read) ?? new())
                {
                    if (value != "")
                    {
                        values[key] = value;
                    }
                }
            }
        }
        catch (Exception)
        {
            // The browser went away under us; the person can close the window and open it again.
            return;
        }
        // A number this run has not used, so that the answer is known to be for this press.
        turn = Math.Max(turn + 1, DateTime.UtcNow.Ticks);
        send(new { @do = "webSignIn", id = account, turn, cookies, values });
    }

    /// <summary>Clears the profile before the window goes, and removes its folder.</summary>
    private async Task Finish()
    {
        if (finishing)
        {
            return;
        }
        finishing = true;
        window.AppWindow.Hide();
        var started = core is not null;
        try
        {
            if (core is not null)
            {
                await core.Profile.ClearBrowsingDataAsync();
            }
        }
        catch (Exception)
        {
            // The folder is removed below all the same.
        }
        core = null;
        web.Close();
        if (started)
        {
            await Task.WhenAny(browserGone.Task, Task.Delay(TimeSpan.FromSeconds(5)));
        }
        Delete(profile);
        finished = true;
        window.Close();
    }
}

using System;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;

namespace Pulse;

/// <summary>
/// The Rust core, through its C functions (core/crates/pulse-shell/src/ffi.rs).
/// </summary>
internal sealed class Core : IDisposable
{
    private const string Library = "pulse_shell";

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate void Tell(IntPtr text, nuint length);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.I1)]
    private static extern bool pulse_open(byte[] options, nuint length, Tell tell);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]
    [return: MarshalAs(UnmanagedType.I1)]
    private static extern bool pulse_send(byte[] command, nuint length);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]
    private static extern void pulse_close();

    private static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web);

    // The core keeps calling this, so it must not be collected.
    private readonly Tell tell;
    private readonly Action<Picture, byte[]> show;
    private readonly Action<byte[]> detail;
    private bool open;

    /// <summary>Plays the year in review, in a window of the settings program.</summary>
    public void YearRecap() => Send(new { @do = "yearRecap", id = "open", value = "" });

    /// <summary>Asks for the first-run window, which the settings program shows when there is something to
    /// choose.</summary>
    public void Setup() => Send(new { @do = "setup", id = "open", value = "" });

    /// <summary>Given the Token spend page as JSON, or a recap's or the first-run window, which come beside the picture while open.
    /// Called on the core's thread.</summary>
    public Action<byte[]>? Spend { get; set; }

    /// <summary>Given a frame of a robot, as JSON. Called on a thread of the core's own.</summary>
    public Action<byte[]>? Robot { get; set; }

    /// <summary>Given the utilities' figures. Called on a thread of the core's own.</summary>
    public Action<ToolMessage>? Utilities { get; set; }

    /// <param name="show">Given the picture, and the JSON it came as. Called on the core's thread. It must not wait for the window.</param>
    /// <param name="detail">Given what only the settings window's open page shows, the same way.</param>
    public Core(Action<Picture, byte[]> show, Action<byte[]> detail)
    {
        this.show = show;
        this.detail = detail;
        tell = Told;
    }

    public bool Open(string culture, bool clock24, int firstWeekday, bool demo)
    {
        var options = JsonSerializer.SerializeToUtf8Bytes(new { culture, clock24, firstWeekday, demo });
        open = pulse_open(options, (nuint)options.Length, tell);
        return open;
    }

    /// <summary>Asks for the recap of a month, which the settings window then opens.</summary>
    public void Recap(string period) => Send(new { @do = "recap", id = "open", value = period });

    public void Looked() => Send(new { @do = "looked" });

    /// <summary>Reads one account again.</summary>
    public void Refresh(string id) => Send(new { @do = "refreshAccount", id });

    public void Refresh() => Send(new { @do = "refresh" });

    public void Enable(string id, bool on) => Send(new { @do = "enable", id, on });

    /// <summary>Changes one of an account's settings.</summary>
    public void Set(string id, string account, string value) => Send(new { @do = "set", id, account, value });

    /// <summary>Opens the provider's own page in the browser.</summary>
    public void UsagePage(string id) => Send(new { @do = "usagePage", id });

    /// <summary>A pulse:// link that was opened.</summary>
    public void Follow(string url) => Send(new { @do = "link", url });

    /// <summary>An account's card has been opened, so what this computer recorded is wanted.</summary>
    public void Card(string id) => Send(new { @do = "card", id });

    /// <summary>The robots the rail is showing, whether they hold still, and whether painting is dear.</summary>
    public void RobotsOnView(IEnumerable<string> ids, bool still, bool slow, double scale) =>
        Send(new { @do = "robots", ids, still, slow, scale });

    /// <summary>Whether the utilities can be seen, and the one whose card is open.</summary>
    public void WatchTools(bool watch, string? card) => Send(new { @do = "tools", watch, card });

    /// <summary>Changes a setting that belongs to no account.</summary>
    public void Choose(string id, string value) => Send(new { @do = "set", id, value });

    /// <summary>The fonts to choose from: the name each is known by, and the one to show.</summary>
    public void Fonts(IEnumerable<KeyValuePair<string, string>> fonts) =>
        Send(new { @do = "fonts", fonts = fonts.Select(font => new { id = font.Key, name = font.Value }) });

    /// <summary>The settings window is gone, so no page is open any more.</summary>
    public void Unwatch() => Send(new { @do = "watch", id = (string?)null, replies = false });

    public void MoveRail(string dock, double across, double down, string? screen) =>
        Send(new { @do = "rail", dock, across, down, screen });

    public void ShowRail(bool on) => Send(new { @do = "set", id = "showRail", value = on ? "on" : "off" });

    /// <param name="refused">The shortcuts that another program has.</param>
    public void Shortcuts(IEnumerable<string> refused) => Send(new { @do = "shortcuts", refused });

    /// <summary>Whether Windows refused to keep the rings out of screenshots.</summary>
    public void Capture(bool refused) => Send(new { @do = "capture", refused });

    /// <summary>The settings window is gone, whatever it was doing.</summary>
    public void NothingIsRecorded() => Send(new { @do = "recording", on = false });

    /// <summary>Nothing of Pulse is in use, so a downloaded update may restart it.</summary>
    public void Idle() => Send(new { @do = "idle" });

    /// <summary>The developer's message: its window was closed, "Don't show again", or one of its links.</summary>
    public void MessageClosed() => Send(new { @do = "messageClosed" });

    public void MessageDismissed() => Send(new { @do = "messageDismissed" });

    public void MessageLink(string url) => Send(new { @do = "messageLink", url });

    /// <summary>A command from the settings window, passed on as it is.</summary>
    public void Send(string command) => Send(Encoding.UTF8.GetBytes(command));

    private static void Send(object command) =>
        Send(JsonSerializer.SerializeToUtf8Bytes(command, command.GetType()));

    private static void Send(byte[] text)
    {
        pulse_send(text, (nuint)text.Length);
        Array.Clear(text);
    }

    private void Told(IntPtr text, nuint length)
    {
        // Nothing may be thrown back into the core.
        try
        {
            var bytes = new byte[(int)length];
            Marshal.Copy(text, bytes, 0, bytes.Length);
            if (bytes.AsSpan().StartsWith(Encoding.UTF8.GetBytes(Lines.Detail)))
            {
                detail(bytes);
                return;
            }
            if (bytes.AsSpan().StartsWith("{\"tools\":"u8))
            {
                if (JsonSerializer.Deserialize<ToolMessage>(bytes, Json) is { } figures)
                {
                    Utilities?.Invoke(figures);
                }
                return;
            }
            if (Robots.Is(bytes))
            {
                Robot?.Invoke(bytes);
                return;
            }
            if (bytes.AsSpan().StartsWith("{\"spend\":"u8) || bytes.AsSpan().StartsWith("{\"recap\":"u8)
                || bytes.AsSpan().StartsWith("{\"year\":"u8) || bytes.AsSpan().StartsWith("{\"setup\":"u8))
            {
                Spend?.Invoke(bytes);
                return;
            }
            var picture = JsonSerializer.Deserialize<Picture>(bytes, Json);
            if (picture is not null)
            {
                show(picture, bytes);
            }
        }
        catch (Exception problem)
        {
            System.Diagnostics.Debug.WriteLine(problem);
        }
    }

    public void Dispose()
    {
        if (open)
        {
            open = false;
            pulse_close();
        }
    }
}

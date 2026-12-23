using System;
using System.Runtime.InteropServices;
using System.Text.Json;

namespace Pulse;

/// <summary>
/// The Rust core, through its three C functions (core/crates/pulse-shell/src/ffi.rs).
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
    private readonly Action<Picture> show;
    private bool open;

    /// <param name="show">Called on the core's thread. It must not wait for the window.</param>
    public Core(Action<Picture> show)
    {
        this.show = show;
        tell = Told;
    }

    public bool Open(string culture, bool clock24, bool demo)
    {
        var options = JsonSerializer.SerializeToUtf8Bytes(new { culture, clock24, demo });
        open = pulse_open(options, (nuint)options.Length, tell);
        return open;
    }

    public void Looked() => Send(new { @do = "looked" });

    public void Refresh() => Send(new { @do = "refresh" });

    public void Enable(string id, bool on) => Send(new { @do = "enable", id, on });

    public void SetKey(string id, string value) => Send(new { @do = "key", id, value });

    public void SetAddress(string id, string value) => Send(new { @do = "address", id, value });

    public void SetSite(string id, string value) => Send(new { @do = "site", id, value });

    /// <summary>An account's card has been opened, so what this computer recorded is wanted.</summary>
    public void Card(string id) => Send(new { @do = "card", id });

    public void MoveRail(bool left, double along, string? screen) => Send(new { @do = "rail", left, along, screen });

    public void ShowRail(bool on) => Send(new { @do = "showRail", on });

    public void SetLocalUsage(bool on) => Send(new { @do = "localUsage", on });

    private static void Send(object command)
    {
        var text = JsonSerializer.SerializeToUtf8Bytes(command, command.GetType());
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
            var picture = JsonSerializer.Deserialize<Picture>(bytes, Json);
            if (picture is not null)
            {
                show(picture);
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

using System;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.InteropServices;
using System.Windows.Interop;

namespace Pulse;

/// <summary>The key combinations that Pulse answers to in any program. Windows tells it of these and of no others.</summary>
internal sealed class Shortcuts : IDisposable
{
    private const int Pressed = 0x0312;
    private const uint OnceWhileHeld = 0x4000;

    private readonly Core core;
    private readonly Action<string> act;
    /// <summary>What Windows gave to Pulse, by the number it was asked for with.</summary>
    private readonly Dictionary<int, Shortcut> held = new();
    private List<Shortcut>? told;
    private HashSet<string> refused = new();
    private HwndSource? window;
    private int last;

    /// <param name="act">Told the id of the one that was pressed.</param>
    public Shortcuts(Core core, Action<string> act)
    {
        this.core = core;
        this.act = act;
    }

    /// <param name="wanted">None while one is recorded in the settings: it would act instead of being recorded.</param>
    public void Tell(List<Shortcut>? wanted)
    {
        if (wanted is null ? told is null : told is not null && wanted.SequenceEqual(told))
        {
            return;
        }
        told = wanted;
        foreach (var gone in held.Where(one => wanted is null || !wanted.Contains(one.Value)).ToList())
        {
            UnregisterHotKey(Handle(), gone.Key);
            held.Remove(gone.Key);
        }
        if (wanted is null)
        {
            return;
        }
        var without = new HashSet<string>();
        foreach (var shortcut in wanted.Where(one => !held.ContainsValue(one)))
        {
            last++;
            // The second of two that are the same is refused as well.
            if (RegisterHotKey(Handle(), last, (uint)shortcut.Modifiers | OnceWhileHeld, (uint)shortcut.Key))
            {
                held[last] = shortcut;
            }
            else
            {
                without.Add(shortcut.Id);
            }
        }
        if (!without.SetEquals(refused))
        {
            refused = without;
            core.Shortcuts(without);
        }
    }

    /// <summary>A window that is never seen, to receive them. None until there is a shortcut.</summary>
    private IntPtr Handle()
    {
        if (window is null)
        {
            window = new HwndSource(new HwndSourceParameters("Pulse shortcuts") { ParentWindow = MessagesOnly, WindowStyle = 0 });
            window.AddHook(Receive);
        }
        return window.Handle;
    }

    private IntPtr Receive(IntPtr on, int message, IntPtr number, IntPtr keys, ref bool handled)
    {
        if (message == Pressed && held.TryGetValue((int)number, out var shortcut))
        {
            handled = true;
            act(shortcut.Id);
        }
        return IntPtr.Zero;
    }

    public void Dispose()
    {
        foreach (var number in held.Keys)
        {
            UnregisterHotKey(Handle(), number);
        }
        held.Clear();
        window?.Dispose();
        window = null;
    }

    private static readonly IntPtr MessagesOnly = new(-3);

    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool RegisterHotKey(IntPtr window, int number, uint modifiers, uint key);

    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool UnregisterHotKey(IntPtr window, int number);
}

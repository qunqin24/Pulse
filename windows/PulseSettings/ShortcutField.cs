using System;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.InteropServices;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Pulse.Settings;

/// <summary>
/// A button that shows a key combination and, once pressed, takes the next one typed; and another that
/// removes it (ShortcutField on the Mac). Escape alone leaves it as it was, Delete alone removes it.
/// </summary>
internal sealed class ShortcutField
{
    private const int Alt = 1;
    private const int Ctrl = 2;
    private const int Shift = 4;
    private const int Win = 8;

    private const int BeforeTheWindow = 2;
    private const int Backspace = 0x08;
    private const int Escape = 0x1B;
    private const int Delete = 0x2E;

    private readonly Action<string> set;
    private readonly Action<bool> recording;
    /// <summary>Held here, or it would be collected while Windows still calls it.</summary>
    private readonly KeyProcedure procedure;
    /// <summary>Keys whose press was kept from the window, so their release is as well.</summary>
    private readonly HashSet<int> taken = new();
    private Option now;
    private IntPtr hook;
    private int held;
    private bool lacksModifier;

    public StackPanel Element { get; } = new() { Orientation = Orientation.Horizontal, Spacing = 4 };

    public Button Keys { get; } = new() { MinWidth = 140 };

    public Button Remove { get; } = new() { Content = Marks.Draw("line-circle-x", 16), Padding = new Thickness(8) };

    /// <param name="set">Receives "key:modifiers", or nothing to remove it.</param>
    /// <param name="recording">Told when the shortcuts in use must not act, and when they may again.</param>
    public ShortcutField(Option option, Action<string> set, Action<bool> recording)
    {
        now = option;
        this.set = set;
        this.recording = recording;
        procedure = Typed;
        Element.Children.Add(Remove);
        Element.Children.Add(Keys);
        Keys.Click += (_, _) =>
        {
            if (hook == IntPtr.Zero)
            {
                Start();
            }
            else
            {
                Stop();
            }
        };
        Remove.Click += (_, _) => set("");
        // Nothing typed elsewhere may be taken.
        Keys.LostFocus += (_, _) => Stop();
        Keys.Unloaded += (_, _) => Stop();
    }

    public void Tell(Option told)
    {
        now = told;
        Say();
    }

    private string Text(string id) => now.Choices.First(choice => choice.Id == id).Name;

    private void Say()
    {
        var records = hook != IntPtr.Zero;
        var text = now.Value != "" ? now.Value : Text("none");
        if (records)
        {
            text = lacksModifier ? Text("modifier") : held != 0 ? Modifiers(held) : Text("press");
        }
        Keys.Content = text;
        AutomationProperties.SetName(Keys, $"{now.Name}, {Text("record")}, {text}");
        AutomationProperties.SetName(Remove, $"{Text("clear")}, {now.Name}");
        ToolTipService.SetToolTip(Remove, Text("clear"));
        // Its place is kept, so that the button beside it does not move.
        Remove.Opacity = now.Value == "" || records ? 0 : 1;
        Remove.IsEnabled = now.Value != "" && !records;
    }

    /// <summary>As the core writes them in front of the key.</summary>
    private static string Modifiers(int held) =>
        ((held & Win) != 0 ? "Win+" : "") + ((held & Ctrl) != 0 ? "Ctrl+" : "")
        + ((held & Alt) != 0 ? "Alt+" : "") + ((held & Shift) != 0 ? "Shift+" : "");

    /// <summary>
    /// Keys are taken before the window sees them, only on this thread and only now. Otherwise Alt+F4 would
    /// close the window and Space would press the button.
    /// </summary>
    private void Start()
    {
        held = 0;
        lacksModifier = false;
        taken.Clear();
        hook = SetWindowsHookEx(BeforeTheWindow, procedure, IntPtr.Zero, GetCurrentThreadId());
        if (hook != IntPtr.Zero)
        {
            recording(true);
        }
        Say();
    }

    private void Stop()
    {
        if (hook == IntPtr.Zero)
        {
            return;
        }
        UnhookWindowsHookEx(hook);
        hook = IntPtr.Zero;
        recording(false);
        Say();
    }

    private IntPtr Typed(int code, IntPtr key, IntPtr about)
    {
        // Anything but zero is a look at a message that will come again.
        if (code != 0 || hook == IntPtr.Zero)
        {
            return CallNextHookEx(IntPtr.Zero, code, key, about);
        }
        var which = (int)key;
        var modifier = which switch
        {
            0x10 or 0xA0 or 0xA1 => Shift,
            0x11 or 0xA2 or 0xA3 => Ctrl,
            0x12 or 0xA4 or 0xA5 => Alt,
            0x5B or 0x5C => Win,
            _ => 0,
        };
        // The highest of 32 bits says that the key was let go, the one below that it was down already.
        var bits = about.ToInt64();
        if ((bits & 0x8000_0000) != 0)
        {
            held &= ~modifier;
            Say();
            return taken.Remove(which) ? new IntPtr(1) : CallNextHookEx(IntPtr.Zero, code, key, about);
        }
        taken.Add(which);
        if (modifier != 0)
        {
            held |= modifier;
            lacksModifier = false;
            Say();
        }
        else if ((bits & 0x4000_0000) == 0)
        {
            Take(which);
        }
        return new IntPtr(1);
    }

    private void Take(int key)
    {
        if (held == 0 && key == Escape)
        {
            Stop();
        }
        else if (held == 0 && key is Backspace or Delete)
        {
            set("");
            Stop();
        }
        else if ((held & ~Shift) == 0)
        {
            // The next is likely the same key with a modifier.
            lacksModifier = true;
            Say();
        }
        else
        {
            // Before it is said that nothing is recorded, or the old one would be taken up for a moment.
            set($"{key}:{held}");
            Stop();
        }
    }

    private delegate IntPtr KeyProcedure(int code, IntPtr key, IntPtr about);

    [DllImport("user32.dll", SetLastError = true)]
    private static extern IntPtr SetWindowsHookEx(int kind, KeyProcedure procedure, IntPtr module, uint thread);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool UnhookWindowsHookEx(IntPtr hook);

    [DllImport("user32.dll")]
    private static extern IntPtr CallNextHookEx(IntPtr hook, int code, IntPtr key, IntPtr about);

    [DllImport("kernel32.dll")]
    private static extern uint GetCurrentThreadId();
}

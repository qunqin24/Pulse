using System;
using System.Linq;
using System.Net;
using System.Net.NetworkInformation;
using System.Threading;
using Microsoft.Win32;

namespace Pulse;

/// <summary>
/// Asks for the readings again when a way out of this PC comes back after none, and when the PC wakes, as the
/// Mac does (App/NetworkPath.swift): waking comes before Wi-Fi has joined, and the timer's next turn can be
/// half an hour off.
/// </summary>
internal sealed class Reach : IDisposable
{
    /// <summary>A connection that has just come up is given a moment to answer.</summary>
    private static readonly TimeSpan Settle = TimeSpan.FromSeconds(2);

    private readonly Action refresh;
    private readonly Timer settled;
    private readonly object guard = new();
    private bool offline = !Out();
    private bool gone;

    /// <param name="refresh">Called on any thread.</param>
    public Reach(Action refresh)
    {
        this.refresh = refresh;
        settled = new Timer(_ => Return());
        NetworkChange.NetworkAddressChanged += Changed;
        SystemEvents.PowerModeChanged += Woken;
    }

    private void Changed(object? sender, EventArgs change)
    {
        var reached = Out();
        lock (guard)
        {
            offline |= !reached;
            if (offline && !gone)
            {
                settled.Change(reached ? Settle : Timeout.InfiniteTimeSpan, Timeout.InfiniteTimeSpan);
            }
        }
    }

    private void Return()
    {
        lock (guard)
        {
            if (gone || !offline || !Out())
            {
                return;
            }
            offline = false;
        }
        refresh();
    }

    private void Woken(object sender, PowerModeChangedEventArgs change)
    {
        if (change.Mode != PowerModes.Resume)
        {
            return;
        }
        Changed(sender, change);
        lock (guard)
        {
            if (gone || offline)
            {
                // Asked for when the connection is back.
                return;
            }
        }
        refresh();
    }

    /// <summary>Whether any connection leads out. Windows calls a PC connected for the networks between its
    /// own virtual machines too, which have no gateway. Not known counts as yes, so nothing is held back.</summary>
    private static bool Out()
    {
        try
        {
            return NetworkInterface.GetAllNetworkInterfaces().Any(one =>
                one.OperationalStatus == OperationalStatus.Up
                && one.NetworkInterfaceType != NetworkInterfaceType.Loopback
                && (one.NetworkInterfaceType is NetworkInterfaceType.Ppp or NetworkInterfaceType.Wwanpp
                        or NetworkInterfaceType.Wwanpp2
                    || one.GetIPProperties().GatewayAddresses.Any(gate =>
                        !gate.Address.Equals(IPAddress.Any) && !gate.Address.Equals(IPAddress.IPv6Any))));
        }
        catch (NetworkInformationException)
        {
            return true;
        }
    }

    public void Dispose()
    {
        NetworkChange.NetworkAddressChanged -= Changed;
        SystemEvents.PowerModeChanged -= Woken;
        lock (guard)
        {
            gone = true;
            settled.Dispose();
        }
    }
}

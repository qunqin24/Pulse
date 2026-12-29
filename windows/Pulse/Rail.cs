using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Linq;
using System.Text.Json;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Markup;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Threading;
using Microsoft.Win32;
using Forms = System.Windows.Forms;

namespace Pulse;

/// <summary>
/// The rings, at an edge of the screen or free. Where everything goes is worked out by the core (Placement).
/// The window is placed in real pixels, since the screens may differ in scale.
/// </summary>
internal sealed class Rail : Window
{
    public const double RingSize = 36;
    /// <summary>Further than the sliver is seen, so that it is easy to point at.</summary>
    private const double SliverReach = 20;

    private readonly Core core;
    private readonly Card card;
    private readonly Func<Forms.ContextMenuStrip?> menu;
    private readonly Canvas surface = new();
    private readonly Berth berth = new();
    /// <summary>What lies on the berth. It is not there while only the sliver is.</summary>
    private readonly Canvas rings = new();
    /// <summary>Feels the pointer about the sliver, which is thin.</summary>
    private readonly Border sliver = new() { Visibility = Visibility.Hidden };
    private readonly ScaleTransform whole = new();
    private readonly DispatcherTimer arriving = new() { Interval = TimeSpan.FromMilliseconds(90) };
    private readonly DispatcherTimer leaving = new() { Interval = TimeSpan.FromMilliseconds(60) };
    private readonly DispatcherTimer watching = new() { Interval = TimeSpan.FromSeconds(1) };
    private readonly Dictionary<string, Dial> dials = new();
    private readonly TranslateTransform slide = new();

    private Picture? picture;
    private List<Account> shown = new();
    /// <summary>The utilities after them, by their ids.</summary>
    private List<string> tools = new();
    private readonly Dictionary<string, ToolDial> toolDials = new();
    private Dictionary<string, ToolReading> readings = new();
    /// <summary>What the core was last told about reading the utilities.</summary>
    private string reading = "";
    private bool locked;
    private bool dark;
    /// <summary>A card is named by its account's id, or by this and its utility's.</summary>
    private const string ToolKey = "tool:";
    private string drawn = "";
    private string look = "";
    private string open = "";
    /// <summary>Where it is, as the core worked it out from the four below.</summary>
    private Laid? laid;
    private string dock = "right";
    private double across = 1;
    private double down = 0.5;
    private string? screen;
    /// <summary>The screen the pointer is on, when the rings go with it.</summary>
    private string? followed;
    private double dpi = 1;
    private bool pressed;
    private bool dragging;
    private bool covered;
    /// <summary>Only the sliver is left, until it is pointed at.</summary>
    private bool tucked;
    private Native.Point pressedAt;
    /// <summary>Where on the rail it was taken hold of.</summary>
    private Spot? grip;
    private long outsideSince;
    private bool wanted;
    private IntPtr focused;
    /// <summary>It is kept out of screenshots.</summary>
    private bool unseen;
    private bool refused;

    /// <param name="menu">The tray icon's menu.</param>
    public Rail(Core core, Func<Forms.ContextMenuStrip?> menu)
    {
        this.core = core;
        this.menu = menu;
        card = new Card();
        Title = "Pulse";
        WindowStyle = WindowStyle.None;
        ResizeMode = ResizeMode.NoResize;
        AllowsTransparency = true;
        Background = Brushes.Transparent;
        ShowInTaskbar = false;
        ShowActivated = false;
        Focusable = false;
        Topmost = true;
        WindowStartupLocation = WindowStartupLocation.Manual;
        surface.RenderTransform = slide;
        surface.Children.Add(berth);
        surface.Children.Add(rings);
        // Next to nothing, but the mouse feels it.
        sliver.Background = new SolidColorBrush(Color.FromArgb(1, 0, 0, 0));
        // Everything inside is measured at the usual size.
        Content = new Grid { LayoutTransform = whole, Children = { surface, sliver } };
        Native.NeverActivate(this);

        arriving.Tick += (_, _) => OpenWhenStayed();
        leaving.Tick += (_, _) => CloseWhenLeft();
        watching.Tick += (_, _) => Watch();
        // Windows moves and resizes a window that changes to a screen of another scale.
        DpiChanged += (_, _) => Dispatcher.BeginInvoke(new Action(() => Arrange()));
        SystemEvents.DisplaySettingsChanged += ScreensChanged;
        IsVisibleChanged += (_, _) => TellRobots();
        // Nothing is read for a rail that nobody can see.
        SystemEvents.SessionSwitch += SessionChanged;
        Native.HearDisplay(this, on =>
        {
            dark = !on;
            TellTools();
        });
    }

    private void SessionChanged(object sender, SessionSwitchEventArgs change)
    {
        if (change.Reason is SessionSwitchReason.SessionLock or SessionSwitchReason.SessionUnlock)
        {
            Dispatcher.BeginInvoke(new Action(() =>
            {
                locked = change.Reason == SessionSwitchReason.SessionLock;
                TellTools();
            }));
        }
    }

    private void TellTools()
    {
        var watch = IsVisible && !tucked && !covered && !locked && !dark && tools.Count > 0;
        var opened = watch && open.StartsWith(ToolKey, StringComparison.Ordinal) ? open[ToolKey.Length..] : null;
        var say = $"{watch} {opened}";
        if (say != reading)
        {
            reading = say;
            core.WatchTools(watch, opened);
        }
    }

    /// <summary>New figures for the utilities.</summary>
    public void Hear(ToolMessage told)
    {
        readings = told.Tools.Readings.ToDictionary(one => one.Id);
        foreach (var (id, dial) in toolDials)
        {
            dial.Tell(readings.GetValueOrDefault(id));
        }
        if (open.StartsWith(ToolKey, StringComparison.Ordinal))
        {
            OpenCard(open);
        }
    }

    public void Tell(Picture told)
    {
        picture = told;
        if (!dragging)
        {
            dock = told.Rail.Dock;
            across = told.Rail.Across;
            down = told.Rail.Down;
            screen = told.Rail.Screen;
        }
        if (!told.Rail.FollowsPointer)
        {
            followed = null;
        }
        Refresh();
    }

    public void ThemeChanged()
    {
        look = "";
        Refresh();
    }

    private void ScreensChanged(object? sender, EventArgs change) => Dispatcher.BeginInvoke(new Action(Refresh));

    private void Refresh()
    {
        if (picture is not { } told)
        {
            return;
        }
        if (!told.Rail.Shown || (told.Ringed.Count == 0 && told.Tools.Count == 0))
        {
            CloseCard();
            watching.Stop();
            if (wanted)
            {
                wanted = false;
                Depart(() =>
                {
                    if (!wanted)
                    {
                        Hide();
                    }
                });
            }
            return;
        }
        var before = laid?.Dock;
        Arrange();
        // Put elsewhere from the settings, it comes in there.
        var back = !wanted || (laid?.Dock != before && !dragging);
        wanted = true;
        if (tucked && !Tucks)
        {
            Tuck(false);
        }
        else if (!tucked && MayTuck && !Holds(laid?.Place, Native.Cursor()))
        {
            Tuck(true);
        }
        if (!covered && !IsVisible)
        {
            // Before it is shown, or it would be seen in its place for a moment.
            Vanish();
            Show();
            Arrange();
            back = true;
        }
        if (IsVisible && told.Rail.HidesFromCapture != unseen)
        {
            // Asked again whenever it is drawn, for as long as Windows refuses.
            var done = Native.KeepFromCapture(this, told.Rail.HidesFromCapture);
            unseen = done ? told.Rail.HidesFromCapture : unseen;
            if (refused == done)
            {
                refused = !done;
                core.Capture(refused);
            }
        }
        else if (refused && told.Rail.HidesFromCapture == unseen)
        {
            // Switched off again before Windows allowed it.
            refused = false;
            core.Capture(false);
        }
        if (back)
        {
            Appear();
        }
        watching.Start();
        if (open != "")
        {
            OpenCard(open);
        }
    }

    /// <summary>How it leaves the screen: out of its edge.</summary>
    private static (DependencyProperty Way, double Far) Exit(Laid from) => from.Edge switch
    {
        "left" => (TranslateTransform.XProperty, -from.Width),
        "top" => (TranslateTransform.YProperty, -from.Height),
        "bottom" => (TranslateTransform.YProperty, from.Height),
        _ => (TranslateTransform.XProperty, from.Width),
    };

    /// <summary>Out of sight at once: out of the edge, or see-through where there is none. The window does not move.</summary>
    private void Vanish()
    {
        Motion.Put(slide, TranslateTransform.XProperty, 0);
        Motion.Put(slide, TranslateTransform.YProperty, 0);
        Motion.Put(surface, OpacityProperty, laid is { Docked: false } ? 0 : 1);
        if (laid is { Docked: true } now)
        {
            var (way, far) = Exit(now);
            Motion.Put(slide, way, far);
        }
    }

    private void Depart(Action done)
    {
        if (laid is { Docked: true } now)
        {
            var (way, far) = Exit(now);
            Motion.Ease(slide, way, far, 160, done);
        }
        else
        {
            Motion.Ease(surface, OpacityProperty, 0, 160, done);
        }
    }

    private void Arrive()
    {
        Motion.Spring(slide, TranslateTransform.XProperty, 0, 0.32, 0.86);
        Motion.Spring(slide, TranslateTransform.YProperty, 0, 0.32, 0.86);
        Motion.Ease(surface, OpacityProperty, 1, 160);
    }

    private void Appear()
    {
        Vanish();
        if (tucked)
        {
            // The sliver is small enough to be there at once.
            Motion.Put(slide, TranslateTransform.XProperty, 0);
            Motion.Put(slide, TranslateTransform.YProperty, 0);
            return;
        }
        Arrive();
    }

    /// <summary>It goes into the edge while the pointer is elsewhere, which takes an edge.</summary>
    private bool Tucks => picture is { Rail.Collapses: true } && laid is { Docked: true };

    private bool MayTuck => Tucks && open == "" && !pressed && !dragging && menu() is not { Visible: true };

    /// <summary>The rings are being pressed or dragged.</summary>
    public bool Held => pressed || dragging;

    /// <summary>What the core was last told about the robots here.</summary>
    private string robots = "";

    /// <summary>
    /// Frames are asked for only while the rings can be seen: not while the rail is hidden, in the
    /// edge or behind a full-screen program. With animations switched off each robot is one still picture.
    /// In high contrast none is drawn, so that the icons keep the system's colours.
    /// </summary>
    private void TellRobots()
    {
        // Seen or not is the same question for both.
        TellTools();
        var seen = IsVisible && !tucked && !covered && !SystemParameters.HighContrast;
        var ids = seen ? shown.Where(account => account.Robot).Select(account => account.Id).ToList() : new();
        var still = Motion.Still || picture is not { Rail.Moves: true } || !SystemParameters.ClientAreaAnimation;
        // Without a graphics processor every frame is painted on the ordinary one.
        var slow = RenderCapability.Tier >> 16 == 0;
        // Screen pixels a point of the rail, which a fluffy coat is drawn at.
        var scale = dpi * (picture?.Rail.Size ?? 1);
        var say = $"{string.Join(' ', ids)} {still} {slow} {scale}";
        if (say != robots)
        {
            robots = say;
            core.RobotsOnView(ids, still, slow, scale);
        }
    }

    /// <summary>
    /// Down to a sliver at the edge of the screen, or out again. The berth itself grows and shrinks
    /// (UsageDockView on the Mac): the rings come once it is open enough to hold them, and are gone
    /// before it closes.
    /// </summary>
    private void Tuck(bool away)
    {
        tucked = away;
        TellRobots();
        sliver.Visibility = away ? Visibility.Visible : Visibility.Hidden;
        // So that nothing goes on turning where nobody sees it.
        void Gone() => rings.Visibility = tucked ? Visibility.Hidden : Visibility.Visible;
        if (!IsVisible)
        {
            Motion.Put(berth, Berth.OpennessProperty, away ? 0 : 1);
            Motion.Put(rings, OpacityProperty, away ? 0 : 1);
            Gone();
        }
        else if (away)
        {
            Motion.Spring(berth, Berth.OpennessProperty, 0, 0.32, 0.86);
            Motion.Ease(rings, OpacityProperty, 0, 100, Gone);
        }
        else
        {
            Gone();
            Motion.Spring(berth, Berth.OpennessProperty, 1, 0.32, 0.86);
            Motion.Ease(rings, OpacityProperty, 1, 180, after: 120);
        }
        if (away)
        {
            arriving.Stop();
            leaving.Stop();
            return;
        }
        outsideSince = 0;
        leaving.Start();
    }

    // ---- Where it is

    private Forms.Screen Chosen() =>
        Forms.Screen.AllScreens.FirstOrDefault(found => found.DeviceName == laid?.Screen)
        ?? Forms.Screen.PrimaryScreen
        ?? Forms.Screen.AllScreens[0];

    /// <summary>Where it would go now.</summary>
    /// <param name="pointer">Where it is being carried.</param>
    private Laid? Find(Picture told, Native.Point? pointer = null) => Placement.Rail(
        told.Rail with { Dock = dock, Across = across, Down = down, Screen = followed ?? screen },
        told.Ringed.Count,
        pointer,
        grip);

    private void Arrange(Native.Point? pointer = null)
    {
        if (picture is not { } told || Find(told, pointer) is not { } found)
        {
            return;
        }
        if (pointer is not null)
        {
            (dock, across, down, screen, followed) = (found.Dock, found.Across, found.Down, found.Screen, null);
            grip = found.Grip;
        }
        laid = found;
        dpi = found.Scale / told.Rail.Size;
        shown = told.Ringed.Take(found.Count).ToList();
        tools = told.Tools.Take(found.Tools).ToList();
        Draw(told, found);
        Native.Place(this, found.Place.Pixels());
    }

    private void Watch()
    {
        if (picture is not { } told)
        {
            return;
        }
        // Windows does not say when its animations are switched off.
        TellRobots();
        if (told.Rail.FollowsPointer && open == "" && !pressed && !dragging && menu() is not { Visible: true })
        {
            var pointer = Native.Cursor();
            var over = Forms.Screen.FromPoint(new System.Drawing.Point(pointer.X, pointer.Y)).DeviceName;
            if (over != Chosen().DeviceName)
            {
                followed = over;
                Arrange();
                Appear();
            }
        }
        var on = Chosen();
        var now = told.Rail.HidesInFullScreen && Native.IsFullScreen(on.Bounds);
        if (now != covered)
        {
            covered = now;
            if (covered)
            {
                CloseCard();
                Hide();
            }
            else
            {
                Refresh();
            }
        }
        else if (!dragging && laid is { } held && Find(told) is { } found
            && (found.Place != held.Place || found.Area != held.Area || found.Scale != held.Scale))
        {
            // The taskbar moved, or the scale changed, which Windows does not always tell such a window
            // (dotnet/wpf#10422).
            CloseCard();
            Refresh();
        }
        // Not over a taskbar that hides itself, while it is out.
        else if (IsVisible && open == "" && !dragging && menu() is not { Visible: true } && !Native.HiddenBar(on.Bounds).Out)
        {
            Native.Raise(this);
        }
    }

    // ---- Drawing

    private void Draw(Picture told, Laid now)
    {
        var theme = Theme.Of(!told.Rail.Light);
        // The rings are kept as long as they are the same accounts, so that a new reading can move them.
        var colours = $"{told.Rail.Light} {SystemParameters.HighContrast}";
        var wanted = $"{colours} {Form(now)} {told.Rail.Size} {told.Language} {told.Font} {dpi < 1.5} "
            + string.Join(' ', shown.Select(account => $"{account.Id}/{account.Icon}").Concat(tools));
        if (wanted != drawn || colours != look)
        {
            if (colours != look)
            {
                dials.Clear();
                toolDials.Clear();
                look = colours;
            }
            drawn = wanted;
            whole.ScaleX = whole.ScaleY = told.Rail.Size;
            Parts.Write(this, told, dpi);
            rings.Children.Clear();
            berth.Tell(now, theme);
            sliver.Width = now.Lies ? Berth.SliverLength : SliverReach;
            sliver.Height = now.Lies ? SliverReach : Berth.SliverLength;
            sliver.HorizontalAlignment = now.Edge switch
            {
                "left" => HorizontalAlignment.Left,
                "right" => HorizontalAlignment.Right,
                _ => HorizontalAlignment.Center,
            };
            sliver.VerticalAlignment = now.Edge switch
            {
                "top" => VerticalAlignment.Top,
                "bottom" => VerticalAlignment.Bottom,
                _ => VerticalAlignment.Center,
            };
            foreach (var gone in dials.Keys.Except(shown.Select(account => account.Id)).ToList())
            {
                dials.Remove(gone);
            }
            for (var index = 0; index < shown.Count; index++)
            {
                var account = shown[index];
                if (!dials.TryGetValue(account.Id, out var dial))
                {
                    dials[account.Id] = dial = new Dial(account, theme);
                }
                Canvas.SetLeft(dial, now.Rings[index].X - RingSize / 2);
                Canvas.SetTop(dial, now.Rings[index].Y - RingSize / 2);
                rings.Children.Add(dial);
                if (index < now.Figures.Count)
                {
                    var figure = now.Figures[index];
                    dial.Write(figure.Height, told.Rail.Size);
                    dial.Label.Width = figure.Width;
                    dial.Label.Height = figure.Height;
                    dial.Label.HorizontalAlignment = now.Beside ? HorizontalAlignment.Left : HorizontalAlignment.Center;
                    Canvas.SetLeft(dial.Label, figure.X);
                    Canvas.SetTop(dial.Label, figure.Y);
                    rings.Children.Add(dial.Label);
                }
            }
            foreach (var gone in toolDials.Keys.Except(tools).ToList())
            {
                toolDials.Remove(gone);
            }
            for (var index = 0; index < tools.Count; index++)
            {
                if (!toolDials.TryGetValue(tools[index], out var dial))
                {
                    toolDials[tools[index]] = dial = new ToolDial(tools[index], theme);
                }
                var said = readings.GetValueOrDefault(tools[index]);
                dial.Place(rings, now, shown.Count + index, told.Rail.Size, said is null ? "" : $"{said.Card.Title} {said.Spoken}");
                dial.Tell(said);
            }
            if (now.Divider is { } middle)
            {
                var line = new System.Windows.Shapes.Rectangle
                {
                    Width = now.Lies ? 1.5 : 24,
                    Height = now.Lies ? 24 : 1.5,
                    Fill = theme.Primary,
                    Opacity = 0.3,
                    RadiusX = 0.75,
                    RadiusY = 0.75,
                    IsHitTestVisible = false,
                };
                Canvas.SetLeft(line, middle.X - line.Width / 2);
                Canvas.SetTop(line, middle.Y - line.Height / 2);
                rings.Children.Add(line);
            }
        }
        berth.Warn(told.Rail.Alert is { } tone ? theme.Tone(tone) : null);
        foreach (var account in shown)
        {
            dials[account.Id].Tell(account, told.Rail.Moves);
        }
        TellRobots();
        AutomationProperties.SetName(this, string.Join(", ", shown.Select(account => $"{account.Name} {account.Figure}")));
    }

    /// <summary>What the drawing depends on, without where it is.</summary>
    private static string Form(Laid now)
    {
        var nowhere = new Area(0, 0, 0, 0);
        return JsonSerializer.Serialize(
            now with { Screen = "", Across = 0, Down = 0, Place = nowhere, Area = nowhere, Grip = null });
    }

    // ---- The pointer

    private int Under(double along)
    {
        for (var index = 0; index < shown.Count + tools.Count && laid is { } now; index++)
        {
            if (Math.Abs(along - now.Middles[index]) <= now.Step / 2)
            {
                return index;
            }
        }
        return -1;
    }

    private double Along(Point point) => laid is { Lies: true } ? point.X : point.Y;

    protected override void OnMouseMove(MouseEventArgs move)
    {
        base.OnMouseMove(move);
        if (tucked)
        {
            Tuck(false);
        }
        var pointer = Native.Cursor();
        if (pressed)
        {
            var far = 5 * dpi;
            if (!dragging && (Math.Abs(pointer.X - pressedAt.X) > far || Math.Abs(pointer.Y - pressedAt.Y) > far))
            {
                dragging = true;
                CloseCard();
            }
            if (dragging)
            {
                // It goes to whichever edge it is brought near to, of the screen the pointer is on.
                Arrange(pointer);
            }
            return;
        }
        if (open != "")
        {
            OpenAt(Along(move.GetPosition(surface)));
        }
        else if (!arriving.IsEnabled)
        {
            // Passing over the rings on the way to something else opens nothing.
            arriving.Start();
        }
    }

    private void OpenWhenStayed()
    {
        arriving.Stop();
        var pointer = Native.Cursor();
        if (wanted && IsVisible && !pressed && !tucked && Holds(laid?.Place, pointer) && menu() is not { Visible: true })
        {
            OpenAt(Along(On(pointer)));
        }
    }

    /// <summary>A place on the screen as one on the rail.</summary>
    private Point On(Native.Point pointer) => laid is { } now
        ? new Point((pointer.X - now.Place.X) / now.Scale, (pointer.Y - now.Place.Y) / now.Scale)
        : default;

    private void OpenAt(double along)
    {
        var index = Under(along);
        if (index >= shown.Count)
        {
            var tool = ToolKey + tools[index - shown.Count];
            if (tool != open)
            {
                OpenCard(tool);
            }
        }
        else if (index >= 0 && shown[index].Id != open)
        {
            core.Card(shown[index].Whole);
            OpenCard(shown[index].Id);
        }
    }

    protected override void OnMouseLeftButtonDown(MouseButtonEventArgs press)
    {
        base.OnMouseLeftButtonDown(press);
        pressedAt = Native.Cursor();
        var held = On(pressedAt);
        grip = new Spot(held.X, held.Y);
        pressed = CaptureMouse();
    }

    protected override void OnMouseLeftButtonUp(MouseButtonEventArgs release)
    {
        base.OnMouseLeftButtonUp(release);
        var clicked = pressed && !dragging;
        // Ends the drag, below, when there was one.
        ReleaseMouseCapture();
        var at = release.GetPosition(surface);
        var index = Under(Along(at));
        // A click on a utility does nothing.
        if (clicked && index >= 0 && index < shown.Count && laid is { } now
            && Math.Abs(at.X - now.Rings[index].X) <= now.Click.X
            && Math.Abs(at.Y - now.Rings[index].Y) <= now.Click.Y)
        {
            core.Refresh(shown[index].Whole);
        }
    }

    protected override void OnLostMouseCapture(MouseEventArgs lost)
    {
        base.OnLostMouseCapture(lost);
        pressed = false;
        if (dragging)
        {
            dragging = false;
            core.MoveRail(dock, across, down, screen);
        }
    }

    protected override void OnMouseRightButtonUp(MouseButtonEventArgs release)
    {
        base.OnMouseRightButtonUp(release);
        CloseCard();
        // A menu closes on a click elsewhere only when its program is in front.
        focused = Native.BringForward(this);
        menu()?.Show(Forms.Cursor.Position);
    }

    /// <summary>The menu took the focus from the user's work. Not for a command that opens a window.</summary>
    public void GiveBackFocus()
    {
        Native.GiveBack(this, focused);
        focused = IntPtr.Zero;
    }

    // ---- The card

    private void OpenCard(string id)
    {
        var tool = id.StartsWith(ToolKey, StringComparison.Ordinal) ? id[ToolKey.Length..] : null;
        var index = tool is null ? shown.FindIndex(account => account.Id == id) : tools.IndexOf(tool);
        if (tool is not null && index >= 0)
        {
            index += shown.Count;
        }
        if (index < 0 || picture is not { } told || laid is not { } now || covered)
        {
            CloseCard();
            return;
        }
        if (open != id)
        {
            outsideSince = 0;
        }
        open = id;
        foreach (var (account, dial) in dials)
        {
            dial.Light(account == id);
        }
        foreach (var (name, dial) in toolDials)
        {
            dial.Light(name == tool);
        }
        var ring = now.Lies
            ? now.Place.X + (int)Math.Round(now.Rings[index].X * now.Scale)
            : now.Place.Y + (int)Math.Round(now.Rings[index].Y * now.Scale);
        TellTools();
        if (tool is null)
        {
            card.Show(told, shown[index], now, ring);
        }
        else if (readings.TryGetValue(tool, out var figures))
        {
            card.Show(told, figures, now, ring);
        }
        else
        {
            // Its figures are on their way, and bring the card with them.
            card.Leave();
        }
        leaving.Start();
    }

    private void CloseCard()
    {
        open = "";
        TellTools();
        arriving.Stop();
        // It also sees when the rings can go back into the edge.
        if (tucked || !Tucks)
        {
            leaving.Stop();
        }
        card.Leave();
        foreach (var dial in dials.Values)
        {
            dial.Light(false);
        }
        foreach (var dial in toolDials.Values)
        {
            dial.Light(false);
        }
    }

    /// <summary>
    /// Where the pointer is decides, not an event saying that it left: one can be missed, and there
    /// is a gap to cross between the rings and the card.
    /// </summary>
    private void CloseWhenLeft()
    {
        var pointer = Native.Cursor();
        if (Holds(laid?.Place, pointer) || (open != "" && Holds(card.Reach, pointer)) || pressed || menu() is { Visible: true })
        {
            outsideSince = 0;
        }
        else if (outsideSince == 0)
        {
            outsideSince = Environment.TickCount64;
        }
        else if (Environment.TickCount64 - outsideSince > 250)
        {
            CloseCard();
            if (MayTuck)
            {
                Tuck(true);
            }
        }
    }

    private static bool Holds(Area? within, Native.Point point) => within?.Holds(point.X, point.Y) ?? false;

    protected override void OnClosing(CancelEventArgs closing)
    {
        // Alt+F4 must not take the rings away until the next start.
        closing.Cancel = !Application.Current.Dispatcher.HasShutdownStarted;
        base.OnClosing(closing);
    }

    public void Stop()
    {
        SystemEvents.DisplaySettingsChanged -= ScreensChanged;
        SystemEvents.SessionSwitch -= SessionChanged;
        watching.Stop();
        CloseCard();
        leaving.Stop();
        Hide();
    }

    // ---- Pictures, for checking the design

    /// <param name="told">With the place it is to have.</param>
    /// <param name="account">Whose card is open. None for the sliver of a rail that is in the edge.</param>
    /// <param name="name">What the picture is of.</param>
    public void Pose(Picture told, string? account, string folder, string name)
    {
        picture = told;
        (dock, across, down, screen, followed) = (told.Rail.Dock, told.Rail.Across, told.Rail.Down, null, null);
        covered = false;
        wanted = true;
        Motion.Still = true;
        Arrange();
        Show();
        // Placed before it is shown it may have the scale of another screen.
        Arrange();
        Tuck(false);
        Vanish();
        Arrive();
        if (account is null)
        {
            CloseCard();
            Tuck(true);
        }
        else
        {
            OpenCard(account);
        }
        leaving.Stop();
        UpdateLayout();
        Dispatcher.Invoke(() => { }, DispatcherPriority.ApplicationIdle);
        Parts.Save(this, System.IO.Path.Combine(folder, $"rail-{name}.png"));
        // On its way out, which must look like one thing growing.
        foreach (var part in account is null ? new[] { 25, 50, 75 } : Array.Empty<int>())
        {
            Motion.Put(berth, Berth.OpennessProperty, part / 100.0);
            UpdateLayout();
            Dispatcher.Invoke(() => { }, DispatcherPriority.ApplicationIdle);
            Parts.Save(this, System.IO.Path.Combine(folder, $"rail-{name}-{part}.png"));
        }
        // A utility's card waits for its figures.
        if (account is not null && card.IsVisible)
        {
            Parts.Save(card, System.IO.Path.Combine(folder, $"card-{account.Replace('#', '-').Replace(':', '-')}-{name}.png"), card.Shown);
        }
    }
}

/// <summary>One ring: how full the fullest limit is, round the provider's icon (UsageRingView.swift).</summary>
internal sealed class Dial : Grid
{
    private const long LeastBusy = 650;

    private readonly Theme theme;
    private readonly Arc arc;
    private readonly Sweep sweep;
    private readonly WorkingMark working;
    private readonly Mark mark;
    private readonly RobotView robot;
    private bool wearsRobot;
    private bool busy;
    private bool twoRings;
    private readonly TextBlock figure;
    private readonly DispatcherTimer settling = new();
    private bool told;
    private bool refreshing;
    private long since;
    private double fraction;

    /// <summary>The percentage under the ring.</summary>
    public Viewbox Label { get; }

    public Dial(Account account, Theme theme)
    {
        this.theme = theme;
        Width = Height = Rail.RingSize;
        IsHitTestVisible = false;
        arc = new Arc(theme);
        sweep = new Sweep { Opacity = 0 };
        working = new WorkingMark(theme.Primary);
        mark = new Mark(account.Icon, 20, theme.Primary)
        {
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
        };
        Children.Add(arc);
        Children.Add(sweep);
        Children.Add(working);
        Children.Add(mark);
        robot = new RobotView(account.Id, Dress);
        Children.Add(robot);
        figure = new TextBlock
        {
            FontWeight = FontWeights.SemiBold,
            Foreground = theme.Primary,
            LineStackingStrategy = LineStackingStrategy.BlockLineHeight,
        };
        // Money can be longer than a percentage.
        Label = new Viewbox
        {
            Child = figure,
            StretchDirection = StretchDirection.DownOnly,
            IsHitTestVisible = false,
        };
        settling.Tick += (_, _) =>
        {
            settling.Stop();
            Busy(false);
        };
    }

    /// <summary>The percentage as large as there is room for: a line no taller, or it would be shrunk and blur.</summary>
    /// <param name="room">For the line, at the usual size.</param>
    public void Write(double room, double size)
    {
        Parts.Letters(figure, 13, size);
        figure.LineHeight = room * size;
    }

    /// <param name="moves">Whether it may show that the account is being read, or its tool working.</param>
    public void Tell(Account account, bool moves)
    {
        // Which accounts have no reading can be seen without opening a card.
        mark.Opacity = account.Message is null ? 1 : 0.35;
        var tone = Theme.RingColor(account.Ring, theme.Dark);
        arc.Colour(tone);
        sweep.Colour(tone);
        var now = Math.Clamp(account.Ring?.Fraction ?? 0, 0, 1);
        if (now != fraction)
        {
            fraction = now;
            Motion.Spring(arc, Arc.FractionProperty, now, 0.5, 0.85);
        }
        // The icon gives up two points a side to a ring inside this one.
        mark.Width = mark.Height = account.Second is null ? 20 : 16;
        arc.Tell(account.Second is { } second ? (second.Fraction, Theme.RingColor(second, theme.Dark)) : null, account.Clock);

        (wearsRobot, busy, twoRings) = (account.Robot, account.Working && moves, account.Second is not null);
        if (account.Robot)
        {
            Robots.Show(account.Id, robot);
        }
        else
        {
            Robots.Forget(account.Id);
        }
        // Dimmed with no reading, like the icon; inside a second ring there is less room.
        robot.Opacity = mark.Opacity;
        robot.Room = twoRings ? 18 : 28;
        Dress();

        var changed = figure.Text != account.Figure;
        figure.Text = account.Figure;
        if (account.Refreshing && moves)
        {
            settling.Stop();
            if (!refreshing)
            {
                since = Environment.TickCount64;
                Busy(true);
            }
        }
        else if (refreshing)
        {
            // Some are read within a frame, and the click must still be seen to have done something.
            var rest = LeastBusy - (Environment.TickCount64 - since);
            if (rest <= 0 || Motion.Still)
            {
                settling.Stop();
                Busy(false);
            }
            else if (!settling.IsEnabled)
            {
                settling.Interval = TimeSpan.FromMilliseconds(rest);
                settling.Start();
            }
        }
        else if (changed && told && !refreshing)
        {
            Motion.Put(figure, OpacityProperty, 0.2);
            Motion.Ease(figure, OpacityProperty, 1, 250);
        }
        told = true;
    }

    /// <summary>
    /// The robot in place of the icon once there is a frame of it: until then, and when it can't be
    /// drawn at all, the icon. A robot shows the tool working itself, so the mark for that is not
    /// drawn over it.
    /// </summary>
    private void Dress()
    {
        var drawn = wearsRobot && robot.Ready && !SystemParameters.HighContrast;
        robot.Visibility = drawn ? Visibility.Visible : Visibility.Hidden;
        mark.Visibility = drawn ? Visibility.Hidden : Visibility.Visible;
        working.Tell(busy && !drawn, twoRings);
    }

    private void Busy(bool on)
    {
        refreshing = on;
        // Quieter while it is read, but where it was: turning it would take the reading away.
        Motion.Ease(arc, Arc.StrengthProperty, on ? 0.3 : 1, 200);
        Motion.Ease(figure, OpacityProperty, on ? 0.4 : 1, 200);
        sweep.Turn(on);
    }

    /// <summary>The ring that the card belongs to glows.</summary>
    public void Light(bool on) => Motion.Ease(arc, Arc.GlowProperty, on ? 1 : 0, 150);

    private static DependencyProperty Drawn(string name, double value) => DependencyProperty.Register(
        name, typeof(double), typeof(Arc), new FrameworkPropertyMetadata(value, FrameworkPropertyMetadataOptions.AffectsRender));

    /// <summary>Part of a circle, clockwise from twelve o'clock.</summary>
    internal static Geometry Part(Point centre, double radius, double fraction)
    {
        if (fraction >= 0.999)
        {
            return new EllipseGeometry(centre, radius, radius);
        }
        var angle = 2 * Math.PI * fraction;
        var shape = new StreamGeometry();
        using (var path = shape.Open())
        {
            path.BeginFigure(new Point(centre.X, centre.Y - radius), false, false);
            path.ArcTo(
                new Point(centre.X + radius * Math.Sin(angle), centre.Y - radius * Math.Cos(angle)),
                new Size(radius, radius), 0, angle > Math.PI, SweepDirection.Clockwise, true, false);
        }
        shape.Freeze();
        return shape;
    }

    internal static Pen Round(Brush brush, double thick) =>
        new(brush, thick) { StartLineCap = PenLineCap.Round, EndLineCap = PenLineCap.Round };

    /// <summary>
    /// The ring, the one inside it for the next limit and the thin one outside it for the time. The last two
    /// are drawn here as well, since anything larger would make the element larger and move the ring.
    /// </summary>
    private sealed class Arc : FrameworkElement
    {
        public const double Line = 4;
        /// <summary>To the middle of the line, as on the Mac.</summary>
        public const double Radius = Rail.RingSize / 2;
        private const double SecondRadius = Radius - Line - 1;
        private const double ClockLine = 2;
        private const double ClockRadius = Radius + Line / 2 + 3 + ClockLine / 2;

        public static readonly DependencyProperty FractionProperty = Drawn("Fraction", 0);
        public static readonly DependencyProperty StrengthProperty = Drawn("Strength", 1);
        public static readonly DependencyProperty GlowProperty = Drawn("Glow", 0);
        private static readonly DependencyProperty SecondProperty = Drawn("Second", 0);
        private static readonly DependencyProperty ClockProperty = Drawn("Clock", 0);

        private readonly Theme theme;
        private SolidColorBrush brush = Brushes.Transparent;
        private SolidColorBrush? inner;
        private double second;
        private double? clock;

        public Arc(Theme theme) => this.theme = theme;

        public void Tell((double Fraction, Color Colour)? within, double? time)
        {
            if (within?.Colour != inner?.Color)
            {
                inner = within is { } drawn ? new SolidColorBrush(drawn.Colour) : null;
                inner?.Freeze();
                InvalidateVisual();
            }
            var now = within?.Fraction ?? 0;
            if (now != second)
            {
                second = now;
                Motion.Ease(this, SecondProperty, now, 350);
            }
            if (time != clock)
            {
                clock = time;
                InvalidateVisual();
                Motion.Ease(this, ClockProperty, time ?? 0, 350);
            }
        }

        public void Colour(Color colour)
        {
            if (brush.Color != colour)
            {
                brush = new SolidColorBrush(colour);
                brush.Freeze();
                InvalidateVisual();
            }
        }

        protected override void OnRender(DrawingContext drawing)
        {
            var centre = new Point(Rail.RingSize / 2, Rail.RingSize / 2);
            const double radius = Radius;
            drawing.DrawEllipse(null, new Pen(theme.Track, Line), centre, radius, radius);
            if (inner is not null)
            {
                drawing.DrawEllipse(null, new Pen(theme.Track, Line), centre, SecondRadius, SecondRadius);
                var share = Math.Clamp((double)GetValue(SecondProperty), 0, 1);
                if (share >= 0.001)
                {
                    drawing.DrawGeometry(null, Round(inner, Line), Part(centre, SecondRadius, share));
                }
            }
            if (clock is not null)
            {
                drawing.PushOpacity(0.16);
                drawing.DrawEllipse(null, new Pen(theme.Primary, ClockLine), centre, ClockRadius, ClockRadius);
                drawing.Pop();
                var passed = Math.Clamp((double)GetValue(ClockProperty), 0, 1);
                if (passed >= 0.001)
                {
                    drawing.PushOpacity(0.7);
                    drawing.DrawGeometry(null, Round(theme.Primary, ClockLine), Part(centre, ClockRadius, passed));
                    drawing.Pop();
                }
            }
            // A spring goes a little past the end.
            var fraction = Math.Clamp((double)GetValue(FractionProperty), 0, 1);
            if (fraction < 0.001)
            {
                return;
            }
            var shape = Part(centre, radius, fraction);
            drawing.PushOpacity((double)GetValue(StrengthProperty));
            var glow = (double)GetValue(GlowProperty);
            if (glow > 0)
            {
                // Two wider, fainter lines cost much less than a blur that is made again at every frame.
                drawing.PushOpacity(0.16 * glow);
                drawing.DrawGeometry(null, Round(brush, Line + 7), shape);
                drawing.DrawGeometry(null, Round(brush, Line + 3.5), shape);
                drawing.Pop();
            }
            drawing.DrawGeometry(null, Round(brush, Line), shape);
            drawing.Pop();
        }
    }

    /// <summary>A short piece that goes round while the account is read.</summary>
    private sealed class Sweep : FrameworkElement
    {
        private const double Length = 0.16;
        private static readonly TimeSpan Round = TimeSpan.FromSeconds(0.85);
        private readonly RotateTransform turn = new(0, Rail.RingSize / 2, Rail.RingSize / 2);
        private SolidColorBrush brush = Brushes.Transparent;
        private bool on;

        public Sweep()
        {
            RenderTransform = turn;
            // Behind a full-screen program, or with the rings switched off, nobody sees it turn.
            IsVisibleChanged += (_, _) => Go();
        }

        public void Colour(Color colour)
        {
            if (brush.Color != colour)
            {
                brush = new SolidColorBrush(colour);
                brush.Freeze();
                InvalidateVisual();
            }
        }

        public void Turn(bool wanted)
        {
            on = wanted;
            if (on)
            {
                Go();
            }
            Motion.Ease(this, OpacityProperty, on ? 1 : 0, 200, () =>
            {
                if (!on)
                {
                    Go();
                }
            });
        }

        private void Go()
        {
            if (!on || !IsVisible || Motion.Still)
            {
                turn.BeginAnimation(RotateTransform.AngleProperty, null);
                return;
            }
            // Also with animations switched off: it says that something is being done. Thirty frames
            // a second, since a transparent window is drawn whole each time.
            var round = new DoubleAnimation(0, 360, Round) { RepeatBehavior = RepeatBehavior.Forever };
            Timeline.SetDesiredFrameRate(round, 30);
            turn.BeginAnimation(RotateTransform.AngleProperty, round);
        }

        protected override void OnRender(DrawingContext drawing)
        {
            var centre = new Point(Rail.RingSize / 2, Rail.RingSize / 2);
            var pen = Dial.Round(brush, Arc.Line);
            drawing.DrawGeometry(null, pen, Part(centre, Arc.Radius, Length));
        }
    }
}

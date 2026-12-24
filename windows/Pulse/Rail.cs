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
using System.Windows.Shapes;
using System.Windows.Threading;
using Microsoft.Win32;
using Forms = System.Windows.Forms;

namespace Pulse;

/// <summary>
/// The rings at the edge of the screen. The sizes are the Mac's (DockLayout in
/// Sources/Pulse/Panel/UsageDockView.swift). Everything here is placed in real pixels, since the
/// screens may differ in scale.
/// </summary>
internal sealed class Rail : Window
{
    public const double Thick = 64;
    public const double RingSize = 36;
    private const double LabelHeight = 16;
    private const double Spacing = 30;
    private const double LeastSpacing = 8;
    private const double SliverThick = 6;
    private const double SliverLength = 96;
    /// <summary>Further than the sliver is seen, so that it is easy to point at.</summary>
    private const double SliverReach = 20;

    /// <summary>The measurements that the settings change.</summary>
    /// <param name="Item">The height of a ring and its figure.</param>
    /// <param name="Ring">Where in it the ring begins.</param>
    /// <param name="Label">Where in it the figure begins.</param>
    /// <param name="End">From the end of the rail to the first item.</param>
    private sealed record Sizes(double Item, double Ring, double Label, double End, double Corner, double Flare, double Reach)
    {
        public static Sizes Of(RailPlace rail)
        {
            // The arc for the time until the reset stands out by five.
            var gap = 6 + (rail.Clock ? 5 : 0);
            var above = rail.Figures && rail.LabelAbove;
            // Half the rail, so that each end is a half circle, or softened corners.
            var (corner, flare, reach) = rail.Round ? (Thick / 2, Thick / 2, Thick / 2) : (26.0, 24.0, 38.0);
            return new Sizes(
                RingSize + (rail.Figures ? gap + LabelHeight : 0),
                above ? LabelHeight + gap : 0,
                (above ? 0 : RingSize + gap) - 1,
                rail.Round ? flare + corner - RingSize / 2 + 8 : 46,
                corner,
                flare,
                reach);
        }
    }

    private readonly Core core;
    private readonly Card card;
    private readonly Func<Forms.ContextMenuStrip?> menu;
    private readonly Canvas surface = new();
    private readonly Border sliver = new() { Width = SliverReach, Height = SliverLength, Visibility = Visibility.Hidden };
    private readonly ScaleTransform whole = new();
    private readonly DispatcherTimer arriving = new() { Interval = TimeSpan.FromMilliseconds(90) };
    private readonly DispatcherTimer leaving = new() { Interval = TimeSpan.FromMilliseconds(60) };
    private readonly DispatcherTimer watching = new() { Interval = TimeSpan.FromSeconds(1) };
    private readonly Dictionary<string, Dial> dials = new();
    private readonly TranslateTransform slide = new();

    private Picture? picture;
    private List<Account> shown = new();
    private string drawn = "";
    private string look = "";
    private Sizes sizes = new(0, 0, 0, 0, 0, 0, 0);
    private string open = "";
    private double spacing = Spacing;
    private bool left;
    private double along = 0.5;
    private string? screen;
    /// <summary>The screen the pointer is on, when the rings go with it.</summary>
    private string? followed;
    private double dpi = 1;
    /// <summary>Pixels to a unit of the rings, whose size the user can choose.</summary>
    private double scale = 1;
    private System.Drawing.Rectangle area;
    private Int32Rect place;
    private bool pressed;
    private bool dragging;
    private bool covered;
    /// <summary>Only the sliver is left, until it is pointed at.</summary>
    private bool tucked;
    private Native.Point pressedAt;
    private int grip;
    private long outsideSince;
    private bool wanted;
    private IntPtr focused;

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
        // Next to nothing, but the mouse feels it.
        sliver.Background = new SolidColorBrush(Color.FromArgb(1, 0, 0, 0));
        // Everything inside is measured at the usual size.
        Content = new Grid { LayoutTransform = whole, Children = { surface, sliver } };
        Native.NeverActivate(this);

        arriving.Tick += (_, _) => OpenWhenStayed();
        leaving.Tick += (_, _) => CloseWhenLeft();
        watching.Tick += (_, _) => Watch();
        // Windows moves and resizes a window that changes to a screen of another scale.
        DpiChanged += (_, _) => Dispatcher.BeginInvoke(new Action(Arrange));
        SystemEvents.DisplaySettingsChanged += ScreensChanged;
    }

    public void Tell(Picture told)
    {
        picture = told;
        if (!dragging)
        {
            left = told.Rail.Left;
            along = told.Rail.Along;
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
        if (!told.Rail.Shown || told.Accounts.Count == 0)
        {
            CloseCard();
            watching.Stop();
            if (wanted)
            {
                wanted = false;
                Motion.Ease(slide, TranslateTransform.XProperty, Outside, 160, () =>
                {
                    if (!wanted)
                    {
                        Hide();
                    }
                });
            }
            return;
        }
        Arrange();
        var back = !wanted;
        wanted = true;
        if (tucked && !told.Rail.Collapses)
        {
            Tuck(false);
        }
        else if (!tucked && MayTuck && !Holds(place, Native.Cursor()))
        {
            Tuck(true);
        }
        if (!covered && !IsVisible)
        {
            // Before it is shown, or it would be seen in its place for a moment.
            Motion.Put(slide, TranslateTransform.XProperty, Outside);
            Show();
            Arrange();
            back = true;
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

    private double Outside => left ? -Thick : Thick;

    /// <summary>Out of the edge of the screen. The window itself does not move.</summary>
    private void Appear()
    {
        Motion.Put(slide, TranslateTransform.XProperty, Outside);
        if (!tucked)
        {
            Motion.Spring(slide, TranslateTransform.XProperty, 0, 0.32, 0.86);
        }
    }

    private bool MayTuck =>
        picture is { Rail.Collapses: true } && open == "" && !pressed && !dragging && menu() is not { Visible: true };

    /// <summary>Into the edge of the screen but for a sliver, or out again.</summary>
    private void Tuck(bool away)
    {
        tucked = away;
        sliver.Visibility = away ? Visibility.Visible : Visibility.Hidden;
        if (away)
        {
            arriving.Stop();
            leaving.Stop();
            Motion.Ease(slide, TranslateTransform.XProperty, Outside, 160, () =>
            {
                // So that nothing goes on turning where nobody sees it.
                surface.Visibility = tucked ? Visibility.Hidden : Visibility.Visible;
            });
            return;
        }
        surface.Visibility = Visibility.Visible;
        Motion.Spring(slide, TranslateTransform.XProperty, 0, 0.32, 0.86);
        outsideSince = 0;
        leaving.Start();
    }

    // ---- Where it is

    private Forms.Screen Chosen() =>
        Forms.Screen.AllScreens.FirstOrDefault(found => found.DeviceName == (followed ?? screen))
        ?? Forms.Screen.PrimaryScreen
        ?? Forms.Screen.AllScreens[0];

    private void Arrange()
    {
        if (picture is not { } told)
        {
            return;
        }
        area = Chosen().WorkingArea;
        dpi = ScaleOf(area);
        scale = dpi * told.Rail.Size;
        sizes = Sizes.Of(told.Rail);
        var room = area.Height / scale;
        // Closer together before any is left out.
        var most = Math.Max(1, (int)((room - 2 * sizes.End + LeastSpacing) / (sizes.Item + LeastSpacing)));
        shown = told.Accounts.Take(most).ToList();
        var gaps = Math.Max(1, shown.Count - 1);
        spacing = Math.Clamp(
            (room - 2 * sizes.End - shown.Count * sizes.Item) / gaps, LeastSpacing, Spacing * told.Rail.Spacing);
        var length = 2 * sizes.End + shown.Count * sizes.Item + (shown.Count - 1) * spacing;

        var width = (int)Math.Round(Thick * scale);
        var height = (int)Math.Round(length * scale);
        var top = area.Top + (int)Math.Round(along * area.Height) - height / 2;
        place = new Int32Rect(
            left ? area.Left : area.Right - width,
            Math.Clamp(top, area.Top, Math.Max(area.Top, area.Bottom - height)),
            width,
            height);
        Draw(told, length);
        Native.Place(this, place);
    }

    private static double ScaleOf(System.Drawing.Rectangle area) =>
        Native.Scale(area.Left + area.Width / 2, area.Top + area.Height / 2);

    private double Item(int index) => sizes.End + index * (sizes.Item + spacing);

    private double RingCentre(int index) => Item(index) + sizes.Ring + RingSize / 2;

    private void Watch()
    {
        if (picture is not { } told)
        {
            return;
        }
        if (told.Rail.FollowsPointer && open == "" && !pressed && !dragging && menu() is not { Visible: true })
        {
            var pointer = Native.Cursor();
            var over = Forms.Screen.FromPoint(new System.Drawing.Point(pointer.X, pointer.Y)).DeviceName;
            if (over != Chosen().DeviceName)
            {
                followed = over;
                Motion.Put(slide, TranslateTransform.XProperty, Outside);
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
        else if (!dragging && (on.WorkingArea != area || ScaleOf(on.WorkingArea) != dpi))
        {
            // Windows does not always tell such a window that the scale has changed (dotnet/wpf#10422).
            CloseCard();
            Refresh();
        }
        else if (IsVisible && open == "" && !dragging && menu() is not { Visible: true })
        {
            Native.Raise(this);
        }
    }

    // ---- Drawing

    private void Draw(Picture told, double length)
    {
        var theme = Theme.Of(!told.Rail.Light);
        // The rings are kept as long as they are the same accounts, so that a new reading can move them.
        var colours = $"{told.Rail.Light} {SystemParameters.HighContrast}";
        var wanted = $"{colours} {left} {length} {spacing} {sizes} {told.Rail.Figures} {told.Rail.Size} {told.Language} {told.Font} "
            + string.Join(' ', shown.Select(account => $"{account.Id}/{account.Icon}"));
        if (wanted != drawn || colours != look)
        {
            if (colours != look)
            {
                dials.Clear();
                look = colours;
            }
            drawn = wanted;
            whole.ScaleX = whole.ScaleY = told.Rail.Size;
            Parts.Write(this, told);
            surface.Children.Clear();
            var berth = Berth(length, left, sizes);
            var rim = Card.Rim(theme);
            surface.Children.Add(new Path
            {
                Data = berth,
                Clip = berth,
                Fill = Card.Fill(theme),
                Stroke = rim?.Brush,
                StrokeThickness = rim?.Thickness ?? 0,
            });
            sliver.HorizontalAlignment = left ? HorizontalAlignment.Left : HorizontalAlignment.Right;
            sliver.Child = new Border
            {
                Width = SliverThick,
                HorizontalAlignment = sliver.HorizontalAlignment,
                BorderBrush = rim?.Brush,
                BorderThickness = rim is null ? new Thickness(0) : new Thickness(left ? 0 : 1, 1, left ? 1 : 0, 1),
                CornerRadius = left ? new CornerRadius(0, 3, 3, 0) : new CornerRadius(3, 0, 0, 3),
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
                Canvas.SetLeft(dial, (Thick - RingSize) / 2);
                Canvas.SetTop(dial, RingCentre(index) - RingSize / 2);
                surface.Children.Add(dial);
                if (told.Rail.Figures)
                {
                    Canvas.SetLeft(dial.Label, (Thick - dial.Label.Width) / 2);
                    Canvas.SetTop(dial.Label, Item(index) + sizes.Label);
                    surface.Children.Add(dial.Label);
                }
            }
        }
        if (sliver.Child is Border line)
        {
            line.Background = told.Rail.Alert is { } tone ? theme.Tone(tone) : Card.Fill(theme);
        }
        foreach (var account in shown)
        {
            dials[account.Id].Tell(account, told.Rail.Moves);
        }
        AutomationProperties.SetName(this, string.Join(", ", shown.Select(account => $"{account.Name} {account.Figure}")));
    }

    /// <summary>Black that grows out of the edge of the screen (DockBerthShape on the Mac).</summary>
    private static Geometry Berth(double length, bool left, Sizes sizes)
    {
        var (flare, reach, corner) = (sizes.Flare, sizes.Reach, sizes.Corner);
        var turn = Turn();
        Point At(double x, double y) => new(left ? Thick - x : x, y);
        var sweep = left ? SweepDirection.Counterclockwise : SweepDirection.Clockwise;
        var shape = new StreamGeometry();
        using (var path = shape.Open())
        {
            // Not closed: there is no edge along the screen's own.
            path.BeginFigure(At(Thick, 0), true, false);
            // Backwards along the top flare: from the edge of the screen to the body.
            foreach (var point in Enumerable.Reverse(turn))
            {
                path.LineTo(At(Thick - reach + point.X * reach, flare - point.Y * flare), true, true);
            }
            path.LineTo(At(corner, flare), true, true);
            path.ArcTo(At(0, flare + corner), new Size(corner, corner), 0, false, Reversed(sweep), true, true);
            path.LineTo(At(0, length - flare - corner), true, true);
            path.ArcTo(At(corner, length - flare), new Size(corner, corner), 0, false, Reversed(sweep), true, true);
            foreach (var point in turn)
            {
                path.LineTo(At(Thick - reach + point.X * reach, length - flare + point.Y * flare), true, true);
            }
        }
        shape.Freeze();
        return shape;
    }

    private static SweepDirection Reversed(SweepDirection sweep) =>
        sweep == SweepDirection.Clockwise ? SweepDirection.Counterclockwise : SweepDirection.Clockwise;

    /// <summary>A quarter turn that eases in and out, in a square of one (DropletTether.unitTurn).</summary>
    private static Point[] Turn()
    {
        const int steps = 24;
        var points = new Point[steps + 1];
        double x = 0, y = 0;
        for (var step = 0; step < steps; step++)
        {
            var heading = Math.PI / 2 * (1 - Math.Cos(Math.PI * (step + 0.5) / steps)) / 2;
            x += Math.Cos(heading);
            y += Math.Sin(heading);
            points[step + 1] = new Point(x, y);
        }
        return points.Select(point => new Point(point.X / x, point.Y / y)).ToArray();
    }

    // ---- The pointer

    private int Under(double y)
    {
        for (var index = 0; index < shown.Count; index++)
        {
            var middle = Item(index) + sizes.Item / 2;
            if (Math.Abs(y - middle) <= (sizes.Item + spacing) / 2)
            {
                return index;
            }
        }
        return -1;
    }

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
            var far = 5 * scale;
            if (!dragging && (Math.Abs(pointer.X - pressedAt.X) > far || Math.Abs(pointer.Y - pressedAt.Y) > far))
            {
                dragging = true;
                CloseCard();
            }
            if (dragging)
            {
                Drag(pointer);
            }
            return;
        }
        if (open != "")
        {
            OpenAt(move.GetPosition(surface).Y);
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
        if (wanted && IsVisible && !pressed && !tucked && Holds(place, pointer) && menu() is not { Visible: true })
        {
            OpenAt((pointer.Y - place.Y) / scale);
        }
    }

    private void OpenAt(double y)
    {
        var index = Under(y);
        if (index >= 0 && shown[index].Id != open)
        {
            core.Card(shown[index].Id);
            OpenCard(shown[index].Id);
        }
    }

    protected override void OnMouseLeftButtonDown(MouseButtonEventArgs press)
    {
        base.OnMouseLeftButtonDown(press);
        pressedAt = Native.Cursor();
        grip = pressedAt.Y - (place.Y + place.Height / 2);
        pressed = CaptureMouse();
    }

    protected override void OnMouseLeftButtonUp(MouseButtonEventArgs release)
    {
        base.OnMouseLeftButtonUp(release);
        var clicked = pressed && !dragging;
        // Ends the drag, below, when there was one.
        ReleaseMouseCapture();
        var y = release.GetPosition(surface).Y;
        var index = Under(y);
        if (clicked && index >= 0 && Math.Abs(y - RingCentre(index)) <= RingSize / 2)
        {
            core.Refresh(shown[index].Id);
        }
    }

    protected override void OnLostMouseCapture(MouseEventArgs lost)
    {
        base.OnLostMouseCapture(lost);
        pressed = false;
        if (dragging)
        {
            dragging = false;
            core.MoveRail(left, along, screen);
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

    /// <summary>It stays on an edge: the nearer one, of whichever screen the pointer is on.</summary>
    private void Drag(Native.Point pointer)
    {
        var over = Forms.Screen.FromPoint(new System.Drawing.Point(pointer.X, pointer.Y));
        var room = over.WorkingArea;
        // Not the saved name: until the rings are moved for the first time there is none.
        var before = (left, Chosen().DeviceName);
        screen = over.DeviceName;
        followed = null;
        left = pointer.X < room.Left + room.Width / 2;
        var half = place.Height / 2.0 / room.Height;
        along = Math.Clamp((double)(pointer.Y - grip - room.Top) / room.Height, Math.Min(half, 0.5), Math.Max(1 - half, 0.5));
        var crossed = before != (left, screen);
        if (crossed)
        {
            Motion.Put(slide, TranslateTransform.XProperty, Outside);
        }
        Arrange();
        if (crossed)
        {
            Appear();
        }
    }

    // ---- The card

    private void OpenCard(string id)
    {
        var index = shown.FindIndex(account => account.Id == id);
        if (index < 0 || picture is not { } told || covered)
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
        var ring = place.Y + (int)Math.Round(RingCentre(index) * scale);
        card.Show(told, shown[index], left, left ? place.X + place.Width : place.X, ring, area, scale);
        leaving.Start();
    }

    private void CloseCard()
    {
        open = "";
        arriving.Stop();
        // It also sees when the rings can go back into the edge.
        if (tucked || picture is not { Rail.Collapses: true })
        {
            leaving.Stop();
        }
        card.Leave();
        foreach (var dial in dials.Values)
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
        if (Holds(place, pointer) || (open != "" && Holds(card.Reach, pointer)) || pressed || menu() is { Visible: true })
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

    private static bool Holds(Int32Rect within, Native.Point point) =>
        point.X >= within.X && point.X < within.X + within.Width && point.Y >= within.Y && point.Y < within.Y + within.Height;

    protected override void OnClosing(CancelEventArgs closing)
    {
        // Alt+F4 must not take the rings away until the next start.
        closing.Cancel = !Application.Current.Dispatcher.HasShutdownStarted;
        base.OnClosing(closing);
    }

    public void Stop()
    {
        SystemEvents.DisplaySettingsChanged -= ScreensChanged;
        watching.Stop();
        CloseCard();
        leaving.Stop();
        Hide();
    }

    // ---- Pictures, for checking the design

    /// <param name="look">What the picture is of, when it is not the usual look.</param>
    public void Pose(Picture told, string account, bool onLeft, string folder, string? look = null)
    {
        picture = told;
        left = onLeft;
        along = 0.5;
        screen = null;
        covered = false;
        wanted = true;
        Motion.Still = true;
        Arrange();
        Show();
        OpenCard(account);
        leaving.Stop();
        UpdateLayout();
        Dispatcher.Invoke(() => { }, DispatcherPriority.ApplicationIdle);
        var side = look ?? (onLeft ? "left" : "right");
        Parts.Save(this, System.IO.Path.Combine(folder, $"rail-{side}.png"));
        Parts.Save(card, System.IO.Path.Combine(folder, $"card-{account.Replace('#', '-')}-{side}.png"), card.Shown);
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
        figure = new TextBlock { FontSize = 13, FontWeight = FontWeights.SemiBold, Foreground = theme.Primary };
        // Money can be longer than a percentage.
        Label = new Viewbox
        {
            Child = figure,
            Width = Rail.Thick - 8,
            Height = 18,
            StretchDirection = StretchDirection.DownOnly,
            IsHitTestVisible = false,
        };
        settling.Tick += (_, _) =>
        {
            settling.Stop();
            Busy(false);
        };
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

        working.Tell(account.Working && moves, account.Second is not null);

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
    private static Geometry Part(Point centre, double radius, double fraction)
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

    private static Pen Round(Brush brush, double thick) =>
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

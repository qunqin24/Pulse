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
    private const double EndPadding = 46;
    private const double ItemHeight = RingSize + 6 + 16;
    private const double Spacing = 30;
    private const double LeastSpacing = 8;

    private readonly Core core;
    private readonly Card card;
    private readonly Func<Forms.ContextMenuStrip?> menu;
    private readonly Canvas surface = new();
    private readonly DispatcherTimer arriving = new() { Interval = TimeSpan.FromMilliseconds(90) };
    private readonly DispatcherTimer leaving = new() { Interval = TimeSpan.FromMilliseconds(60) };
    private readonly DispatcherTimer watching = new() { Interval = TimeSpan.FromSeconds(1) };
    private readonly List<Dial> dials = new();

    private Picture? picture;
    private List<Account> shown = new();
    private string drawn = "";
    private string open = "";
    private double spacing = Spacing;
    private bool left;
    private double along = 0.5;
    private string? screen;
    private double scale = 1;
    private System.Drawing.Rectangle area;
    private Int32Rect place;
    private bool pressed;
    private bool dragging;
    private bool covered;
    private Native.Point pressedAt;
    private int grip;
    private long outsideSince;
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
        Content = surface;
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
        Refresh();
    }

    public void ThemeChanged()
    {
        drawn = "";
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
            Hide();
            return;
        }
        Arrange();
        if (!covered && !IsVisible)
        {
            Show();
            Arrange();
        }
        watching.Start();
        if (open != "")
        {
            OpenCard(open);
        }
    }

    // ---- Where it is

    private Forms.Screen Chosen() =>
        Forms.Screen.AllScreens.FirstOrDefault(found => found.DeviceName == screen)
        ?? Forms.Screen.PrimaryScreen
        ?? Forms.Screen.AllScreens[0];

    private void Arrange()
    {
        if (picture is not { } told)
        {
            return;
        }
        area = Chosen().WorkingArea;
        scale = ScaleOf(area);
        var room = area.Height / scale;
        // Closer together before any is left out.
        var most = Math.Max(1, (int)((room - 2 * EndPadding + LeastSpacing) / (ItemHeight + LeastSpacing)));
        shown = told.Accounts.Take(most).ToList();
        var gaps = Math.Max(1, shown.Count - 1);
        spacing = Math.Clamp((room - 2 * EndPadding - shown.Count * ItemHeight) / gaps, LeastSpacing, Spacing);
        var length = 2 * EndPadding + shown.Count * ItemHeight + (shown.Count - 1) * spacing;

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

    private double RingCentre(int index) => EndPadding + index * (ItemHeight + spacing) + RingSize / 2;

    private void Watch()
    {
        var on = Chosen();
        var now = Native.IsFullScreen(on.Bounds);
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
        else if (!dragging && (on.WorkingArea != area || ScaleOf(on.WorkingArea) != scale))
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
        var wanted = $"{left} {length} {told.Language} " + JsonSerializer.Serialize(
            shown.Select(account => new { account.Id, account.Icon, account.Figure, account.Ring, waiting = account.Message is not null }));
        if (wanted == drawn)
        {
            return;
        }
        drawn = wanted;
        var theme = Theme.Of(true);
        Language = XmlLanguage.GetLanguage(told.Language);
        FontFamily = Parts.Font(told.Language);
        TextOptions.SetTextFormattingMode(this, scale < 1.5 ? TextFormattingMode.Display : TextFormattingMode.Ideal);

        surface.Children.Clear();
        dials.Clear();
        surface.Children.Add(new Path { Data = Berth(length, left), Fill = Card.Black(theme) });
        for (var index = 0; index < shown.Count; index++)
        {
            var account = shown[index];
            var dial = new Dial(account, theme) { Lit = account.Id == open };
            Canvas.SetLeft(dial, (Thick - RingSize) / 2);
            Canvas.SetTop(dial, RingCentre(index) - RingSize / 2);
            surface.Children.Add(dial);
            dials.Add(dial);

            var figure = new TextBlock
            {
                Text = account.Figure,
                FontSize = 13,
                FontWeight = FontWeights.SemiBold,
                Foreground = theme.Primary,
            };
            // Money can be longer than a percentage.
            var label = new Viewbox
            {
                Child = figure,
                Width = Thick - 8,
                Height = 18,
                StretchDirection = StretchDirection.DownOnly,
                IsHitTestVisible = false,
            };
            Canvas.SetLeft(label, 4);
            Canvas.SetTop(label, RingCentre(index) + RingSize / 2 + 5);
            surface.Children.Add(label);
        }
        AutomationProperties.SetName(this, string.Join(", ", shown.Select(account => $"{account.Name} {account.Figure}")));
    }

    /// <summary>Black that grows out of the edge of the screen (DockBerthShape on the Mac).</summary>
    private static Geometry Berth(double length, bool left)
    {
        const double flare = 24;
        const double reach = 38;
        const double corner = 26;
        var turn = Turn();
        Point At(double x, double y) => new(left ? Thick - x : x, y);
        var sweep = left ? SweepDirection.Counterclockwise : SweepDirection.Clockwise;
        var shape = new StreamGeometry();
        using (var path = shape.Open())
        {
            path.BeginFigure(At(Thick, 0), true, true);
            // Backwards along the top flare: from the edge of the screen to the body.
            foreach (var point in Enumerable.Reverse(turn))
            {
                path.LineTo(At(Thick - reach + point.X * reach, flare - point.Y * flare), false, true);
            }
            path.LineTo(At(corner, flare), false, true);
            path.ArcTo(At(0, flare + corner), new Size(corner, corner), 0, false, Reversed(sweep), false, true);
            path.LineTo(At(0, length - flare - corner), false, true);
            path.ArcTo(At(corner, length - flare), new Size(corner, corner), 0, false, Reversed(sweep), false, true);
            foreach (var point in turn)
            {
                path.LineTo(At(Thick - reach + point.X * reach, length - flare + point.Y * flare), false, true);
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
            var middle = RingCentre(index) + (ItemHeight - RingSize) / 2;
            if (Math.Abs(y - middle) <= (ItemHeight + spacing) / 2)
            {
                return index;
            }
        }
        return -1;
    }

    protected override void OnMouseMove(MouseEventArgs move)
    {
        base.OnMouseMove(move);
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
        if (IsVisible && !pressed && Holds(place, pointer) && menu() is not { Visible: true })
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
            core.Refresh();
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
        screen = over.DeviceName;
        left = pointer.X < room.Left + room.Width / 2;
        var half = place.Height / 2.0 / room.Height;
        along = Math.Clamp((double)(pointer.Y - grip - room.Top) / room.Height, Math.Min(half, 0.5), Math.Max(1 - half, 0.5));
        Arrange();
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
        foreach (var dial in dials)
        {
            dial.Lit = dial.Id == id;
        }
        var ring = place.Y + (int)Math.Round(RingCentre(index) * scale);
        card.Show(told, shown[index], left, left ? place.X + place.Width : place.X, ring, area, scale);
        leaving.Start();
    }

    private void CloseCard()
    {
        open = "";
        arriving.Stop();
        leaving.Stop();
        card.Hide();
        foreach (var dial in dials)
        {
            dial.Lit = false;
        }
    }

    /// <summary>
    /// Where the pointer is decides, not an event saying that it left: one can be missed, and there
    /// is a gap to cross between the rings and the card.
    /// </summary>
    private void CloseWhenLeft()
    {
        var pointer = Native.Cursor();
        if (Holds(place, pointer) || Holds(card.Reach, pointer))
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
        Hide();
    }

    // ---- Pictures, for checking the design

    public void Pose(Picture told, string account, bool onLeft, string folder)
    {
        picture = told;
        left = onLeft;
        along = 0.5;
        screen = null;
        covered = false;
        card.Still = true;
        Arrange();
        Show();
        OpenCard(account);
        leaving.Stop();
        UpdateLayout();
        Dispatcher.Invoke(() => { }, DispatcherPriority.ApplicationIdle);
        var side = onLeft ? "left" : "right";
        Parts.Save(this, System.IO.Path.Combine(folder, $"rail-{side}.png"));
        Parts.Save(card, System.IO.Path.Combine(folder, $"card-{account.Replace('#', '-')}-{side}.png"));
    }
}

/// <summary>One ring: how full the fullest limit is, round the provider's icon.</summary>
internal sealed class Dial : Grid
{
    private readonly Arc arc;

    public string Id { get; }

    public Dial(Account account, Theme theme)
    {
        Id = account.Id;
        Width = Height = Rail.RingSize;
        IsHitTestVisible = false;
        arc = new Arc(account.Ring, theme);
        Children.Add(arc);
        Children.Add(new Mark(account.Icon, 18, theme.Primary)
        {
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
            // Which accounts have no reading can be seen without opening a card.
            Opacity = account.Message is null ? 1 : 0.35,
        });
    }

    public bool Lit
    {
        set => arc.Lit = value;
    }

    private sealed class Arc : FrameworkElement
    {
        private const double Line = 4;
        private readonly Ring? ring;
        private readonly Theme theme;
        private bool lit;

        public Arc(Ring? ring, Theme theme)
        {
            this.ring = ring;
            this.theme = theme;
        }

        public bool Lit
        {
            set
            {
                if (lit != value)
                {
                    lit = value;
                    InvalidateVisual();
                }
            }
        }

        protected override void OnRender(DrawingContext drawing)
        {
            var centre = new Point(ActualWidth / 2, ActualHeight / 2);
            var radius = (Rail.RingSize - Line) / 2;
            drawing.DrawEllipse(null, new Pen(lit ? theme.Edge : theme.Track, Line), centre, radius, radius);
            if (ring is not { Fraction: > 0 } reading)
            {
                return;
            }
            var pen = new Pen(theme.Tone(reading.Tone), lit ? Line + 1 : Line)
            {
                StartLineCap = PenLineCap.Round,
                EndLineCap = PenLineCap.Round,
            };
            if (reading.Fraction >= 0.999)
            {
                drawing.DrawEllipse(null, pen, centre, radius, radius);
                return;
            }
            var angle = 2 * Math.PI * reading.Fraction;
            var shape = new StreamGeometry();
            using (var path = shape.Open())
            {
                path.BeginFigure(new Point(centre.X, centre.Y - radius), false, false);
                path.ArcTo(
                    new Point(centre.X + radius * Math.Sin(angle), centre.Y - radius * Math.Cos(angle)),
                    new Size(radius, radius), 0, angle > Math.PI, SweepDirection.Clockwise, true, false);
            }
            shape.Freeze();
            drawing.DrawGeometry(null, pen, shape);
        }
    }
}

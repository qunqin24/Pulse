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
    private readonly Dictionary<string, Dial> dials = new();
    private readonly TranslateTransform slide = new();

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
        Content = surface;
        surface.RenderTransform = slide;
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
        Motion.Spring(slide, TranslateTransform.XProperty, 0, 0.32, 0.86);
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
        var theme = Theme.Of(true);
        // The rings are kept as long as they are the same accounts, so that a new reading can move them.
        var wanted = $"{left} {length} {spacing} {told.Language} {scale < 1.5} {SystemParameters.HighContrast} "
            + string.Join(' ', shown.Select(account => $"{account.Id}/{account.Icon}"));
        if (wanted != drawn)
        {
            if (drawn == "")
            {
                // The colours may be others.
                dials.Clear();
            }
            drawn = wanted;
            Language = XmlLanguage.GetLanguage(told.Language);
            FontFamily = Parts.Font(told.Language);
            TextOptions.SetTextFormattingMode(this, scale < 1.5 ? TextFormattingMode.Display : TextFormattingMode.Ideal);
            surface.Children.Clear();
            surface.Children.Add(new Path { Data = Berth(length, left), Fill = Card.Black(theme) });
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
                Canvas.SetLeft(dial.Label, (Thick - dial.Label.Width) / 2);
                Canvas.SetTop(dial.Label, RingCentre(index) + RingSize / 2 + 5);
                surface.Children.Add(dial.Label);
            }
        }
        foreach (var account in shown)
        {
            dials[account.Id].Tell(account);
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
        if (wanted && IsVisible && !pressed && Holds(place, pointer) && menu() is not { Visible: true })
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
        var before = (left, screen);
        screen = over.DeviceName;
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
        leaving.Stop();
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
        wanted = true;
        Motion.Still = true;
        Arrange();
        Show();
        OpenCard(account);
        leaving.Stop();
        UpdateLayout();
        Dispatcher.Invoke(() => { }, DispatcherPriority.ApplicationIdle);
        var side = onLeft ? "left" : "right";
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
        mark = new Mark(account.Icon, 18, theme.Primary)
        {
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
        };
        Children.Add(arc);
        Children.Add(sweep);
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

    public void Tell(Account account)
    {
        // Which accounts have no reading can be seen without opening a card.
        mark.Opacity = account.Message is null ? 1 : 0.35;
        var tone = Theme.ToneColor(account.Ring?.Tone ?? "good", theme.Dark);
        arc.Colour(tone);
        sweep.Colour(tone);
        var now = Math.Clamp(account.Ring?.Fraction ?? 0, 0, 1);
        if (now != fraction)
        {
            fraction = now;
            Motion.Spring(arc, Arc.FractionProperty, now, 0.5, 0.85);
        }

        var changed = figure.Text != account.Figure;
        figure.Text = account.Figure;
        if (account.Refreshing)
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

    private sealed class Arc : FrameworkElement
    {
        public const double Line = 4;

        public static readonly DependencyProperty FractionProperty = Drawn("Fraction", 0);
        public static readonly DependencyProperty StrengthProperty = Drawn("Strength", 1);
        public static readonly DependencyProperty GlowProperty = Drawn("Glow", 0);

        private readonly Theme theme;
        private SolidColorBrush brush = Brushes.Transparent;

        public Arc(Theme theme) => this.theme = theme;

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
            const double radius = (Rail.RingSize - Line) / 2;
            drawing.DrawEllipse(null, new Pen(theme.Track, Line), centre, radius, radius);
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
            drawing.DrawGeometry(null, pen, Part(centre, (Rail.RingSize - Arc.Line) / 2, Length));
        }
    }
}

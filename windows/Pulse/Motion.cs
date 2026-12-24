using System;
using System.Windows;
using System.Windows.Media.Animation;

namespace Pulse;

/// <summary>
/// The Mac's movements. Nothing moves when "Animation effects" is off in Windows, or for a picture.
/// </summary>
internal static class Motion
{
    public static bool Still { get; set; }

    private static bool Moves => !Still && SystemParameters.ClientAreaAnimation;

    /// <summary>From wherever it is now, with a little life at the end.</summary>
    public static void Spring<T>(T target, DependencyProperty property, double to, double response, double damping)
        where T : DependencyObject, IAnimatable =>
        Go(target, property, to, new DoubleAnimation
        {
            To = to,
            Duration = TimeSpan.FromSeconds(response * 1.3),
            EasingFunction = new SpringEase(response * 1.3, response, damping),
        });

    /// <param name="after">How long it stays as it is first.</param>
    public static void Ease<T>(
        T target, DependencyProperty property, double to, int milliseconds, Action? done = null, int after = 0)
        where T : DependencyObject, IAnimatable =>
        Go(target, property, to, new DoubleAnimation
        {
            To = to,
            Duration = TimeSpan.FromMilliseconds(after + milliseconds),
            EasingFunction = new LateEase((double)after / (after + milliseconds)),
        }, done);

    /// <summary>At once, and ending whatever movement there was.</summary>
    public static void Put<T>(T target, DependencyProperty property, double value)
        where T : DependencyObject, IAnimatable
    {
        target.BeginAnimation(property, null);
        target.SetValue(property, value);
    }

    private static void Go<T>(
        T target, DependencyProperty property, double to, DoubleAnimation animation, Action? done = null)
        where T : DependencyObject, IAnimatable
    {
        if (!Moves)
        {
            Put(target, property, to);
            done?.Invoke();
            return;
        }
        if (done is not null)
        {
            animation.Completed += (_, _) => done();
        }
        target.BeginAnimation(property, animation);
    }

    /// <summary>
    /// Slows down towards its end, and may begin late. Not BeginTime, before which WPF would show the
    /// value the property had without a movement.
    /// </summary>
    private sealed class LateEase : IEasingFunction
    {
        private readonly double start;

        public LateEase(double start) => this.start = start;

        public double Ease(double progress)
        {
            var left = 1 - Math.Clamp((progress - start) / (1 - start), 0, 1);
            return 1 - left * left;
        }
    }

    /// <summary>SwiftUI's <c>spring(response:dampingFraction:)</c>.</summary>
    private sealed class SpringEase : IEasingFunction
    {
        private readonly double seconds;
        private readonly double decay;
        private readonly double turn;

        public SpringEase(double seconds, double response, double damping)
        {
            var speed = 2 * Math.PI / response;
            this.seconds = seconds;
            decay = damping * speed;
            turn = speed * Math.Sqrt(1 - damping * damping);
        }

        public double Ease(double progress)
        {
            if (progress >= 1)
            {
                return 1;
            }
            var time = progress * seconds;
            return 1 - Math.Exp(-decay * time) * (Math.Cos(turn * time) + decay / turn * Math.Sin(turn * time));
        }
    }
}

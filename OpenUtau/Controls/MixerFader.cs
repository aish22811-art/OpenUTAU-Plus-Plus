using System;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Data;
using Avalonia.Input;
using Avalonia.Media;

namespace OpenUtau.App.Controls {
    /// <summary>
    /// A vertical channel fader (-24 to +12 dB) with a stereo level meter beside it, drawn like a DAW mixer strip.
    /// Drag the cap or click the groove to set the level; double-click resets to 0 dB; the wheel moves it in 0.5 dB steps.
    /// </summary>
    public class MixerFader : Control {
        public const double MinDb = -24;
        public const double MaxDb = 12;
        private const double MeterFloorDb = -48;
        private const double MeterCeilingDb = 6;
        private const double Pad = 18;       // room above and below the fader travel
        private const double CapWidth = 26;
        private const double CapHeight = 32;

        public static readonly StyledProperty<double> ValueProperty =
            AvaloniaProperty.Register<MixerFader, double>(nameof(Value), 0, defaultBindingMode: BindingMode.TwoWay);
        /// <summary>Left channel peak as a linear amplitude (1 = full scale).</summary>
        public static readonly StyledProperty<double> PeakLeftProperty =
            AvaloniaProperty.Register<MixerFader, double>(nameof(PeakLeft));
        /// <summary>Right channel peak as a linear amplitude (1 = full scale).</summary>
        public static readonly StyledProperty<double> PeakRightProperty =
            AvaloniaProperty.Register<MixerFader, double>(nameof(PeakRight));
        /// <summary>Color of the fader cap.</summary>
        public static readonly StyledProperty<IBrush?> AccentProperty =
            AvaloniaProperty.Register<MixerFader, IBrush?>(nameof(Accent), new SolidColorBrush(Color.Parse("#27d89a")));
        /// <summary>Greys the cap out (muted channel).</summary>
        public static readonly StyledProperty<bool> IsDimmedProperty =
            AvaloniaProperty.Register<MixerFader, bool>(nameof(IsDimmed));

        public double Value { get => GetValue(ValueProperty); set => SetValue(ValueProperty, value); }
        public double PeakLeft { get => GetValue(PeakLeftProperty); set => SetValue(PeakLeftProperty, value); }
        public double PeakRight { get => GetValue(PeakRightProperty); set => SetValue(PeakRightProperty, value); }
        public IBrush? Accent { get => GetValue(AccentProperty); set => SetValue(AccentProperty, value); }
        public bool IsDimmed { get => GetValue(IsDimmedProperty); set => SetValue(IsDimmedProperty, value); }

        private static readonly IBrush WellBrush = new SolidColorBrush(Color.Parse("#12161a"));
        private static readonly IPen WellPen = new Pen(new SolidColorBrush(Color.Parse("#0b0d10")), 1);
        private static readonly IBrush MeterBrush = new SolidColorBrush(Color.Parse("#27d89a"));
        private static readonly IBrush HotBrush = new SolidColorBrush(Color.Parse("#ff5a4f"));
        private static readonly IPen GroovePen = new Pen(new SolidColorBrush(Color.Parse("#46525c")), 2);
        private static readonly IPen TickPen = new Pen(new SolidColorBrush(Color.Parse("#46525c")), 1);
        private static readonly IPen ZeroTickPen = new Pen(new SolidColorBrush(Color.Parse("#9fb3bf")), 1);
        private static readonly IBrush DimCapBrush = new SolidColorBrush(Color.Parse("#5d6870"));
        private static readonly IPen CapPen = new Pen(new SolidColorBrush(Color.Parse("#0b0d10")), 1);
        private static readonly IPen GripPen = new Pen(new SolidColorBrush(Color.Parse("#66000000")), 1);

        private bool dragging;
        private double dragOffset;

        static MixerFader() {
            AffectsRender<MixerFader>(ValueProperty, PeakLeftProperty, PeakRightProperty, AccentProperty, IsDimmedProperty);
        }

        private double TravelHeight => Math.Max(1, Bounds.Height - 2 * Pad);
        private double GrooveX => Bounds.Width - 20;

        private double YFromValue(double db) => Pad + (MaxDb - db) / (MaxDb - MinDb) * TravelHeight;

        private double ValueFromY(double y) {
            double db = MaxDb - (y - Pad) / TravelHeight * (MaxDb - MinDb);
            db = Math.Round(Math.Clamp(db, MinDb, MaxDb), 1);
            return Math.Abs(db) < 0.4 ? 0 : db; // detent at 0 dB
        }

        private static double MeterFraction(double amplitude) {
            if (amplitude <= 0.00001) return 0;
            double db = 20 * Math.Log10(amplitude);
            return Math.Clamp((db - MeterFloorDb) / (MeterCeilingDb - MeterFloorDb), 0, 1);
        }

        public override void Render(DrawingContext context) {
            base.Render(context);
            double h = Bounds.Height;

            // Level meter well with two thin bars (left, right).
            var well = new Rect(4, Pad - 8, 20, Math.Max(1, h - 2 * (Pad - 8)));
            context.DrawRectangle(WellBrush, WellPen, well, 2, 2);
            double inner = well.Height - 4;
            double zeroFraction = MeterFraction(1.0);
            double barWidth = 7;
            for (int ch = 0; ch < 2; ch++) {
                double fraction = MeterFraction(ch == 0 ? PeakLeft : PeakRight);
                if (fraction <= 0) continue;
                double x = well.X + 2 + ch * (barWidth + 2);
                double bottom = well.Bottom - 2;
                double normalHeight = Math.Min(fraction, zeroFraction) * inner;
                context.DrawRectangle(MeterBrush, null, new Rect(x, bottom - normalHeight, barWidth, normalHeight));
                if (fraction > zeroFraction) {
                    double hotHeight = (fraction - zeroFraction) * inner;
                    context.DrawRectangle(HotBrush, null, new Rect(x, bottom - normalHeight - hotHeight, barWidth, hotHeight));
                }
            }

            // Groove and dB ticks every 6 dB.
            double gx = GrooveX;
            context.DrawLine(GroovePen, new Point(gx, Pad), new Point(gx, h - Pad));
            for (double db = MinDb; db <= MaxDb + 0.01; db += 6) {
                double y = YFromValue(db);
                bool zero = Math.Abs(db) < 0.01;
                context.DrawLine(zero ? ZeroTickPen : TickPen, new Point(gx - (zero ? 9 : 6), y), new Point(gx + (zero ? 9 : 6), y));
            }

            // Cap.
            double cy = YFromValue(Math.Clamp(Value, MinDb, MaxDb));
            var cap = new Rect(gx - CapWidth / 2, cy - CapHeight / 2, CapWidth, CapHeight);
            context.DrawRectangle(IsDimmed ? DimCapBrush : (Accent ?? MeterBrush), CapPen, cap, 4, 4);
            for (int i = -1; i <= 1; i++) {
                double ly = cy + i * 6;
                context.DrawLine(GripPen, new Point(cap.X + 5, ly), new Point(cap.Right - 5, ly));
            }
        }

        protected override void OnPointerPressed(PointerPressedEventArgs e) {
            base.OnPointerPressed(e);
            if (!e.GetCurrentPoint(this).Properties.IsLeftButtonPressed) {
                return;
            }
            if (e.ClickCount >= 2) {
                Value = 0;
                e.Handled = true;
                return;
            }
            double y = e.GetPosition(this).Y;
            double capY = YFromValue(Math.Clamp(Value, MinDb, MaxDb));
            if (Math.Abs(y - capY) <= CapHeight / 2) {
                dragOffset = capY - y; // grab the cap where it was touched
            } else {
                dragOffset = 0;
                Value = ValueFromY(y); // click on the groove jumps there
            }
            dragging = true;
            e.Pointer.Capture(this);
            e.Handled = true;
        }

        protected override void OnPointerMoved(PointerEventArgs e) {
            base.OnPointerMoved(e);
            if (dragging) {
                Value = ValueFromY(e.GetPosition(this).Y + dragOffset);
            }
        }

        protected override void OnPointerReleased(PointerReleasedEventArgs e) {
            base.OnPointerReleased(e);
            if (dragging) {
                dragging = false;
                e.Pointer.Capture(null);
            }
        }

        protected override void OnPointerWheelChanged(PointerWheelEventArgs e) {
            base.OnPointerWheelChanged(e);
            if (e.Delta.Y != 0) {
                Value = Math.Round(Math.Clamp(Value + Math.Sign(e.Delta.Y) * 0.5, MinDb, MaxDb), 1);
                e.Handled = true;
            }
        }
    }
}

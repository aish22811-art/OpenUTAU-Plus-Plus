using System;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Data;
using Avalonia.Input;
using Avalonia.Media;

namespace OpenUtau.App.Controls {
    /// <summary>
    /// A round pan knob (-100 left to +100 right). Drag up or down to turn it, double-click to center it,
    /// or use the mouse wheel.
    /// </summary>
    public class MixerKnob : Control {
        public const double MinValue = -100;
        public const double MaxValue = 100;
        private const double SweepDegrees = 135; // each way from straight up

        public static readonly StyledProperty<double> ValueProperty =
            AvaloniaProperty.Register<MixerKnob, double>(nameof(Value), 0, defaultBindingMode: BindingMode.TwoWay);
        public static readonly StyledProperty<IBrush?> AccentProperty =
            AvaloniaProperty.Register<MixerKnob, IBrush?>(nameof(Accent), new SolidColorBrush(Color.Parse("#27d89a")));

        public double Value { get => GetValue(ValueProperty); set => SetValue(ValueProperty, value); }
        public IBrush? Accent { get => GetValue(AccentProperty); set => SetValue(AccentProperty, value); }

        private static readonly IBrush RingBrush = new SolidColorBrush(Color.Parse("#0e1114"));
        private static readonly IBrush FaceBrush = new SolidColorBrush(Color.Parse("#1d2328"));
        private static readonly IPen FacePen = new Pen(new SolidColorBrush(Color.Parse("#0b0d10")), 1);

        private bool dragging;
        private double dragStartY;
        private double dragStartValue;

        static MixerKnob() {
            AffectsRender<MixerKnob>(ValueProperty, AccentProperty);
        }

        public override void Render(DrawingContext context) {
            base.Render(context);
            double size = Math.Min(Bounds.Width, Bounds.Height);
            var center = new Point(Bounds.Width / 2, Bounds.Height / 2);
            double outer = size / 2 - 1;
            context.DrawEllipse(RingBrush, null, center, outer, outer);
            double face = outer - 4;
            context.DrawEllipse(FaceBrush, FacePen, center, face, face);

            double angle = Math.Clamp(Value, MinValue, MaxValue) / MaxValue * SweepDegrees * Math.PI / 180;
            var tip = new Point(center.X + Math.Sin(angle) * (face - 3), center.Y - Math.Cos(angle) * (face - 3));
            var from = new Point(center.X + Math.Sin(angle) * (face * 0.35), center.Y - Math.Cos(angle) * (face * 0.35));
            context.DrawLine(new Pen(Accent ?? Brushes.LimeGreen, 2.5, lineCap: PenLineCap.Round), from, tip);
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
            dragging = true;
            dragStartY = e.GetPosition(this).Y;
            dragStartValue = Value;
            e.Pointer.Capture(this);
            e.Handled = true;
        }

        protected override void OnPointerMoved(PointerEventArgs e) {
            base.OnPointerMoved(e);
            if (!dragging) {
                return;
            }
            double delta = dragStartY - e.GetPosition(this).Y; // up = turn right
            double value = Math.Round(Math.Clamp(dragStartValue + delta * 2, MinValue, MaxValue));
            Value = Math.Abs(value) < 3 ? 0 : value; // detent at center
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
                Value = Math.Clamp(Value + Math.Sign(e.Delta.Y) * 5, MinValue, MaxValue);
                e.Handled = true;
            }
        }
    }
}

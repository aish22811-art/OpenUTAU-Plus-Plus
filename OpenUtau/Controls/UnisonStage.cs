using System;
using System.Linq;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Media;
using OpenUtau.Core.SignalChain;

namespace OpenUtau.App.Controls {
    /// <summary>
    /// Picture of the unison choir. Drawn on a 142 x 68 canvas and scaled to fit.
    /// Singers that stand too far out are clipped by the frame.
    /// </summary>
    public class UnisonStage : Control {
        const double CanvasWidth = 142, CanvasHeight = 68;
        static readonly IBrush Background = new SolidColorBrush(Color.Parse("#322F33"));
        static readonly IBrush Head = new SolidColorBrush(Color.Parse("#E5525E"));
        static readonly IBrush Body = new LinearGradientBrush {
            StartPoint = new RelativePoint(0, 0, RelativeUnit.Relative),
            EndPoint = new RelativePoint(0, 1, RelativeUnit.Relative),
            GradientStops = {
                new GradientStop(Color.Parse("#C0E5525E"), 0),
                new GradientStop(Color.Parse("#00E5525E"), 1),
            },
        };

        private int count = 1;
        private double spacing;

        public void Update(int count, double spacing) {
            this.count = count;
            this.spacing = spacing;
            InvalidateVisual();
        }

        protected override Size MeasureOverride(Size availableSize) {
            double width = double.IsInfinity(availableSize.Width) ? CanvasWidth : availableSize.Width;
            return new Size(width, width * CanvasHeight / CanvasWidth);
        }

        public override void Render(DrawingContext context) {
            double scale = Bounds.Width / CanvasWidth;
            using var transform = context.PushTransform(Matrix.CreateScale(scale, scale));
            var frame = new Rect(0, 0, CanvasWidth, CanvasHeight);
            context.DrawRectangle(Background, null, frame, 3, 3);
            using var clip = context.PushClip(frame);

            var layout = UnisonSource.Layout(count);
            // Distance on screen between neighbours: 9 at 0 m, 32 at the maximum.
            double pitch = 9 + 23 * Math.Pow(spacing / UnisonSource.MaxSpacing, 1.5);
            int rows = layout.Max(p => p.Row) + 1;
            // Back rows first, so the front row overlaps them.
            foreach (var (x, row) in layout.OrderByDescending(p => p.Row)) {
                var head = new Point(
                    CanvasWidth / 2 + x * pitch,
                    CanvasHeight / 2 - 4 + ((rows - 1) / 2.0 - row) * 12);
                context.DrawRectangle(Body, null, new Rect(head.X - 3.5, head.Y + 2, 7, 13), 2, 2);
                context.DrawEllipse(Head, null, head, 4.5, 4.5);
            }
        }
    }
}

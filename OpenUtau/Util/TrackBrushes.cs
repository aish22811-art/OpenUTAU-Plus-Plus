using System.Collections.Generic;
using Avalonia.Media;
using OpenUtau.Core;

namespace OpenUtau.App {
    /// <summary>Brushes for parts and notes in their track's color. Made once per color and reused.</summary>
    public static class TrackBrushes {
        public class Set {
            public IBrush Note { get; }
            public IBrush NoteSelected { get; }
            // Parts are see-through, so the bar lines show behind them.
            public IBrush Part { get; }
            public IBrush PartSelected { get; }
            public IBrush PartUnrendered { get; }
            public IBrush PartSelectedUnrendered { get; }

            public Set(Color color) {
                var bright = Brighten(color);
                Note = new SolidColorBrush(color);
                NoteSelected = new SolidColorBrush(bright);
                Part = WithAlpha(color, 0xA8);
                PartSelected = WithAlpha(bright, 0xD0);
                PartUnrendered = WithAlpha(color, 0x55);
                PartSelectedUnrendered = WithAlpha(bright, 0x80);
            }

            private static IBrush WithAlpha(Color c, byte alpha) =>
                new SolidColorBrush(Color.FromArgb(alpha, c.R, c.G, c.B));

            // 40% of the way to white.
            private static Color Brighten(Color c) => Color.FromArgb(255,
                (byte)(c.R + (255 - c.R) * 2 / 5),
                (byte)(c.G + (255 - c.G) * 2 / 5),
                (byte)(c.B + (255 - c.B) * 2 / 5));
        }

        private static readonly Dictionary<string, Set> sets = new();

        public static Set For(int trackNo) {
            var tracks = DocManager.Inst.Project.tracks;
            string name = trackNo >= 0 && trackNo < tracks.Count ? tracks[trackNo].TrackColor : "Blue";
            if (!sets.TryGetValue(name, out var set)) {
                sets[name] = set = new Set(ThemeManager.GetTrackColor(name).AccentColor.Color);
            }
            return set;
        }
    }
}

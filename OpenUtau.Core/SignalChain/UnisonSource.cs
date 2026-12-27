using System;

namespace OpenUtau.Core.SignalChain {
    /// <summary>
    /// Turns one rendered track into a small choir. Works on the track's audio,
    /// so it is independent of the voicebank and renderer.
    ///
    /// Singers stand as <see cref="Layout"/> places them, neighbours `spacing`
    /// metres apart, facing a listener <see cref="ListenerDistance"/> metres in
    /// front of the first row. Position gives each singer a pan, a travel delay and a level. Each also gets a fixed timing
    /// offset and a slow pitch drift so the copies don't fuse into one voice.
    /// All of it is a function of the absolute position, so seeking is safe.
    /// </summary>
    public class UnisonSource : ISignalSource {
        public const int MinCount = 1;
        public const int MaxCount = 16;
        public const double MaxSpacing = 2.0;

        const int SampleRate = 44100;
        const double ListenerDistance = 3.0;
        const double SpeedOfSound = 343.0;
        const double MaxTimingSec = 0.030;
        const double DriftCents = 7.0;
        // Look-behind and tail, in interleaved stereo samples (100 ms).
        public const int Margin = 4410 * 2;

        /// <summary>
        /// Where each singer stands, in units of the spacing: X is left to right
        /// from the centre, Row 0 is the front. Up to 9 singers make one line;
        /// more make three staggered rows. The dialog draws from this too.
        /// </summary>
        public static (double X, int Row)[] Layout(int n) {
            n = Math.Clamp(n, MinCount, MaxCount);
            var result = new (double, int)[n];
            int side = n <= 9 ? 0 : (int)Math.Round((n - 1) / 3.0);
            int[] rows = n <= 9 ? new[] { n } : new[] { side, n - 2 * side, side };
            int i = 0;
            for (int row = 0; row < rows.Length; row++) {
                // Rows of the same parity would stack, so offset them, keeping the group centred.
                double shift = rows.Length == 3 && rows[1] % 2 == side % 2 ? (row == 1 ? 0.25 : -0.25) : 0;
                for (int k = 0; k < rows[row]; k++) {
                    result[i++] = (k - (rows[row] - 1) / 2.0 + shift, row);
                }
            }
            return result;
        }

        struct Voice {
            public double delay, depth, omega, phase; // frames, frames, rad/frame, rad
            public float left, right;
        }

        private readonly ISignalSource source;
        private readonly Func<(int count, double spacing)> settings;
        private Voice[] voices = Array.Empty<Voice>();
        private double appliedSpacing = -1;
        private float[] scratch = Array.Empty<float>();

        public UnisonSource(ISignalSource source, Func<(int, double)> settings) {
            this.source = source;
            this.settings = settings;
        }

        public bool IsReady(int position, int count) {
            return settings().count <= 1
                ? source.IsReady(position, count)
                : source.IsReady(position - Margin, count + Margin);
        }

        public int Mix(int position, float[] buffer, int index, int count) {
            var (n, spacing) = settings();
            n = Math.Clamp(n, MinCount, MaxCount);
            if (n == 1) {
                return source.Mix(position, buffer, index, count);
            }
            Configure(n, Math.Clamp(spacing, 0, MaxSpacing));
            int length = count + Margin;
            if (scratch.Length < length) {
                scratch = new float[length];
            }
            Array.Clear(scratch, 0, length);
            int end = source.Mix(position - Margin, scratch, 0, length);
            int lastFrame = length / 2 - 1;
            foreach (var v in voices) {
                for (int i = 0; i + 1 < count; i += 2) {
                    double frame = (position + i) / 2;
                    double delay = v.delay + v.depth * (1 + Math.Sin(v.omega * frame + v.phase));
                    double read = (Margin + i) / 2 - delay;
                    int a = (int)read;
                    float t = (float)(read - a);
                    int b = Math.Min(a + 1, lastFrame);
                    float s0 = 0.5f * (scratch[a * 2] + scratch[a * 2 + 1]);
                    float s1 = 0.5f * (scratch[b * 2] + scratch[b * 2 + 1]);
                    float s = s0 + (s1 - s0) * t;
                    buffer[index + i] += s * v.left;
                    buffer[index + i + 1] += s * v.right;
                }
            }
            // The latest singer finishes up to Margin after the source does.
            return end == 0 ? 0 : Math.Min(position + count, end + Margin);
        }

        private void Configure(int n, double spacing) {
            if (voices.Length == n && appliedSpacing == spacing) {
                return;
            }
            var result = new Voice[n];
            var layout = Layout(n);
            var pans = new double[n];
            var distances = new double[n];
            var gains = new double[n];
            double power = 0;
            for (int i = 0; i < n; i++) {
                double x = layout[i].X * spacing;
                // Rows of a triangular grid, so diagonal neighbours are `spacing` apart too.
                double z = ListenerDistance + layout[i].Row * spacing * Math.Sqrt(3) / 2;
                distances[i] = Math.Sqrt(x * x + z * z);
                pans[i] = x / distances[i];
                gains[i] = Math.Sqrt(ListenerDistance / distances[i]);
                power += gains[i] * gains[i];
            }
            for (int i = 0; i < n; i++) {
                // Constant power, scaled so a centred voice is (1, 1).
                double angle = (pans[i] + 1) * Math.PI / 4;
                double g = gains[i] / Math.Sqrt(power) * Math.Sqrt(2);
                double omega = 2 * Math.PI * (0.25 + 0.6 * Frac(i * 0.414)) / SampleRate;
                double timing = MaxTimingSec * Frac(i * 0.618) + (distances[i] - ListenerDistance) / SpeedOfSound;
                result[i] = new Voice {
                    delay = timing * SampleRate,
                    depth = (Math.Pow(2, DriftCents / 1200) - 1) / omega,
                    omega = omega,
                    phase = 2 * Math.PI * Frac(i * 0.732),
                    left = (float)(g * Math.Cos(angle)),
                    right = (float)(g * Math.Sin(angle)),
                };
            }
            voices = result;
            appliedSpacing = spacing;
        }

        private static double Frac(double v) => v - Math.Floor(v);
    }
}

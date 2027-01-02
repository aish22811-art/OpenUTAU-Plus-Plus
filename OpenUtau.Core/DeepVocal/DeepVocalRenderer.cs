using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using NAudio.Wave;
using NumSharp;
using OpenUtau.Core.Format;
using OpenUtau.Core.Render;
using OpenUtau.Core.Ustx;

namespace OpenUtau.Core.DeepVocal {
    /// <summary>First version: one WORLD synthesis pass per phrase from raw bank audio.</summary>
    public class DeepVocalRenderer : IRenderer {
        const int fs = 44100, fftSize = 2048, bins = fftSize / 2 + 1;
        const double frameMs = 10, headMs = 200, tailMs = 100;
        static readonly object lockObj = new object();

        record Source(NDArray Sp, NDArray Ap, double[] F0, double[] Marks);
        readonly Dictionary<(string, string, string), Source> analyzed = new();

        public USingerType SingerType => USingerType.DeepVocal;
        public bool SupportsExpression(UExpressionDescriptor d) => d.abbr == Format.Ustx.DYN || d.abbr == Format.Ustx.PITD;
        public RenderResult Layout(RenderPhrase phrase) => new RenderResult {
            leadingMs = headMs,
            positionMs = phrase.positionMs,
            estimatedLengthMs = headMs + phrase.durationMs + tailMs,
        };

        public Task<RenderResult> Render(RenderPhrase phrase, Progress progress, int trackNo, CancellationTokenSource cancellation, bool isPreRender = false, RenderPhraseEvents? renderEvents = null) {
            return Task.Run(() => {
                lock (lockObj) {
                    if (cancellation.IsCancellationRequested) return new RenderResult();
                    var info = $"Track {trackNo + 1}: DeepVocal";
                    progress.Complete(0, info);
                    var result = Layout(phrase);
                    var path = Path.Join(PathManager.Inst.CachePath, $"dv1-{phrase.hash:x16}.wav");
                    phrase.AddCacheFile(path);
                    if (File.Exists(path)) {
                        using var stream = Format.Wave.OpenFile(path);
                        result.samples = Format.Wave.GetSamples(stream.ToSampleProvider().ToMono(1, 0));
                    } else {
                        result.samples = Synthesize(phrase);
                        Format.Wave.WriteMono16Wav(path, result.samples);
                    }
                    Renderers.ApplyDynamics(phrase, result);
                    progress.Complete(phrase.phones.Length, info);
                    return result;
                }
            });
        }

        float[] Synthesize(RenderPhrase phrase) {
            var singer = (DeepVocalSinger)phrase.singer;
            var phones = phrase.phones;
            double t0 = phrase.positionMs - headMs;
            int total = (int)Math.Ceiling((headMs + phrase.durationMs + tailMs) / frameMs);
            var sources = phones.Select(p => Analyze(singer, p.phoneme, p.tone)).ToArray();
            // Consonant lead-in: marker 0 to marker 1.
            var starts = phones.Select((p, i) =>
                p.positionMs - Math.Min(headMs, sources[i].Marks[1] - sources[i].Marks[0])).ToArray();
            var weight = new double[total];
            var logSp = new double[total, bins];
            var ap = new double[total, bins];

            for (int i = 0; i < phones.Length; ++i) {
                var s = sources[i];
                bool joinPrev = i > 0 && phones[i].positionMs - phones[i - 1].endMs < 1;
                bool joinNext = i + 1 < phones.Length && phones[i + 1].positionMs - phones[i].endMs < 1;
                double end = joinNext ? starts[i + 1] + 40 : phones[i].endMs;
                double fadeIn = joinPrev ? 40 : 5, fadeOut = joinNext ? 40 : 30;
                double fixedLen = s.Marks[2] - s.Marks[0];
                double loop = Math.Max(frameMs, s.Marks[3] - s.Marks[2]);
                for (int t = 0; t < total; ++t) {
                    double u = t0 + t * frameMs - starts[i];
                    double left = end - (t0 + t * frameMs);
                    if (u < 0 || left <= 0) continue;
                    double w = Math.Min(1, Math.Min((u + frameMs) / fadeIn, left / fadeOut));
                    double src = s.Marks[0] + u;
                    if (u > fixedLen) {
                        // Sustain by going back and forth between markers 2 and 3.
                        double v = (u - fixedLen) % (2 * loop);
                        src = s.Marks[2] + (v < loop ? v : 2 * loop - v);
                    }
                    int f = Math.Clamp((int)(src / frameMs), 0, s.F0.Length - 1);
                    double voiced = s.F0[f] > 0 ? 1 : 0;
                    weight[t] += w;
                    for (int k = 0; k < bins; ++k) {
                        logSp[t, k] += w * Math.Log(Math.Max(1e-16, s.Sp.GetDouble(f, k)));
                        // Unvoiced source frames stay noise at the target pitch.
                        ap[t, k] += w * (voiced > 0 ? s.Ap.GetDouble(f, k) : 1);
                    }
                }
            }

            var f0 = new double[total];
            var sp = new double[total, bins];
            for (int t = 0; t < total; ++t) {
                double w = weight[t];
                int tick = phrase.timeAxis.MsPosToTickPos(t0 + t * frameMs) - (phrase.position - phrase.leading);
                int index = Math.Clamp(tick / 5, 0, phrase.pitches.Length - 1);
                f0[t] = w > 0 ? MusicMath.ToneToFreq(phrase.pitches[index] * 0.01) : 0;
                for (int k = 0; k < bins; ++k) {
                    sp[t, k] = w > 0 ? Math.Exp(logSp[t, k] / w) * Math.Min(1, w * w) : 1e-16;
                    ap[t, k] = w > 0 ? ap[t, k] / w : 1;
                }
            }
            double[] Flat(double v) => Enumerable.Repeat(v, total).ToArray();
            return Worldline.WorldSynthesis(f0, sp, false, bins, ap, false, fftSize, frameMs, fs,
                    Flat(0.5), Flat(0.5), Flat(0.5), Flat(1.0))
                .Select(x => (float)x).ToArray();
        }

        Source Analyze(DeepVocalSinger singer, string alias, int tone) {
            var bank = singer.Bank!;
            var pitch = tone < 66 ? "C4" : "C5";
            if (!bank.Has(alias, pitch)) pitch = pitch == "C4" ? "C5" : "C4";
            var key = (singer.Id, alias, pitch);
            if (analyzed.TryGetValue(key, out var cached)) return cached;
            var sample = bank.Read(alias, pitch);
            var f0 = Worldline.F0(sample.Audio, fs, frameMs, 0)
                ?? throw new InvalidDataException($"F0 analysis failed for {alias} {pitch}");
            var config = Worldline.InitAnalysisConfig(fs, (int)(fs * frameMs / 1000), fftSize);
            Worldline.WorldAnalysisF0In(ref config, sample.Audio, f0, out var sp, out var apOut);
            var marks = sample.Markers.Select(m => m * sample.Hop * 1000.0 / sample.SampleRate).ToArray();
            return analyzed[key] = new Source(sp, apOut, f0, marks);
        }

        public RenderPitchResult LoadRenderedPitch(RenderPhrase phrase) => null!;
        public UExpressionDescriptor[] GetSuggestedExpressions(USinger singer, URenderSettings settings) =>
            Array.Empty<UExpressionDescriptor>();
        public override string ToString() => Renderers.DEEPVOCAL;
    }
}

using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json.Nodes;
using System.Threading;
using System.Threading.Tasks;
using NAudio.Wave;
using OpenUtau.Core.Format;
using OpenUtau.Core.Render;
using OpenUtau.Core.Ustx;
using Serilog;

namespace OpenUtau.Core.CeVIO {
    /// <summary>
    /// Renders a phrase with the installed CeVIO AI song engine (via the out-of-process host).
    /// OpenUTAU++ owns the pitch: the full pitch curve (portamento, vibrato, PITD) is resampled onto the engine's
    /// 5 ms parameter frames and replaces the engine's own F0 for every voiced frame.
    /// </summary>
    public class CevioRenderer : IRenderer {
        /// <summary>Room before the first note for the consonant and the engine's breath.</summary>
        const double headMs = 700;
        /// <summary>Room for the release after the last note.</summary>
        const double tailMs = 600;
        const int pitchInterval = 5;   // ticks between samples of RenderPhrase curves
        /// <summary>The engine's parameter frame length.</summary>
        const double frameMs = 5.0;
        const int sampleRate = 44100;  // OpenUtau's internal rate; Wave.GetSamples resamples the engine's output

        static readonly HashSet<string> supportedExp = new HashSet<string> {
            Format.Ustx.DYN,
            Format.Ustx.PITD,
        };

        static readonly object lockObj = new object();

        public USingerType SingerType => USingerType.CeVIO;
        public bool SupportsRenderPitch => false;
        public bool SupportsPhonemeEnvelope => false;

        public bool SupportsExpression(UExpressionDescriptor descriptor) => supportedExp.Contains(descriptor.abbr);

        public RenderResult Layout(RenderPhrase phrase) {
            return new RenderResult() {
                leadingMs = headMs,
                positionMs = phrase.positionMs,
                estimatedLengthMs = headMs + phrase.durationMs + tailMs,
            };
        }

        public Task<RenderResult> Render(RenderPhrase phrase, Progress progress, int trackNo, CancellationTokenSource cancellation, bool isPreRender = false, RenderPhraseEvents? renderEvents = null) {
            return Task.Run(() => {
                lock (lockObj) {
                    if (cancellation.IsCancellationRequested) {
                        return new RenderResult();
                    }
                    var singer = phrase.singer as CevioSinger;
                    if (singer == null) {
                        return new RenderResult();
                    }
                    var result = Layout(phrase);
                    string progressInfo = $"Track {trackNo + 1}: {this} \"{string.Join(" ", phrase.notes.Select(n => n.lyric))}\"";
                    progress.Complete(0, progressInfo);

                    // The wave starts at the earliest note minus the head; OpenUtau expects it to start at phrase start minus head.
                    double firstNoteMs = phrase.notes.Length > 0 ? phrase.notes.Min(n => n.positionMs) : phrase.positionMs;
                    double partStartMs = Math.Min(firstNoteMs, phrase.positionMs) - headMs;
                    double trimMs = (phrase.positionMs - headMs) - partStartMs;

                    var wavPath = Path.Join(PathManager.Inst.CachePath, $"cvo2-{phrase.hash:x16}.wav");
                    phrase.AddCacheFile(wavPath);
                    if (!File.Exists(wavPath)) {
                        try {
                            InvokeHost(phrase, singer, partStartMs, wavPath);
                            PathManager.Inst.NotifyCacheFileWritten();
                        } catch (CevioException e) {
                            throw new MessageCustomizableException("CeVIO rendering failed.", e.Message, e);
                        }
                    } else {
                        PathManager.Inst.TouchCacheFile(wavPath);
                    }
                    if (cancellation.IsCancellationRequested) {
                        return new RenderResult();
                    }
                    try {
                        using (var waveStream = Wave.OpenFile(wavPath)) {
                            result.samples = Wave.GetSamples(waveStream.ToSampleProvider().ToMono(1, 0));
                        }
                    } catch (Exception e) {
                        Log.Error(e, "Failed to read the CeVIO render.");
                        File.Delete(wavPath);
                        throw new MessageCustomizableException("Failed to read the CeVIO render.", e.Message, e);
                    }
                    int trimSamples = (int)Math.Round(trimMs / 1000.0 * sampleRate);
                    if (trimSamples > 0) {
                        result.samples = trimSamples >= result.samples.Length
                            ? new float[0]
                            : result.samples.Skip(trimSamples).ToArray();
                    }
                    Renderers.ApplyDynamics(phrase, result);
                    progress.Complete(phrase.phones.Length, progressInfo);
                    return result;
                }
            });
        }

        class HostNote {
            public double PosMs, DurMs;
            public int Tone;
            public string Lyric = string.Empty;
            public double EndMs => PosMs + DurMs;
        }

        static bool IsRest(string lyric) {
            switch (lyric.ToLowerInvariant()) {
                case "": case "r": case "-": case "rest": case "pau": case "sil": return true;
                default: return false;
            }
        }

        static List<HostNote> BuildNotes(RenderPhrase phrase, double partStartMs, bool japanese) {
            var list = new List<HostNote>();
            foreach (var n in phrase.notes) {
                string lyric = (n.lyric ?? string.Empty).Trim();
                double pos = n.positionMs - partStartMs;
                if (n.extends >= 0 || lyric.StartsWith("+")) {
                    // Extender: lengthen the previous note when contiguous.
                    if (list.Count > 0 && Math.Abs(list[^1].EndMs - pos) < 2) {
                        list[^1].DurMs += n.durationMs;
                    }
                    continue;
                }
                if (IsRest(lyric)) {
                    continue;
                }
                // CeVIO has no per-note phoneme override here: "lyric[phonemes]" keeps only the lyric part.
                int open = lyric.IndexOf('[');
                if (open > 0 && lyric.EndsWith("]")) {
                    lyric = lyric.Substring(0, open).Trim();
                }
                // The Japanese engine wants kana: romaji lyrics ("ka", "sha", "kka", "n") are converted; kana pass through.
                if (japanese) {
                    lyric = RomajiToKana.Convert(lyric);
                }
                list.Add(new HostNote { PosMs = pos, DurMs = n.durationMs, Tone = n.tone, Lyric = lyric });
            }
            return list;
        }

        /// <summary>
        /// The phrase's pitch curve as MIDI note numbers on the engine's 5 ms frame grid starting at t = 0 (partStart).
        /// Frames outside the curve are null, which tells the host to keep the engine's own pitch there.
        /// </summary>
        static JsonArray? BuildPitchFrames(RenderPhrase phrase, double partStartMs, double lengthMs) {
            if (phrase.pitches == null || phrase.pitches.Length == 0) {
                return null;
            }
            int startTick = phrase.position - phrase.leading;
            int count = phrase.pitches.Length;
            var times = new double[count];
            for (int i = 0; i < count; i++) {
                times[i] = phrase.timeAxis.TickPosToMsPos(startTick + i * pitchInterval) - partStartMs;
            }
            int frames = (int)Math.Ceiling(lengthMs / frameMs) + 1;
            var arr = new JsonArray();
            int k = 0;
            for (int f = 0; f < frames; f++) {
                double t = f * frameMs;
                if (t < times[0] || t > times[count - 1]) {
                    arr.Add((JsonNode?)null);
                    continue;
                }
                while (k + 1 < count && times[k + 1] <= t) {
                    k++;
                }
                double cents;
                if (k + 1 < count && times[k + 1] > times[k]) {
                    double a = (t - times[k]) / (times[k + 1] - times[k]);
                    cents = phrase.pitches[k] + (phrase.pitches[k + 1] - phrase.pitches[k]) * a;
                } else {
                    cents = phrase.pitches[k];
                }
                if (double.IsNaN(cents) || double.IsInfinity(cents)) {
                    arr.Add((JsonNode?)null);
                } else {
                    arr.Add(Math.Round(cents / 100.0, 3));
                }
            }
            return arr;
        }

        void InvokeHost(RenderPhrase phrase, CevioSinger singer, double partStartMs, string wavPath) {
            var notes = BuildNotes(phrase, partStartMs, singer.Info.Language.StartsWith("ja"));
            if (notes.Count == 0) {
                // Nothing to sing (all rests): write silence so the cache entry is valid.
                Wave.WriteMono16Wav(wavPath, new float[(int)((headMs + phrase.durationMs + tailMs) / 1000.0 * sampleRate)]);
                return;
            }
            double endMs = Math.Max(notes.Max(n => n.EndMs), phrase.endMs - partStartMs);
            double lengthMs = endMs + tailMs;

            var req = new JsonObject {
                ["cmd"] = "render",
                ["voice"] = singer.Info.Id,
                ["lengthMs"] = lengthMs,
                ["out"] = wavPath,
                ["notes"] = new JsonArray(notes.Select(n => (JsonNode)new JsonObject {
                    ["posMs"] = n.PosMs,
                    ["durMs"] = n.DurMs,
                    ["tone"] = n.Tone,
                    ["lyric"] = n.Lyric,
                }).ToArray()),
                ["pitchMidi"] = BuildPitchFrames(phrase, partStartMs, lengthMs),
            };
            var reply = CevioHostClient.Inst.Send(req, TimeSpan.FromSeconds(240));
            Log.Debug($"[cevio] {reply["info"]}");
            if (reply["path"] == null || !File.Exists(wavPath)) {
                throw new CevioException("The engine returned no audio. Check that the voice is installed and licensed.");
            }
            double wavMs = reply["wavMs"]?.GetValue<double>() ?? 0;
            if (wavMs > 0 && Math.Abs(wavMs - lengthMs) > 50 + lengthMs * 0.05) {
                Log.Warning($"CeVIO render length {wavMs:0}ms differs from the requested {lengthMs:0}ms.");
            }
        }

        public UExpressionDescriptor[] GetSuggestedExpressions(USinger singer, URenderSettings renderSettings) {
            return Array.Empty<UExpressionDescriptor>();
        }

        public RenderPitchResult LoadRenderedPitch(RenderPhrase phrase) => null!;

        public override string ToString() => Renderers.CEVIO;
    }
}

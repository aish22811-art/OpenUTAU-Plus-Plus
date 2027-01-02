using System;
using System.Collections.Concurrent;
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

namespace OpenUtau.Core.VOCALOID345 {
    /// <summary>Renders VOCALOID3/4/5 .ddi/.ddb voicebanks via the bundled Rust DSE4 engine (openv4_native.dll).</summary>
    public class VOCALOID345Renderer : IRenderer {
        const double headMs = 500, tailMs = 500;
        const int EngineVersion = 5;
        const int pitchInterval = 5;
        const int sampleRate = 44100;
        const double blockSec = 256.0 / sampleRate;
        const double blockMs = blockSec * 1000.0;

        static readonly ConcurrentDictionary<string, HashSet<string>> phonemeCache =
            new ConcurrentDictionary<string, HashSet<string>>(StringComparer.OrdinalIgnoreCase);

        static readonly HashSet<string> supportedExp = new HashSet<string> {
            Format.Ustx.DYN,
            Format.Ustx.PITD,
            Format.Ustx.VEL,
            Format.Ustx.ATK,
            Format.Ustx.DEC,
            Format.Ustx.OPE,
            Format.Ustx.GENC,
            Format.Ustx.BRIC,
            Format.Ustx.CLRC,
        };

        public USingerType SingerType => USingerType.VOCALOID345;
        public bool SupportsRenderPitch => false;
        public bool SupportsPhonemeEnvelope => false;

        public bool SupportsExpression(UExpressionDescriptor descriptor) =>
            descriptor.abbr != null && supportedExp.Contains(descriptor.abbr);

        public RenderResult Layout(RenderPhrase phrase) => new RenderResult {
            leadingMs = headMs,
            positionMs = phrase.positionMs,
            estimatedLengthMs = headMs + phrase.durationMs + tailMs,
        };

        public Task<RenderResult> Render(RenderPhrase phrase, Progress progress, int trackNo,
            CancellationTokenSource cancellation, bool isPreRender = false, RenderPhraseEvents? renderEvents = null) {
            return Task.Run(() => {
                if (cancellation.IsCancellationRequested || phrase.singer is not VOCALOID345Singer singer) {
                    return new RenderResult();
                }
                var result = Layout(phrase);
                string info = $"Track {trackNo + 1}: {this} \"{string.Join(" ", phrase.notes.Select(n => n.lyric))}\"";
                progress.Complete(0, info);
                long stamp = File.GetLastWriteTimeUtc(singer.Ddi).Ticks;
                var wavPath = Path.Join(PathManager.Inst.CachePath, $"v345-{EngineVersion}-{phrase.hash:x16}-{stamp:x}.wav");
                phrase.AddCacheFile(wavPath);
                lock (Renderers.GetCacheLock(wavPath)) {
                    if (File.Exists(wavPath)) {
                        PathManager.Inst.TouchCacheFile(wavPath);
                        using var stream = Wave.OpenFile(wavPath);
                        result.samples = Wave.GetSamples(stream.ToSampleProvider().ToMono(1, 0));
                    } else {
                        try {
                            result.samples = Synthesize(phrase, singer);
                        } catch (Exception e) when (e is InvalidDataException or DllNotFoundException
                            or EntryPointNotFoundException or BadImageFormatException) {
                            throw new MessageCustomizableException("VOCALOID345 rendering failed.", e.Message, e);
                        }
                        Wave.WriteMono16Wav(wavPath, result.samples);
                        PathManager.Inst.NotifyCacheFileWritten();
                    }
                }
                Renderers.ApplyDynamics(phrase, result);
                progress.Complete(Math.Max(1, phrase.phones.Length), info);
                return result;
            });
        }

        static HashSet<string> GetBankPhonemes(string ddiPath) {
            string key = $"{ddiPath}|{File.GetLastWriteTimeUtc(ddiPath).Ticks}";
            return phonemeCache.GetOrAdd(key, _ => OpenV4Native.ListPhonemes(ddiPath));
        }

        static float[]? SampleBlockCurve(RenderPhrase phrase, double startMs, int totalBlocks,
            string abbr, float defaultVal, Func<float, float> map) {
            var match = phrase.curves?.FirstOrDefault(c => string.Equals(c.Item1, abbr, StringComparison.OrdinalIgnoreCase));
            if (match?.Item2 == null || match.Item2.Length == 0) {
                return null;
            }
            var data = match.Item2;
            var outCurve = new float[totalBlocks];
            int t0Tick = phrase.position - phrase.leading;
            for (int b = 0; b < totalBlocks; b++) {
                int tick = phrase.timeAxis.MsPosToTickPos(startMs + b * blockMs) - t0Tick;
                int idx = Math.Clamp(tick / pitchInterval, 0, data.Length - 1);
                float v = float.IsFinite(data[idx]) ? data[idx] : defaultVal;
                outCurve[b] = map(v);
            }
            return outCurve;
        }

        static float[] Synthesize(RenderPhrase phrase, VOCALOID345Singer singer) {
            string ddbPath = Path.ChangeExtension(singer.Ddi, ".ddb");
            if (!File.Exists(ddbPath)) {
                throw new InvalidDataException($"Matching .ddb file not found for {singer.Ddi}");
            }
            double startMs = phrase.positionMs - headMs;
            int totalBlocks = (int)Math.Ceiling((headMs + phrase.durationMs + tailMs) / blockMs);
            var available = GetBankPhonemes(singer.Ddi);

            var notes = new JsonArray();
            JsonObject? prevNoteObj = null;
            double prevEndMs = double.NegativeInfinity;
            foreach (var n in phrase.notes) {
                string raw = (n.lyric ?? string.Empty).Trim();
                var (lyric, hint) = PhonemeHints.Split(raw);
                double noteStartMs = Math.Max(0, n.positionMs - startMs);
                double noteEndMs = Math.Max(noteStartMs + blockMs, n.endMs - startMs);

                // Extend previous note when tied/sustained with "-", "+~", or note.extends.
                bool isExtender = n.extends >= 0 || lyric == "-" || lyric.StartsWith("+");
                if (isExtender) {
                    if (prevNoteObj != null && noteStartMs - prevEndMs <= 4.0) {
                        prevNoteObj["end_ms"] = noteEndMs;
                        prevEndMs = noteEndMs;
                    }
                    continue;
                }
                if (string.IsNullOrWhiteSpace(lyric)
                    || lyric.Equals("r", StringComparison.OrdinalIgnoreCase)
                    || lyric.Equals("rest", StringComparison.OrdinalIgnoreCase)
                    || lyric.Equals("pau", StringComparison.OrdinalIgnoreCase)
                    || lyric.Equals("sil", StringComparison.OrdinalIgnoreCase)) {
                    continue;
                }
                List<string> phones;
                if (!string.IsNullOrEmpty(hint)) {
                    phones = hint.Split(new[] { ' ', '\t' }, StringSplitOptions.RemoveEmptyEntries).ToList();
                } else {
                    phones = VOCALOID345G2p.Guess(lyric, s => available.Contains(s))?.ToList() ?? new List<string>();
                }
                if (phones.Count == 0) {
                    continue;
                }
                // Enforce strict monophony so consecutive notes don't overlap.
                if (prevNoteObj != null && prevEndMs > noteStartMs) {
                    prevNoteObj["end_ms"] = noteStartMs;
                }

                // Read per-note velocity / attack / decay / opening from phone expressions when available.
                float vel = 100f;
                var phone = phrase.phones.FirstOrDefault(p => p.noteIndex == n.noteIndex);
                if (phone != null) {
                    vel = phone.velocity;
                }
                byte v4Vel = (byte)Math.Clamp((int)Math.Round(vel * 64.0 / 100.0), 0, 127);

                var noteObj = new JsonObject {
                    ["start_ms"] = noteStartMs,
                    ["end_ms"] = noteEndMs,
                    ["midi"] = Math.Clamp((int)Math.Round(n.adjustedTone), 0, 127),
                    ["velocity"] = v4Vel,
                    ["phonemes"] = new JsonArray(phones.Select(p => (JsonNode)p).ToArray()),
                };
                if (phone?.drivenExpressions != null) {
                    if (phone.drivenExpressions.TryGetValue(Format.Ustx.ATK, out float atk)) {
                        noteObj["accent"] = atk;
                    }
                    if (phone.drivenExpressions.TryGetValue(Format.Ustx.DEC, out float dec)) {
                        noteObj["decay"] = dec;
                    }
                    if (phone.drivenExpressions.TryGetValue(Format.Ustx.OPE, out float ope)) {
                        noteObj["opening"] = ope;
                    }
                }
                notes.Add(noteObj);
                prevNoteObj = noteObj;
                prevEndMs = noteEndMs;
            }

            if (notes.Count == 0) {
                return new float[Math.Max(1, totalBlocks * 256)];
            }

            var req = new JsonObject {
                ["ddi_path"] = singer.Ddi,
                ["ddb_path"] = ddbPath,
                ["total_blocks"] = totalBlocks,
                ["notes"] = notes,
            };

            // Send ONLY user pitch deviation (PITD) so DSE4 generates natural transitions & portamento.
            if (phrase.pitches != null && phrase.pitchesBeforeDeviation != null
                && phrase.pitches.Length > 0 && phrase.pitches.Length == phrase.pitchesBeforeDeviation.Length) {
                bool hasDelta = false;
                var deltaCurve = new JsonArray();
                int t0Tick = phrase.position - phrase.leading;
                for (int b = 0; b < totalBlocks; b++) {
                    int tick = phrase.timeAxis.MsPosToTickPos(startMs + b * blockMs) - t0Tick;
                    int idx = Math.Clamp(tick / pitchInterval, 0, phrase.pitches.Length - 1);
                    float d = phrase.pitches[idx] - phrase.pitchesBeforeDeviation[idx];
                    if (!float.IsFinite(d)) {
                        d = 0f;
                    }
                    if (Math.Abs(d) > 0.5f) {
                        hasDelta = true;
                    }
                    deltaCurve.Add(d);
                }
                if (hasDelta) {
                    req["pitch_delta_curve"] = deltaCurve;
                }
            }

            // DSE4 dyn_curve shapes timbre/brightness around neutral 0.5 (volume is handled by ApplyDynamics).
            var gCurve = SampleBlockCurve(phrase, startMs, totalBlocks, Format.Ustx.GENC, 0f, v => Math.Clamp((v + 100f) / 200f, 0f, 1f));
            if (gCurve != null) {
                req["g_curve"] = new JsonArray(gCurve.Select(v => (JsonNode)v).ToArray());
            }
            var cCurve = SampleBlockCurve(phrase, startMs, totalBlocks, Format.Ustx.CLRC, 0f, v => Math.Clamp((v + 100f) / 200f, 0f, 1f));
            if (cCurve != null) {
                req["c_curve"] = new JsonArray(cCurve.Select(v => (JsonNode)v).ToArray());
            }
            var rCurve = SampleBlockCurve(phrase, startMs, totalBlocks, Format.Ustx.BRIC, 0f, v => Math.Clamp((v + 100f) / 200f, 0f, 1f));
            if (rCurve != null) {
                req["r_curve"] = new JsonArray(rCurve.Select(v => (JsonNode)v).ToArray());
            }

            var samples = OpenV4Native.Render(req.ToJsonString());
            return samples.Select(s => Math.Clamp(s, -1f, 1f)).ToArray();
        }

        public UExpressionDescriptor[] GetSuggestedExpressions(USinger singer, URenderSettings renderSettings) =>
            new[] {
                new UExpressionDescriptor("opening (curve)", Format.Ustx.OPE, 0, 127, 127) { type = UExpressionType.Curve },
                new UExpressionDescriptor("brightness (curve)", Format.Ustx.BRIC, -100, 100, 0) { type = UExpressionType.Curve },
                new UExpressionDescriptor("clearness (curve)", Format.Ustx.CLRC, -100, 100, 0) { type = UExpressionType.Curve },
            };

        public RenderPitchResult LoadRenderedPitch(RenderPhrase phrase) => null!;

        public override string ToString() => Renderers.VOCALOID345;
    }
}

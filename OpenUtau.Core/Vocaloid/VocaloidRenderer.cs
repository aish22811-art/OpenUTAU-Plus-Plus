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

namespace OpenUtau.Core.Vocaloid {
    /// <summary>
    /// Renders a phrase with the installed VOCALOID engine (via the out-of-process host).
    /// OpenUtau++ owns the pitch curve: the engine's own bend/portamento is switched off and the full OpenUtau
    /// pitch (portamento, vibrato, PITD) is sent as the engine's pitch-bend controller.
    /// </summary>
    public class VocaloidRenderer : IRenderer {
        /// <summary>Silence before the first note; the engine places the consonant before the note start.</summary>
        const double headMs = 100;
        /// <summary>Room for the release after the last note.</summary>
        const double tailMs = 600;
        const int pitchInterval = 5; // ticks between samples of RenderPhrase curves
        const int sampleRate = 44100;

        public const string BRI = "vbri";
        public const string CLE = "vcle";

        static readonly HashSet<string> supportedExp = new HashSet<string> {
            Format.Ustx.DYN,
            Format.Ustx.PITD,
            Format.Ustx.BREC,
            BRI,
            CLE,
        };

        static readonly object lockObj = new object();

        public USingerType SingerType => USingerType.Vocaloid;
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
                    var singer = phrase.singer as VocaloidSinger;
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

                    var wavPath = Path.Join(PathManager.Inst.CachePath, $"voc-{phrase.hash:x16}.wav");
                    phrase.AddCacheFile(wavPath);
                    if (!File.Exists(wavPath)) {
                        try {
                            InvokeHost(phrase, singer, partStartMs, wavPath);
                        } catch (VocaloidException e) {
                            throw new MessageCustomizableException("VOCALOID rendering failed.", e.Message, e);
                        }
                    }
                    if (cancellation.IsCancellationRequested) {
                        return new RenderResult();
                    }
                    try {
                        using (var waveStream = Wave.OpenFile(wavPath)) {
                            result.samples = Wave.GetSamples(waveStream.ToSampleProvider().ToMono(1, 0));
                        }
                    } catch (Exception e) {
                        Log.Error(e, "Failed to read the VOCALOID render.");
                        File.Delete(wavPath);
                        throw new MessageCustomizableException("Failed to read the VOCALOID render.", e.Message, e);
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
            public string? Phonemes;
            public double EndMs => PosMs + DurMs;
        }

        static bool IsRest(string lyric) {
            switch (lyric.ToLowerInvariant()) {
                case "": case "r": case "-": case "rest": case "pau": case "sil": return true;
                default: return false;
            }
        }

        static List<HostNote> BuildNotes(RenderPhrase phrase, double partStartMs) {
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
                string? phonemes = null;
                int open = lyric.IndexOf('[');
                if (open > 0 && lyric.EndsWith("]")) {
                    phonemes = lyric.Substring(open + 1, lyric.Length - open - 2).Trim();
                    lyric = lyric.Substring(0, open);
                }
                list.Add(new HostNote { PosMs = pos, DurMs = n.durationMs, Tone = n.tone, Lyric = lyric, Phonemes = phonemes });
            }
            return list;
        }

        static JsonArray Points(RenderPhrase phrase, double partStartMs, float[] curve, Func<float, double> convert) {
            var arr = new JsonArray();
            int startTick = phrase.position - phrase.leading;
            for (int i = 0; i < curve.Length; i++) {
                double ms = phrase.timeAxis.TickPosToMsPos(startTick + i * pitchInterval) - partStartMs;
                if (ms < 0) {
                    continue;
                }
                arr.Add(new JsonArray(ms, convert(curve[i])));
            }
            return arr;
        }

        void InvokeHost(RenderPhrase phrase, VocaloidSinger singer, double partStartMs, string wavPath) {
            var notes = BuildNotes(phrase, partStartMs);
            if (notes.Count == 0) {
                // Nothing to sing (all rests): write silence so the cache entry is valid.
                Wave.WriteMono16Wav(wavPath, new float[(int)((headMs + phrase.durationMs + tailMs) / 1000.0 * sampleRate)]);
                return;
            }
            double endMs = Math.Max(notes.Max(n => n.EndMs), phrase.endMs - partStartMs);
            double lengthMs = endMs + tailMs;

            var controllers = new JsonObject();

            // Pitch: full OpenUtau curve minus the host note's tone, as the engine's pitch-bend controller.
            if (phrase.pitches != null && phrase.pitches.Length > 0) {
                int k = 0;
                double maxAbs = 0;
                var deltas = new double[phrase.pitches.Length];
                var times = new double[phrase.pitches.Length];
                int startTick = phrase.position - phrase.leading;
                for (int i = 0; i < phrase.pitches.Length; i++) {
                    double ms = phrase.timeAxis.TickPosToMsPos(startTick + i * pitchInterval) - partStartMs;
                    while (k + 1 < notes.Count && notes[k + 1].PosMs <= ms) {
                        k++;
                    }
                    times[i] = ms;
                    deltas[i] = phrase.pitches[i] / 100.0 - notes[k].Tone;
                    maxAbs = Math.Max(maxAbs, Math.Abs(deltas[i]));
                }
                int pbs = maxAbs <= 12 ? 12 : 24; // semitones of pitch-bend range (engine max is 24)
                var pit = new JsonArray();
                for (int i = 0; i < deltas.Length; i++) {
                    if (times[i] < 0) {
                        continue;
                    }
                    double v = Math.Clamp(Math.Round(deltas[i] / pbs * 8192), -8192, 8191);
                    pit.Add(new JsonArray(times[i], v));
                }
                controllers["PitchBendSens"] = new JsonArray(new JsonArray(0.0, pbs));
                controllers["PitchBend"] = pit;
            }

            // Breathiness: OpenUtau's BREC is -100..100 around neutral; the engine's is 0..127 (0 = none).
            if (phrase.breathiness != null && phrase.breathiness.Any(v => v > 0)) {
                controllers["Breathiness"] = Points(phrase, partStartMs, phrase.breathiness, v => Math.Clamp(v, 0, 100) * 1.27);
            }
            foreach (var (abbr, engineName) in new[] { (BRI, "Brightness"), (CLE, "Clearness") }) {
                var curve = phrase.curves?.FirstOrDefault(c => c.Item1 == abbr);
                if (curve != null) {
                    controllers[engineName] = Points(phrase, partStartMs, curve.Item2, v => Math.Clamp(v, 0, 127));
                }
            }

            var req = new JsonObject {
                ["cmd"] = "render",
                ["compId"] = singer.Info.CompId,
                ["langId"] = singer.LangId,
                ["lengthMs"] = lengthMs,
                ["out"] = wavPath,
                ["flatNotes"] = true,
                ["notes"] = new JsonArray(notes.Select(n => (JsonNode)new JsonObject {
                    ["posMs"] = n.PosMs,
                    ["durMs"] = n.DurMs,
                    ["tone"] = n.Tone,
                    ["lyric"] = n.Lyric,
                    ["phonemes"] = n.Phonemes,
                    ["velocity"] = 64,
                }).ToArray()),
                ["controllers"] = controllers,
            };
            var reply = VocaloidHostClient.Inst.Send(req, TimeSpan.FromSeconds(120));
            foreach (var line in reply["diag"]?.AsArray() ?? new JsonArray()) {
                Log.Debug($"[vocaloid] {line}");
            }
            if (reply["path"] == null || !File.Exists(wavPath)) {
                throw new VocaloidException($"The engine returned '{reply["result"]}' and no audio. Check that the voicebank is licensed and available.");
            }
            double wavMs = reply["wavMs"]?.GetValue<double>() ?? 0;
            if (wavMs > 0 && Math.Abs(wavMs - lengthMs) > 50 + lengthMs * 0.05) {
                Log.Warning($"VOCALOID render length {wavMs:0}ms differs from the requested {lengthMs:0}ms; the engine tempo may not be 120 BPM.");
            }
        }

        public UExpressionDescriptor[] GetSuggestedExpressions(USinger singer, URenderSettings renderSettings) {
            return new[] {
                new UExpressionDescriptor {
                    name = "brightness (curve)", abbr = BRI, type = UExpressionType.Curve,
                    min = 0, max = 127, defaultValue = 64, isFlag = false,
                },
                new UExpressionDescriptor {
                    name = "clearness (curve)", abbr = CLE, type = UExpressionType.Curve,
                    min = 0, max = 127, defaultValue = 64, isFlag = false,
                },
            };
        }

        public RenderPitchResult LoadRenderedPitch(RenderPhrase phrase) => null!;

        public override string ToString() => Renderers.VOCALOID;
    }
}

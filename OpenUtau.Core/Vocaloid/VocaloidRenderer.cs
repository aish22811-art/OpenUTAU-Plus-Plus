using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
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
        const double baseHeadMs = 100;
        /// <summary>With automatic breath on, the engine needs a rest before the first note to place the breath in.</summary>
        const double breathHeadMs = 700;
        /// <summary>Room for the release after the last note.</summary>
        const double tailMs = 600;
        const int pitchInterval = 5; // ticks between samples of RenderPhrase curves
        const int sampleRate = 44100;

        public const string BRI = "vbri";
        public const string CLE = "vcle";
        /// <summary>Per-note Opening (OPE, 0..127); the curve is sampled at each note's start.</summary>
        public const string OPE = "vope";
        /// <summary>Automatic breath: off / rarely / sometimes / often (the engine's own breath insertion).</summary>
        public const string BRM = "vbrm";
        /// <summary>Breath sound: female / male.</summary>
        public const string BRT = "vbrt";

        static readonly HashSet<string> supportedExp = new HashSet<string> {
            Format.Ustx.DYN,
            Format.Ustx.PITD,
            Format.Ustx.BREC,
            Format.Ustx.CLR,   // voice color: switches to another bank of the same cross-synthesis group
            Format.Ustx.CLRY,  // voice color y: the cross-synthesis (XSY) partner bank
            Format.Ustx.XSY,   // cross synthesis -> engine XSynth controller
            Format.Ustx.GRWC,  // growl -> engine Growl controller
            BRI,
            CLE,
            OPE,
            BRM,
            BRT,
        };

        static readonly object lockObj = new object();

        public USingerType SingerType => USingerType.Vocaloid;
        public bool SupportsRenderPitch => false;
        public bool SupportsPhonemeEnvelope => false;

        public bool SupportsExpression(UExpressionDescriptor descriptor) => supportedExp.Contains(descriptor.abbr);

        public RenderResult Layout(RenderPhrase phrase) {
            return new RenderResult() {
                leadingMs = HeadMs(phrase),
                positionMs = phrase.positionMs,
                estimatedLengthMs = HeadMs(phrase) + phrase.durationMs + tailMs,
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
                    double partStartMs = Math.Min(firstNoteMs, phrase.positionMs) - HeadMs(phrase);
                    double trimMs = (phrase.positionMs - HeadMs(phrase)) - partStartMs;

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

        /// <summary>The phrase's option flag for an options expression (the first phone that carries it wins).</summary>
        static string? FlagOf(RenderPhrase phrase, string abbr) {
            return phrase.phones?
                .SelectMany(p => p.flags ?? Array.Empty<Tuple<string, int?, string>>())
                .FirstOrDefault(f => f.Item3 == abbr)?.Item1;
        }

        static string BreathMode(RenderPhrase phrase) => FlagOf(phrase, BRM) ?? "off";
        static string BreathType(RenderPhrase phrase) => FlagOf(phrase, BRT) ?? "female";
        static double HeadMs(RenderPhrase phrase) => BreathMode(phrase) == "off" ? baseHeadMs : breathHeadMs;

        // Per-note language: a lyric may start with "en:", "ja:", "ko:", "es:" or "zh:" (also jp, kr, sp, cn).
        static readonly Regex langPrefix = new Regex(@"^(ja|jp|en|ko|kr|es|sp|zh|cn)\s*[:：]\s*", RegexOptions.IgnoreCase);

        static int LangIdOf(string code) {
            switch (code.ToLowerInvariant()) {
                case "en": return 1;
                case "ko": case "kr": return 2;
                case "es": case "sp": return 3;
                case "zh": case "cn": return 4;
                default: return 0; // ja / jp
            }
        }

        class HostNote {
            public double PosMs, DurMs;
            public int Tone;
            public string Lyric = string.Empty;
            public string? Phonemes;
            public int? LangId;
            public int? Opening;
            public double EndMs => PosMs + DurMs;
        }

        static bool IsRest(string lyric) {
            switch (lyric.ToLowerInvariant()) {
                case "": case "r": case "-": case "rest": case "pau": case "sil": return true;
                default: return false;
            }
        }

        /// <summary>Value of a sampled curve at an absolute time (first sample at or after it).</summary>
        static float ValueAtMs(RenderPhrase phrase, double partStartMs, float[] curve, double ms) {
            int startTick = phrase.position - phrase.leading;
            for (int i = 0; i < curve.Length; i++) {
                double t = phrase.timeAxis.TickPosToMsPos(startTick + i * pitchInterval) - partStartMs;
                if (t >= ms) {
                    return curve[i];
                }
            }
            return curve.Length > 0 ? curve[^1] : 0;
        }

        static List<HostNote> BuildNotes(RenderPhrase phrase, double partStartMs) {
            var list = new List<HostNote>();
            var openingCurve = phrase.curves?.FirstOrDefault(c => c.Item1 == OPE)?.Item2;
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
                int? langOverride = null;
                var langMatch = langPrefix.Match(lyric);
                if (langMatch.Success) {
                    langOverride = LangIdOf(langMatch.Groups[1].Value);
                    lyric = lyric.Substring(langMatch.Length).Trim();
                }
                string? phonemes = null;
                int open = lyric.IndexOf('[');
                if (open > 0 && lyric.EndsWith("]")) {
                    phonemes = lyric.Substring(open + 1, lyric.Length - open - 2).Trim();
                    lyric = lyric.Substring(0, open);
                }
                int? opening = null;
                if (openingCurve != null && openingCurve.Length > 0) {
                    opening = (int)Math.Round(Math.Clamp(ValueAtMs(phrase, partStartMs, openingCurve, pos), 0, 127));
                }
                list.Add(new HostNote { PosMs = pos, DurMs = n.durationMs, Tone = n.tone, Lyric = lyric, Phonemes = phonemes, LangId = langOverride, Opening = opening });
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
                Wave.WriteMono16Wav(wavPath, new float[(int)((HeadMs(phrase) + phrase.durationMs + tailMs) / 1000.0 * sampleRate)]);
                return;
            }
            double endMs = Math.Max(notes.Max(n => n.EndMs), phrase.endMs - partStartMs);
            double lengthMs = endMs + tailMs;

            var controllers = new JsonObject();
            var breath = new JsonObject { ["mode"] = BreathMode(phrase), ["type"] = BreathType(phrase) };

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
            // Growl: OpenUtau's GRWC is 0..100; the engine's is 0..127.
            var growl = phrase.curves?.FirstOrDefault(c => c.Item1 == Format.Ustx.GRWC);
            if (growl != null && growl.Item2.Any(v => v > 0)) {
                controllers["Growl"] = Points(phrase, partStartMs, growl.Item2, v => Math.Clamp(v, 0, 100) * 1.27);
            }

            // Voices. The singer is the primary bank. A non-blank "voice color" switches to another bank of the same
            // cross-synthesis group, and "voice color y" (with XSY) names the partner the engine blends toward.
            // The color's suffix carries the bank's CompID (see VocaloidSinger). Per phrase, the first one set wins.
            var phones = phrase.phones ?? Array.Empty<RenderPhone>();
            string primary = phones.Select(p => p.suffix).FirstOrDefault(s => !string.IsNullOrEmpty(s)) ?? singer.Info.CompId;
            string? secondary = phones.Select(p => p.suffix2).FirstOrDefault(s => !string.IsNullOrEmpty(s));
            bool xsyUsed = phrase.xsy != null && phrase.xsy.Any(v => v > 0);
            if (secondary == primary || !xsyUsed) {
                secondary = null;
            }
            if (secondary != null) {
                // 0 = only the primary voice, 127 = only the partner.
                controllers["XSynth"] = Points(phrase, partStartMs, phrase.xsy!, v => Math.Clamp(v, 0, 100) * 1.27);
            }

            foreach (var (abbr, engineName) in new[] { (BRI, "Brightness"), (CLE, "Clearness") }) {
                var curve = phrase.curves?.FirstOrDefault(c => c.Item1 == abbr);
                if (curve != null) {
                    controllers[engineName] = Points(phrase, partStartMs, curve.Item2, v => Math.Clamp(v, 0, 127));
                }
            }

            var req = new JsonObject {
                ["cmd"] = "render",
                ["compId"] = primary,
                ["secondaryCompId"] = secondary,
                ["breath"] = breath,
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
                    ["opening"] = n.Opening,
                    ["langId"] = n.LangId,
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
                new UExpressionDescriptor {
                    name = "opening (curve)", abbr = OPE, type = UExpressionType.Curve,
                    min = 0, max = 127, defaultValue = 127, isFlag = false,
                },
                // Options flags reach the renderer through RenderPhone.flags (the option text, abbr).
                new UExpressionDescriptor("auto breath", BRM, true, new[] { "off", "rarely", "sometimes", "often" }),
                new UExpressionDescriptor("breath type", BRT, true, new[] { "female", "male" }),
            };
        }

        public RenderPitchResult LoadRenderedPitch(RenderPhrase phrase) => null!;

        public override string ToString() => Renderers.VOCALOID;
    }
}

using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using NAudio.Wave;
using NAudio.Wave.SampleProviders;
using OpenUtau.Core.Format;
using OpenUtau.Core.Render;
using OpenUtau.Core.Ustx;

namespace OpenUtau.Core.SynthV {
    /// <summary>Shared phrase rendering, disk caching, vocal modes, and AI pitch loading for RynthVX.</summary>
    public abstract class SynthVRenderer : IRenderer {
        protected const int sampleRate = 44100;
        const int pitchInterval = 5;
        const int EngineVersion = 7;
        /// <summary>
        /// Pre-roll before the first note (matching RynthVX's internal 0.5s context)
        /// so pre-note consonants like 'd' in "doki" or 's' in "suki" are not clipped.
        /// </summary>
        public const double PreRollMs = 500.0;
        const double PhraseHeadPadMs = 180.0;
        const double PhraseTailPadMs = 120.0;
        const string MouthOpeningAbbr = "opec";
        static readonly Regex langPrefix = new Regex(
            @"^(ja|jp|en|zh|cn|ko|es|fr|de|it|pt|vi|yue)\s*[:：]\s*",
            RegexOptions.IgnoreCase);

        public const string VocalModePrefix = "vm_";
        public const string VocalModePitchPrefix = "vmc_pitch_";
        public const string VocalModeTimbrePrefix = "vmc_timbre_";
        public const string VocalModePronunPrefix = "vmc_pronun_";

        static string NormalizeModeKey(string modeName) =>
            Regex.Replace(modeName.Trim().ToLowerInvariant(), @"[^a-z0-9]+", "_").Trim('_');

        public static string VocalModeAbbr(string modeName) => VocalModePrefix + NormalizeModeKey(modeName);
        public static string VocalModePitchAbbr(string modeName) => VocalModePitchPrefix + NormalizeModeKey(modeName);
        public static string VocalModeTimbreAbbr(string modeName) => VocalModeTimbrePrefix + NormalizeModeKey(modeName);
        public static string VocalModePronunAbbr(string modeName) => VocalModePronunPrefix + NormalizeModeKey(modeName);

        public abstract USingerType SingerType { get; }
        public abstract string Dll { get; }
        public bool SupportsRenderPitch => true;
        public bool SupportsPhonemeEnvelope => false;
        public bool SupportsExpression(UExpressionDescriptor descriptor) =>
            descriptor.abbr == Format.Ustx.DYN
            || descriptor.abbr == Format.Ustx.PITD
            || descriptor.abbr == Format.Ustx.GENC
            || descriptor.abbr == Format.Ustx.BREC
            || descriptor.abbr == Format.Ustx.TENC
            || descriptor.abbr == Format.Ustx.VOIC
            || descriptor.abbr == Format.Ustx.SHFC
            || (SingerType == USingerType.SynthV2 && string.Equals(descriptor.abbr, MouthOpeningAbbr, StringComparison.OrdinalIgnoreCase))
            || (descriptor.abbr != null && descriptor.abbr.StartsWith(VocalModePrefix, StringComparison.OrdinalIgnoreCase))
            || (SingerType == USingerType.SynthV2 && descriptor.abbr != null && (
                descriptor.abbr.StartsWith(VocalModePitchPrefix, StringComparison.OrdinalIgnoreCase)
                || descriptor.abbr.StartsWith(VocalModeTimbrePrefix, StringComparison.OrdinalIgnoreCase)
                || descriptor.abbr.StartsWith(VocalModePronunPrefix, StringComparison.OrdinalIgnoreCase)));

        internal static int GetPreRollTicks(RenderPhrase phrase) {
            int preRollTicks = Math.Max(0, -phrase.timeAxis.MsToTickAt(-PreRollMs, phrase.position));
            return Math.Max(phrase.leading, preRollTicks);
        }

        public (double HeadMs, double TailMs) PhrasePadding(USinger singer, IEnumerable<UPhoneme> phonemes)
            => singer is SynthVSinger ? (PhraseHeadPadMs, PhraseTailPadMs) : (0, 0);

        public RenderResult Layout(RenderPhrase phrase) {
            int preRollTicks = GetPreRollTicks(phrase);
            double t0Ms = phrase.timeAxis.TickPosToMsPos(phrase.position - preRollTicks);
            double leadingMs = Math.Max(0, phrase.positionMs - t0Ms);
            return new RenderResult {
                leadingMs = leadingMs,
                positionMs = phrase.positionMs,
                estimatedLengthMs = leadingMs + phrase.durationMs + 200,
            };
        }

        public virtual JsonObject BuildRequest(RenderPhrase phrase) {
            if (phrase.singer is not SynthVSinger singer) {
                throw new InvalidDataException("This renderer requires a SynthV singer.");
            }
            int preRollTicks = GetPreRollTicks(phrase);
            int t0Tick = phrase.position - preRollTicks;
            int curveOffsetTicks = (phrase.position - phrase.leading) - t0Tick;
            double t0Ms = phrase.timeAxis.TickPosToMsPos(t0Tick);
            var tempos = new JsonArray();
            foreach (var tempo in phrase.timeAxis.TemposBetweenTicks(t0Tick, phrase.end + 1)) {
                tempos.Add(new JsonArray((long)tempo.position, tempo.bpm));
            }
            if (tempos.Count == 0) {
                tempos.Add(new JsonArray((long)t0Tick, 120.0));
            }
            var req = new JsonObject {
                ["action"] = "render",
                ["voice_path"] = singer.VoicePath,
                ["sample_rate"] = sampleRate,
                ["t0_tick"] = t0Tick,
                ["phrase_position_tick"] = phrase.position,
                ["total_seconds"] = Math.Max(0.1, (phrase.endMs - t0Ms) / 1000.0 + 0.5),
                ["tempo"] = tempos,
                ["notes"] = BuildVocalNotes(phrase, t0Ms),
            };
            var durationDirs = new JsonArray();
            foreach (var dir in SynthVSingerLoader.DurationModelDirs()) {
                durationDirs.Add(dir);
            }
            if (durationDirs.Count > 0) {
                req["duration_dirs"] = durationDirs;
            }
            var vocalModes = BuildVocalModes(phrase, singer);
            if (vocalModes != null) {
                req["vocal_modes"] = vocalModes;
            }
            var pitchCurves = BuildPitchCurves(phrase, curveOffsetTicks);
            if (pitchCurves != null) {
                req["pitch_curves"] = pitchCurves;
            }
            var automation = BuildAutomation(phrase, singer, curveOffsetTicks);
            if (automation != null) {
                req["automation"] = automation;
            }
            return req;
        }

        static JsonArray? EncodeCurve(float[]? values, double scale, double neutral, double min, double max, int tickOffset = 0) {
            if (values == null || values.Length == 0) {
                return null;
            }
            bool anyActive = false;
            var pts = new JsonArray();
            double lastVal = double.NaN;
            for (int i = 0; i < values.Length; i++) {
                float raw = values[i];
                double v = float.IsFinite(raw) ? Math.Clamp(raw * scale, min, max) : neutral;
                if (Math.Abs(v - neutral) > 1e-4) {
                    anyActive = true;
                }
                if (i == 0 || i == values.Length - 1 || double.IsNaN(lastVal) || Math.Abs(v - lastVal) > 1e-4) {
                    pts.Add(new JsonArray((long)(i * pitchInterval + tickOffset), Math.Round(v, 4)));
                    lastVal = v;
                }
            }
            return anyActive && pts.Count > 0 ? pts : null;
        }

        JsonObject? BuildAutomation(RenderPhrase phrase, SynthVSinger singer, int tickOffset = 0) {
            var auto = new JsonObject();
            void TryAdd(string key, float[]? values, double scale, double neutral, double min, double max) {
                var encoded = EncodeCurve(values, scale, neutral, min, max, tickOffset);
                if (encoded != null) {
                    auto[key] = encoded;
                }
            }
            TryAdd("tension", phrase.tension, 0.01, 0.0, -2.0, 2.0);
            TryAdd("breathiness", phrase.breathiness, 0.01, 0.0, -2.0, 2.0);
            TryAdd("gender", phrase.gender, 0.01, 0.0, -2.0, 2.0);
            TryAdd("voicing", phrase.voicing, 0.01, 1.0, 0.0, 1.0);
            TryAdd("toneShift", phrase.toneShift, 1.0, 0.0, -800.0, 800.0);
            if (phrase.curves != null) {
                if (SingerType == USingerType.SynthV2) {
                    var mouth = phrase.curves.FirstOrDefault(c => string.Equals(c.Item1, MouthOpeningAbbr, StringComparison.OrdinalIgnoreCase))?.Item2;
                    TryAdd("mouthOpening", mouth, 0.01, 0.0, -1.0, 1.0);
                }
                foreach (var mode in singer.VocalModes) {
                    string abbr = VocalModeAbbr(mode);
                    var curve = phrase.curves.FirstOrDefault(c => string.Equals(c.Item1, abbr, StringComparison.OrdinalIgnoreCase))?.Item2;
                    TryAdd($"vocalMode_{mode}", curve, 0.01, 0.0, 0.0, 1.5);
                    if (SingerType == USingerType.SynthV2) {
                        var pCurve = phrase.curves.FirstOrDefault(c => string.Equals(c.Item1, VocalModePitchAbbr(mode), StringComparison.OrdinalIgnoreCase))?.Item2;
                        var tCurve = phrase.curves.FirstOrDefault(c => string.Equals(c.Item1, VocalModeTimbreAbbr(mode), StringComparison.OrdinalIgnoreCase))?.Item2;
                        var rCurve = phrase.curves.FirstOrDefault(c => string.Equals(c.Item1, VocalModePronunAbbr(mode), StringComparison.OrdinalIgnoreCase))?.Item2;
                        TryAdd($"vocalModeComponent_pitch:{mode}", pCurve, 0.01, 0.0, 0.0, 1.5);
                        TryAdd($"vocalModeComponent_timbre:{mode}", tCurve, 0.01, 0.0, 0.0, 1.5);
                        TryAdd($"vocalModeComponent_pronunciation:{mode}", rCurve, 0.01, 0.0, 0.0, 1.5);
                    }
                }
            }
            return auto.Count > 0 ? auto : null;
        }

        static JsonObject? BuildVocalModes(RenderPhrase phrase, SynthVSinger singer) {
            // Static vocal mode baseline is left unused here; vocal mode curves drive
            // RynthVX automation directly via `vocalMode_<Name>` (no UTAU CLR dependency).
            return null;
        }

        /// <summary>
        /// Emits sparse pitch curve segments covering ONLY spans where the user authored pitch
        /// (via note pitch points/lines/shapes, vibrato, or freehand PITD draw).
        /// Unedited regions are left uncovered so RynthVX keeps its natural AI Tuning.
        /// </summary>
        internal static JsonArray? BuildPitchCurves(RenderPhrase phrase, int tickOffset = 0) {
            if (phrase.pitches == null || phrase.pitches.Length < 2) {
                return null;
            }
            var mask = phrase.userPitchMask;
            bool hasBefore = phrase.pitchesBeforeDeviation != null
                && phrase.pitchesBeforeDeviation.Length == phrase.pitches.Length;
            if (mask == null && !hasBefore) {
                return null;
            }
            bool IsUserEdited(int idx) =>
                (mask != null && idx < mask.Length && mask[idx])
                || (hasBefore && Math.Abs(phrase.pitches[idx] - phrase.pitchesBeforeDeviation![idx]) > 1.0f);

            var segments = new JsonArray();
            int len = phrase.pitches.Length;
            int i = 0;
            while (i < len) {
                if (!IsUserEdited(i)) {
                    i++;
                    continue;
                }
                int start = Math.Max(0, i - 1);
                int end = i;
                while (end < len && IsUserEdited(end)) {
                    end++;
                }
                int stop = Math.Min(len - 1, end);
                var seg = new JsonArray();
                for (int k = start; k <= stop; k++) {
                    float p = phrase.pitches[k];
                    if (float.IsFinite(p)) {
                        seg.Add(new JsonArray((long)(k * pitchInterval + tickOffset), Math.Clamp(p / 100.0, 0.0, 127.0)));
                    }
                }
                if (seg.Count >= 2) {
                    segments.Add(seg);
                }
                i = end + 1;
            }
            return segments.Count > 0 ? segments : null;
        }

        static JsonArray BuildVocalNotes(RenderPhrase phrase, double t0Ms) {
            var notes = new JsonArray();
            double lastEndMs = double.NegativeInfinity;
            for (int i = 0; i < phrase.notes.Length; i++) {
                var n = phrase.notes[i];
                double startMs = phrase.timeAxis.TickPosToMsPos(phrase.position + n.position);
                double endMs = phrase.timeAxis.TickPosToMsPos(phrase.position + n.end);
                if (startMs < t0Ms - 0.5 || n.duration <= 0) {
                    continue;
                }
                string lyric = (n.lyric ?? string.Empty).Trim();
                var (baseLyric, rawHint) = VOCALOID345.PhonemeHints.Split(lyric);
                bool hasHint = !string.IsNullOrWhiteSpace(rawHint);
                if ((!hasHint && string.IsNullOrWhiteSpace(baseLyric))
                    || baseLyric.Equals("r", StringComparison.OrdinalIgnoreCase)
                    || baseLyric.Equals("rest", StringComparison.OrdinalIgnoreCase)
                    || baseLyric.Equals("pau", StringComparison.OrdinalIgnoreCase)
                    || baseLyric.Equals("sil", StringComparison.OrdinalIgnoreCase)) {
                    continue;
                }
                string? language = Util.VocalLanguages.ToSynthVLanguage(
                    !string.IsNullOrWhiteSpace(n.language) ? n.language : phrase.trackLanguage);
                var match = langPrefix.Match(baseLyric);
                if (match.Success) {
                    var code = match.Groups[1].Value.ToLowerInvariant();
                    language = Util.VocalLanguages.ToSynthVLanguage(code);
                    baseLyric = baseLyric.Substring(match.Length).Trim();
                }
                string? phones = hasHint ? rawHint : null;

                string outputLyric;
                bool isMarker = false;
                if (n.extends >= 0 || baseLyric == "-" || baseLyric == "?" || baseLyric == "+~") {
                    outputLyric = "-";
                    isMarker = true;
                } else if (baseLyric.StartsWith("+")) {
                    outputLyric = "+";
                    isMarker = true;
                } else if (baseLyric.Length == 0 && hasHint) {
                    // Phoneme-only note (e.g. from SVP ".hh", ".b", ".r" -> "[hh]").
                    outputLyric = $".{phones!.Trim()}";
                    phones = string.Empty;
                } else if (baseLyric.Length == 0) {
                    continue;
                } else {
                    outputLyric = baseLyric;
                }
                // SynthV sustain/syllable markers require a connected preceding note.
                if (isMarker && (lastEndMs < 0 || startMs - lastEndMs > 2.0)) {
                    continue;
                }
                var attrs = new JsonObject();
                if (language != null) {
                    attrs["languageOverride"] = language;
                }
                notes.Add(new JsonObject {
                    ["id"] = (ulong)i,
                    ["onset"] = (long)(phrase.position + n.position),
                    ["duration"] = (long)n.duration,
                    ["pitch"] = Math.Clamp((int)Math.Round(n.adjustedTone), 0, 127),
                    ["lyrics"] = outputLyric,
                    // Keep explicit phonemes on "+" syllable continuations (e.g. "+ [d aa]", "+ [rr a]").
                    ["phonemes"] = (isMarker && outputLyric == "-") ? string.Empty : (phones ?? string.Empty),
                    ["musical_type"] = "singing",
                    ["attributes"] = attrs,
                });
                lastEndMs = endMs;
            }
            return notes;
        }

        static string CacheBase(RenderPhrase phrase) =>
            Path.Join(PathManager.Inst.CachePath, $"sv-{EngineVersion}-{phrase.hash:x16}");

        static void SavePitchCache(string pitchPath, RenderPitchResult result) {
            using var fs = File.Create(pitchPath);
            using var bw = new BinaryWriter(fs);
            int count = result.ticks.Length;
            bw.Write(count);
            for (int i = 0; i < count; i++) {
                bw.Write(result.ticks[i]);
                bw.Write(result.tones[i]);
                bw.Write(result.voiced[i]);
            }
        }

        static RenderPitchResult? LoadPitchCache(string pitchPath) {
            if (!File.Exists(pitchPath)) {
                return null;
            }
            try {
                using var fs = File.OpenRead(pitchPath);
                using var br = new BinaryReader(fs);
                int count = br.ReadInt32();
                if (count < 0 || count > 1_000_000) {
                    return null;
                }
                var ticks = new float[count];
                var tones = new float[count];
                var voiced = new bool[count];
                for (int i = 0; i < count; i++) {
                    ticks[i] = br.ReadSingle();
                    tones[i] = br.ReadSingle();
                    voiced[i] = br.ReadBoolean();
                }
                return new RenderPitchResult {
                    ticks = ticks,
                    tones = tones,
                    voiced = voiced,
                    retakeMask = null,
                };
            } catch {
                return null;
            }
        }

        static RenderPitchResult BuildPitchResult(RenderPhrase phrase, double t0Ms, SynthVResult native) {
            int count = native.Pitch.Length;
            var ticks = new float[count];
            var tones = new float[count];
            var voiced = new bool[count];
            for (int i = 0; i < count; i++) {
                double ms = t0Ms + (native.PitchStartSeconds + i * native.PitchFrameSeconds) * 1000.0;
                ticks[i] = phrase.timeAxis.MsPosToTickPos(ms) - phrase.position;
                bool isVoiced = i < native.Voiced.Length && native.Voiced[i]
                    && float.IsFinite(native.Pitch[i]) && ms >= t0Ms - 0.5;
                voiced[i] = isVoiced;
                tones[i] = isVoiced ? native.Pitch[i] : -1f;
            }
            return new RenderPitchResult {
                ticks = ticks,
                tones = tones,
                voiced = voiced,
                retakeMask = null,
            };
        }

        public Task<RenderResult> Render(RenderPhrase phrase, Progress progress, int trackNo,
            CancellationTokenSource cancellation, bool isPreRender = false, RenderPhraseEvents? renderEvents = null) {
            return Task.Run(() => {
                if (cancellation.IsCancellationRequested || phrase.singer is not SynthVSinger) {
                    return new RenderResult();
                }
                var result = Layout(phrase);
                string info = $"Track {trackNo + 1}: {this} \"{string.Join(" ", phrase.notes.Select(n => n.lyric))}\"";
                progress.Complete(0, info);
                string cacheBase = CacheBase(phrase);
                string wavPath = cacheBase + ".wav";
                string pitchPath = cacheBase + ".pitch";
                phrase.AddCacheFile(wavPath);
                phrase.AddCacheFile(pitchPath);
                lock (Renderers.GetCacheLock(wavPath)) {
                    if (File.Exists(wavPath)) {
                        PathManager.Inst.TouchCacheFile(wavPath);
                        PathManager.Inst.TouchCacheFile(pitchPath);
                        using var waveStream = Wave.OpenFile(wavPath);
                        result.samples = Wave.GetSamples(waveStream.ToSampleProvider().ToMono(1, 0));
                        phrase.RenderedPitch ??= LoadPitchCache(pitchPath);
                    } else {
                        try {
                            int t0Tick = phrase.position - GetPreRollTicks(phrase);
                            double t0Ms = phrase.timeAxis.TickPosToMsPos(t0Tick);
                            var req = BuildRequest(phrase);
                            if (req["notes"] is not JsonArray vocalNotes || vocalNotes.Count == 0) {
                                result.samples = Array.Empty<float>();
                                progress.Complete(Math.Max(1, phrase.phones.Length), info);
                                return result;
                            }
                            var native = SynthVNative.Call(Dll, req.ToJsonString());
                            // bridge_core aligns sample 0 strictly to t0Tick (= phrase.position - preRollTicks).
                            result.samples = Resample(native.Samples, native.SampleRate, sampleRate);
                            Wave.WriteMono16Wav(wavPath, result.samples);
                            if (native.Pitch.Length > 0) {
                                var pitchResult = BuildPitchResult(phrase, t0Ms, native);
                                SavePitchCache(pitchPath, pitchResult);
                                phrase.RenderedPitch = pitchResult;
                            }
                            PathManager.Inst.NotifyCacheFileWritten();
                        } catch (Exception e) when (e is InvalidDataException or DllNotFoundException
                            or EntryPointNotFoundException or BadImageFormatException) {
                            throw new MessageCustomizableException("RynthVX SynthV rendering failed.", e.Message, e);
                        }
                    }
                }
                ApplySynthVDynamics(phrase, result);
                progress.Complete(Math.Max(1, phrase.phones.Length), info);
                return result;
            });
        }

        static void ApplySynthVDynamics(RenderPhrase phrase, RenderResult result) {
            const int interval = 5;
            if (phrase.dynamics == null || phrase.dynamics.Length == 0 || result.samples == null || result.samples.Length == 0) {
                return;
            }
            int startTick = phrase.position - phrase.leading;
            double audioStartMs = result.positionMs - result.leadingMs;
            double pitchStartMs = phrase.timeAxis.TickPosToMsPos(startTick);
            // Hold dynamics[0] over the pre-roll window so pre-note consonants match the note onset level.
            int startSample = Math.Clamp((int)Math.Round((pitchStartMs - audioStartMs) / 1000.0 * sampleRate), 0, result.samples.Length);
            if (startSample > 0) {
                float headGain = phrase.dynamics[0];
                for (int j = 0; j < startSample; ++j) {
                    result.samples[j] *= headGain;
                }
            }
            for (int i = 0; i < phrase.dynamics.Length && startSample < result.samples.Length; ++i) {
                int endTick = startTick + interval;
                double endMs = phrase.timeAxis.TickPosToMsPos(endTick);
                int endSample = Math.Clamp((int)Math.Round((endMs - audioStartMs) / 1000.0 * sampleRate), startSample, result.samples.Length);
                float a = phrase.dynamics[i];
                float b = (i + 1) == phrase.dynamics.Length ? phrase.dynamics[i] : phrase.dynamics[i + 1];
                int span = endSample - startSample;
                for (int j = startSample; j < endSample; ++j) {
                    result.samples[j] *= a + (b - a) * (j - startSample) / span;
                }
                startTick = endTick;
                startSample = endSample;
            }
        }

        public RenderPitchResult LoadRenderedPitch(RenderPhrase phrase) {
            if (phrase.singer is not SynthVSinger) {
                return null!;
            }
            string cacheBase = CacheBase(phrase);
            string pitchPath = cacheBase + ".pitch";
            var cached = LoadPitchCache(pitchPath);
            if (cached != null) {
                return cached;
            }
            int t0Tick = phrase.position - GetPreRollTicks(phrase);
            double t0Ms = phrase.timeAxis.TickPosToMsPos(t0Tick);
            var req = BuildRequest(phrase);
            if (req["notes"] is not JsonArray vocalNotes || vocalNotes.Count == 0) {
                return null!;
            }
            var native = SynthVNative.Call(Dll, req.ToJsonString());
            var pitchResult = BuildPitchResult(phrase, t0Ms, native);
            if (native.Pitch.Length > 0) {
                lock (Renderers.GetCacheLock(pitchPath)) {
                    SavePitchCache(pitchPath, pitchResult);
                }
                phrase.RenderedPitch = pitchResult;
            }
            return pitchResult;
        }

        public UExpressionDescriptor[] GetSuggestedExpressions(USinger singer, URenderSettings renderSettings) {
            var list = new List<UExpressionDescriptor> {
                new UExpressionDescriptor("gender (curve)", Format.Ustx.GENC, -100, 100, 0) { type = UExpressionType.Curve },
                new UExpressionDescriptor("breathiness (curve)", Format.Ustx.BREC, -100, 100, 0) { type = UExpressionType.Curve },
                new UExpressionDescriptor("tension (curve)", Format.Ustx.TENC, -100, 100, 0) { type = UExpressionType.Curve },
                new UExpressionDescriptor("voicing (curve)", Format.Ustx.VOIC, 0, 100, 100) { type = UExpressionType.Curve },
                new UExpressionDescriptor("tone shift (curve)", Format.Ustx.SHFC, -1200, 1200, 0) { type = UExpressionType.Curve },
            };
            if (SingerType == USingerType.SynthV2) {
                list.Add(new UExpressionDescriptor("mouth opening (curve)", MouthOpeningAbbr, -100, 100, 0) { type = UExpressionType.Curve });
            }
            if (singer is SynthVSinger sv && sv.VocalModes.Count > 0) {
                foreach (var m in sv.VocalModes.Where(m => !string.IsNullOrWhiteSpace(m))) {
                    list.Add(new UExpressionDescriptor(m, VocalModeAbbr(m), 0, 150, 0) {
                        type = UExpressionType.Curve,
                    });
                    if (SingerType == USingerType.SynthV2) {
                        list.Add(new UExpressionDescriptor($"{m} (Pitch)", VocalModePitchAbbr(m), 0, 150, 0) { type = UExpressionType.Curve });
                        list.Add(new UExpressionDescriptor($"{m} (Timbre)", VocalModeTimbreAbbr(m), 0, 150, 0) { type = UExpressionType.Curve });
                        list.Add(new UExpressionDescriptor($"{m} (Pronun.)", VocalModePronunAbbr(m), 0, 150, 0) { type = UExpressionType.Curve });
                    }
                }
            }
            return list.ToArray();
        }

        static float[] Resample(float[] samples, int rate, int target) {
            if (rate == target || samples.Length == 0) {
                return samples;
            }
            var bytes = new byte[samples.Length * sizeof(float)];
            Buffer.BlockCopy(samples, 0, bytes, 0, bytes.Length);
            var source = new RawSourceWaveStream(new MemoryStream(bytes), WaveFormat.CreateIeeeFloatWaveFormat(rate, 1));
            return Wave.GetSamples(new WdlResamplingSampleProvider(source.ToSampleProvider(), target));
        }

        public abstract override string ToString();
    }

    public class SynthV1Renderer : SynthVRenderer {
        public override USingerType SingerType => USingerType.SynthV1;
        public override string Dll => SynthVNative.Sv1Dll;
        public override string ToString() => Renderers.SYNTHV1;
    }

    public class SynthV2Renderer : SynthVRenderer {
        public override USingerType SingerType => USingerType.SynthV2;
        public override string Dll => SynthVNative.Sv2Dll;
        public override string ToString() => Renderers.SYNTHV2;
    }

    /// <summary>Dedicated renderer entry for SynthV Flat voices, reusing the SV1 RynthVX engine.</summary>
    public class SynthVFlatRenderer : SynthV1Renderer {
        public override USingerType SingerType => USingerType.SynthVFlat;
        public override string ToString() => Renderers.SVFLAT;
    }
}

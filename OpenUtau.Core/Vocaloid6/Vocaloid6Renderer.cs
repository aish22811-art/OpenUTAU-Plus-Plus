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
using OpenUtau.Core.Util;

namespace OpenUtau.Core.Vocaloid6 {
    public class Vocaloid6Renderer : IRenderer {
        /// <summary>OpenV6 puts score tick 0 this far into its output.</summary>
        const double headMs = 500;
        const double tailMs = 600;
        const int pitchInterval = 5;
        const int sampleRate = 44100;
        /// <summary>At 125 BPM and 480 ticks per beat, one score tick is 1 ms.</summary>
        const double scoreTempo = 125;

        public const string AIR = "v6ai";
        public const string CHARACTER = "v6ch";
        public const string EXPRESSION = "v6ex";

        static readonly HashSet<string> supportedExp = new HashSet<string> {
            Format.Ustx.DYN, Format.Ustx.PITD, AIR, CHARACTER, EXPRESSION,
        };
        static readonly Regex langPrefix = new Regex(@"^(ja|jp|en|zh|cn)\s*[:：]\s*", RegexOptions.IgnoreCase);

        public USingerType SingerType => USingerType.Vocaloid6;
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
                if (cancellation.IsCancellationRequested || !(phrase.singer is Vocaloid6Singer singer)) {
                    return new RenderResult();
                }
                var result = Layout(phrase);
                string info = $"Track {trackNo + 1}: {this} \"{string.Join(" ", phrase.notes.Select(n => n.lyric))}\"";
                progress.Complete(0, info);

                double firstNoteMs = phrase.notes.Length > 0 ? phrase.notes.Min(n => n.positionMs) : phrase.positionMs;
                double originMs = Math.Min(firstNoteMs, phrase.positionMs);
                var wavPath = Path.Join(PathManager.Inst.CachePath, $"v6-{phrase.hash:x16}-{Stamp(singer):x}.wav");
                phrase.AddCacheFile(wavPath);
                lock (Renderers.GetCacheLock(wavPath)) {
                    if (!File.Exists(wavPath)) {
                        try {
                            var samples = Synthesize(phrase, singer, originMs);
                            Wave.WriteMono16Wav(wavPath, samples);
                            PathManager.Inst.NotifyCacheFileWritten();
                        } catch (Exception e) when (e is InvalidDataException || e is DllNotFoundException || e is EntryPointNotFoundException || e is BadImageFormatException) {
                            throw new MessageCustomizableException("VOCALOID6 rendering failed.", e.Message, e);
                        }
                    } else {
                        PathManager.Inst.TouchCacheFile(wavPath);
                    }
                    using (var waveStream = Wave.OpenFile(wavPath)) {
                        result.samples = Wave.GetSamples(waveStream.ToSampleProvider().ToMono(1, 0));
                    }
                }
                int trim = (int)Math.Round((phrase.positionMs - originMs) / 1000.0 * sampleRate);
                if (trim > 0) {
                    result.samples = result.samples.Skip(trim).ToArray();
                }
                Renderers.ApplyDynamics(phrase, result);
                progress.Complete(phrase.phones.Length, info);
                return result;
            });
        }

        /// <summary>Newest write time in the bank, so a retrained model is rendered again.</summary>
        static long Stamp(Vocaloid6Singer singer) =>
            Directory.GetFiles(singer.BankDir).Max(f => File.GetLastWriteTimeUtc(f).Ticks);

        class ScoreNote {
            public long Start, End;
            public int Tone, Language;
            public string Lyric = string.Empty;
            public string? Phonemes;
        }

        static List<ScoreNote> BuildNotes(RenderPhrase phrase, double originMs) {
            var list = new List<ScoreNote>();
            foreach (var n in phrase.notes) {
                string lyric = (n.lyric ?? string.Empty).Trim();
                long start = (long)Math.Round(n.positionMs - originMs);
                long end = (long)Math.Round(n.positionMs + n.durationMs - originMs);
                bool extender = n.extends >= 0 || lyric.StartsWith("+");
                if (extender) {
                    var previous = list.LastOrDefault();
                    if (previous == null || Math.Abs(previous.End - start) > 2) {
                        continue;
                    }
                    // Hand-written phonemes cannot be split across notes, so only lengthen.
                    if (previous.Phonemes != null) {
                        previous.End = end;
                        continue;
                    }
                    start = previous.End;
                    list.Add(new ScoreNote { Start = start, End = end, Tone = n.tone, Language = previous.Language, Lyric = previous.Language == 0 ? "+~" : "+" });
                    continue;
                }
                switch (lyric.ToLowerInvariant()) {
                    case "": case "r": case "-": case "rest": case "pau": case "sil": continue;
                }
                int language = VocalLanguages.ToVocaloidLanguageId(
                    !string.IsNullOrWhiteSpace(n.language) ? n.language : phrase.trackLanguage);
                var match = langPrefix.Match(lyric);
                if (match.Success) {
                    var code = match.Groups[1].Value.ToLowerInvariant();
                    language = VocalLanguages.ToVocaloidLanguageId(code);
                    lyric = lyric.Substring(match.Length).Trim();
                }
                string? phonemes = null;
                int open = lyric.IndexOf('[');
                if (open > 0 && lyric.EndsWith("]")) {
                    phonemes = lyric.Substring(open + 1, lyric.Length - open - 2).Trim();
                    lyric = lyric.Substring(0, open).Trim();
                }
                if (language == 0 && lyric != "br" && lyric != "息") {
                    lyric = CeVIO.RomajiToKana.Convert(lyric);
                }
                list.Add(new ScoreNote { Start = start, End = end, Tone = n.tone, Language = language, Lyric = lyric, Phonemes = phonemes });
            }
            // The engine needs a strictly monophonic score.
            for (int i = 0; i + 1 < list.Count; i++) {
                list[i].End = Math.Min(list[i].End, list[i + 1].Start);
            }
            list.RemoveAll(n => n.End <= n.Start);
            return list;
        }

        static JsonArray? Events(RenderPhrase phrase, double originMs, string abbr, int min, int max, int neutral) {
            var curve = phrase.curves?.FirstOrDefault(c => c.Item1 == abbr)?.Item2;
            if (curve == null || curve.All(v => v == neutral)) {
                return null;
            }
            var events = new JsonArray();
            long last = -1;
            int startTick = phrase.position - phrase.leading;
            for (int i = 0; i < curve.Length; i++) {
                long tick = (long)Math.Round(phrase.timeAxis.TickPosToMsPos(startTick + i * pitchInterval) - originMs);
                if (tick < 0 || tick <= last) {
                    continue;
                }
                events.Add(new JsonObject { ["tick"] = tick, ["value"] = (int)Math.Clamp(Math.Round(curve[i]), min, max) });
                last = tick;
            }
            return events;
        }

        static float[] Synthesize(RenderPhrase phrase, Vocaloid6Singer singer, double originMs) {
            var notes = BuildNotes(phrase, originMs);
            if (notes.Count == 0) {
                return new float[(int)((headMs + phrase.durationMs + tailMs) / 1000.0 * sampleRate)];
            }
            var score = new JsonObject {
                ["tempoBpm"] = scoreTempo,
                ["languageId"] = VocalLanguages.ToVocaloidLanguageId(phrase.trackLanguage),
                ["notes"] = new JsonArray(notes.Select(n => {
                    var o = new JsonObject {
                        ["startTick"] = n.Start,
                        ["durationTick"] = n.End - n.Start,
                        ["pitch"] = n.Tone,
                        ["lyric"] = n.Lyric,
                        ["languageId"] = n.Language,
                    };
                    if (n.Phonemes != null) {
                        o["phonemes"] = n.Phonemes;
                    }
                    return (JsonNode)o;
                }).ToArray()),
            };

            // OpenUtau's whole pitch curve (in cents) replaces the engine's pitch.
            var pitch = new JsonArray();
            var ticks = new JsonArray();
            int startTick = phrase.position - phrase.leading;
            for (int i = 0; i < phrase.pitches.Length; i++) {
                long tick = (long)Math.Round(phrase.timeAxis.TickPosToMsPos(startTick + i * pitchInterval) - originMs);
                if (tick >= 0 && float.IsFinite(phrase.pitches[i])) {
                    ticks.Add(tick);
                    pitch.Add(phrase.pitches[i]);
                }
            }
            if (pitch.Count > 0) {
                score["pitch"] = pitch;
                score["pitchTicks"] = ticks;
            }

            var controllers = new JsonArray();
            foreach (var (abbr, engine, min, max, neutral) in new[] { (AIR, "S5Air", -100, 100, 0), (CHARACTER, "S5Character", -64, 63, 0), (EXPRESSION, "Expression", 0, 100, 50) }) {
                var events = Events(phrase, originMs, abbr, min, max, neutral);
                if (events != null && events.Count > 0) {
                    controllers.Add(new JsonObject { ["name"] = engine, ["events"] = events });
                }
            }
            if (controllers.Count > 0) {
                score["controllers"] = controllers;
            }

            var englishDir = string.IsNullOrWhiteSpace(Preferences.Default.Vocaloid6NativeDir)
                ? (File.Exists(Path.Combine(singer.Root, "G2PAManager_ENG.dll")) ? singer.Root : Vocaloid6SingerLoader.EnglishDictionaryFolder)
                : Preferences.Default.Vocaloid6NativeDir;
            return OpenV6Native.Render(singer, englishDir, score.ToJsonString());
        }

        public UExpressionDescriptor[] GetSuggestedExpressions(USinger singer, URenderSettings renderSettings) {
            return new[] {
                new UExpressionDescriptor {
                    name = "air (curve)", abbr = AIR, type = UExpressionType.Curve,
                    min = -100, max = 100, defaultValue = 0, isFlag = false,
                },
                new UExpressionDescriptor {
                    name = "character (curve)", abbr = CHARACTER, type = UExpressionType.Curve,
                    min = -64, max = 63, defaultValue = 0, isFlag = false,
                },
                new UExpressionDescriptor {
                    name = "expression (curve)", abbr = EXPRESSION, type = UExpressionType.Curve,
                    min = 0, max = 100, defaultValue = 50, isFlag = false,
                },
            };
        }

        public RenderPitchResult LoadRenderedPitch(RenderPhrase phrase) => null!;

        public override string ToString() => Renderers.VOCALOID6;
    }
}

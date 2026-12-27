using System;
using System.Collections.Generic;
using System.Linq;
using NAudio.Wave;
using NAudio.Wave.SampleProviders;
using OpenUtau.Core.Format;
using OpenUtau.Core.SignalChain;
using OpenUtau.Core.Ustx;
using OpenUtau.Core.Util;
using Serilog;

namespace OpenUtau.Core.Breaths {
    /// <summary>
    /// A track's automatic breaths. They are worked out from the notes each time,
    /// so they follow edits, and are mixed into the track's own audio.
    /// </summary>
    public static class TrackBreaths {
        public static readonly string[] Frequencies = { "Rarely", "Sometimes", "Often" };

        /// <summary>Raised when a track's breath settings change.</summary>
        public static event Action? Changed;
        public static void NotifyChanged() => Changed?.Invoke();

        public class Breath {
            public UVoicePart Part = null!;
            public double StartMs;
            public double DurationMs;
            public float[] Samples = null!;
            public double EndMs => StartMs + DurationMs;
        }

        static readonly object lockObj = new object();
        static readonly Dictionary<string, float[]> audio = new Dictionary<string, float[]>();
        static readonly Dictionary<(USinger?, string), List<string>> sets = new Dictionary<(USinger?, string), List<string>>();

        public static List<Breath> For(UProject project, UTrack track) {
            var result = new List<Breath>();
            // CeVIO breathes by itself.
            if (string.IsNullOrEmpty(track.BreathVoice)
                || track.Singer?.SingerType == USingerType.CeVIO) {
                return result;
            }
            lock (lockObj) {
                try {
                    Fill(project, track, result);
                } catch (Exception e) {
                    Log.Error(e, "Failed to add breaths.");
                }
            }
            return result;
        }

        static void Fill(UProject project, UTrack track, List<Breath> result) {
            var key = (track.Singer, track.BreathVoice);
            if (!sets.TryGetValue(key, out var files)) {
                files = BreathLibrary.FromVoicebank(track.Singer);
                if (files.Count == 0) {
                    files = BreathLibrary.Stock(track.BreathVoice);
                }
                sets[key] = files;
            }
            var clips = new List<float[]>();
            foreach (var file in files) {
                if (!audio.TryGetValue(file, out var samples)) {
                    using var stream = Wave.OpenFile(file);
                    samples = Wave.GetSamples(stream.ToSampleProvider().ToMono(1, 0));
                    audio[file] = samples;
                }
                clips.Add(samples);
            }

            var sung = new List<(double start, double end)>();
            var starts = new List<(double start, UVoicePart part)>();
            foreach (var part in project.parts.ToArray().OfType<UVoicePart>().Where(p => p.trackNo == track.TrackNo)) {
                foreach (var note in part.notes.ToArray()) {
                    var lyric = note.lyric ?? string.Empty;
                    if (lyric == "R" || lyric == "pau" || lyric == "sil") {
                        continue;
                    }
                    double start = project.timeAxis.TickPosToMsPos(part.position + note.position);
                    double end = project.timeAxis.TickPosToMsPos(part.position + note.End);
                    // A consonant sounds before its note starts.
                    var phoneme = part.phonemes.FirstOrDefault(p => p.Parent == note);
                    if (phoneme != null) {
                        start -= Math.Max(0, phoneme.preutter);
                    }
                    // A breath note written by hand needs no second breath.
                    if (BreathPlanner.IsBreathAlias(lyric) || lyric == "br" || lyric == "AP") {
                        start -= 1000;
                        end += 1000;
                    }
                    sung.Add((start, end));
                    starts.Add((start, part));
                }
            }
            double minGap = track.BreathFrequency == "Rarely" ? 700 : track.BreathFrequency == "Often" ? 200 : 350;
            var lengths = clips.Select(c => c.Length / 44.1).ToArray();
            // Exhalation 0 (soft) to 10 (hard).
            float gain = (float)Math.Pow(10, (-15 + 1.5 * track.BreathStrength) / 20);
            // Fixed seed: the drawn waveform and the audio pick the same breaths.
            foreach (var (startMs, index) in BreathPlanner.Plan(sung, lengths, minGap, new Random(1))) {
                if (startMs < 0) {
                    continue;
                }
                double phraseStart = startMs + lengths[index];
                result.Add(new Breath {
                    Part = starts.Where(s => s.start >= phraseStart).OrderBy(s => s.start).First().part,
                    StartMs = startMs,
                    DurationMs = lengths[index],
                    Samples = clips[index].Select(x => x * gain).ToArray(),
                });
            }
        }

        public static SampleSlot ToSlot(Breath breath) => new SampleSlot(
            breath.StartMs, breath.DurationMs, 1, breath.Samples.ToArray().Freeze(), SlotState.Ready);

        /// <summary>The track's audio with its breaths mixed in.</summary>
        public static ISignalSource Wrap(ISignalSource source, UProject project, UTrack track) {
            var breaths = For(project, track);
            if (breaths.Count == 0) {
                return source;
            }
            var slots = new SlotMixSource();
            slots.SetSlots(breaths.Select(ToSlot).ToArray());
            return new WaveMix(new[] { source, slots });
        }
    }
}

using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using Serilog;

namespace OpenUtau.Core.Vocaloid3 {
    /// <summary>
    /// Unpacks your own VOCALOID3/4 singer databases (.ddi + .ddb) in &lt;Singers&gt;\VOCALOID345 into
    /// CVVC voicebanks, which the classic renderers then sing. Only that folder is read.
    /// </summary>
    public static class Vocaloid3Importer {
        const string Version = "2";
        const int Rate = 44100, Hop = 256;
        const double FrameMs = Hop * 1000.0 / Rate;

        static readonly string[] noteNames = { "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B" };

        // kana, VOCALOID consonant (alternatives separated by |), vowel
        static readonly (string kana, string consonants, string vowel)[] syllables = Table();
        internal static IReadOnlyList<(string kana, string consonants, string vowel)> Syllables => syllables;

        static (string, string, string)[] Table() {
            var list = new List<(string, string, string)>();
            string[] vowels = { "a", "i", "M", "e", "o" };
            void Row(string consonant, string kana) {
                var items = kana.Split(' ');
                for (int i = 0; i < 5; i++) {
                    if (items[i] != "-") {
                        list.Add((items[i], consonant, vowels[i]));
                    }
                }
            }
            Row("k", "か - く け こ"); Row("k'|k", "- き - - -"); Row("g", "が - ぐ げ ご"); Row("g'|g", "- ぎ - - -");
            Row("s", "さ すぃ す せ そ"); Row("S", "- し - - -"); Row("dz|z", "ざ ずぃ ず ぜ ぞ"); Row("dZ", "- じ - - -");
            Row("t", "た - - て と"); Row("t'|tS", "- てぃ - - -"); Row("tS", "- ち - - -"); Row("ts", "つぁ つぃ つ つぇ つぉ");
            Row("d", "だ - - で ど"); Row("d'|dZ", "- でぃ - - -"); Row("n", "な - ぬ ね の"); Row("J|n", "- に - - -");
            Row("h", "は - - へ ほ"); Row("C|h", "- ひ - - -"); Row("p\\", "ふぁ ふぃ ふ ふぇ ふぉ");
            Row("b|p", "ば - ぶ べ ぼ"); Row("b'|b|p'", "- び - - -"); Row("p", "ぱ - ぷ ぺ ぽ"); Row("p'|p", "- ぴ - - -");
            Row("m", "ま - む め も"); Row("m'|m", "- み - - -"); Row("j", "や - ゆ いぇ よ");
            Row("4", "ら - る れ ろ"); Row("4'|4", "- り - - -"); Row("w", "わ うぃ - うぇ うぉ"); Row("b|v", "ヴぁ ヴぃ ヴ ヴぇ ヴぉ");
            foreach (var (kana, consonant) in new[] {
                ("き", "k'|k"), ("ぎ", "g'|g"), ("し", "S"), ("じ", "dZ"), ("ち", "tS"), ("に", "J|n"),
                ("ひ", "C|h"), ("び", "b'|b|p'"), ("ぴ", "p'|p"), ("み", "m'|m"), ("り", "4'|4") }) {
                list.Add((kana + "ゃ", consonant, "a"));
                list.Add((kana + "ゅ", consonant, "M"));
                list.Add((kana + "ぇ", consonant, "e"));
                list.Add((kana + "ょ", consonant, "o"));
            }
            return list.ToArray();
        }

        // Consonant names the CVVC phonemizer uses in "a k".
        static readonly (string name, string consonants)[] vcNames = {
            ("k", "k"), ("ky", "k'|k"), ("g", "g"), ("gy", "g'|g"), ("s", "s"), ("sh", "S"), ("z", "dz|z"), ("j", "dZ"),
            ("t", "t"), ("ty", "t'|t"), ("ch", "tS"), ("ts", "ts"), ("d", "d"), ("dy", "d'|d"), ("n", "n"), ("ny", "J|n"),
            ("h", "h"), ("hy", "C|h"), ("f", "p\\"), ("b", "b|p"), ("by", "b'|b|p'"), ("p", "p"), ("py", "p'|p"),
            ("m", "m"), ("my", "m'|m"), ("y", "j"), ("r", "4"), ("ry", "4'|4"), ("w", "w"), ("v", "b|v"),
        };
        static readonly (string vowel, string symbol, string kana)[] vowels = {
            ("a", "a", "あ"), ("i", "i", "い"), ("u", "M", "う"), ("e", "e", "え"), ("o", "o", "お"),
        };
        static readonly string[] moraicN = { "N\\", "n", "m", "N", "J", "N'" };

        public static void ImportAll() {
            var root = Path.Combine(PathManager.Inst.SingersPath, "VOCALOID345");
            if (!Directory.Exists(root)) {
                return;
            }
            foreach (var ddi in Directory.GetFiles(root, "*.ddi", SearchOption.AllDirectories)) {
                try {
                    Import(ddi);
                } catch (Exception e) {
                    Log.Error(e, $"Failed to import the VOCALOID database {ddi}");
                }
            }
        }

        public static void Import(string ddi) {
            var ddb = Path.ChangeExtension(ddi, ".ddb");
            if (!File.Exists(ddb)) {
                Log.Warning($"{ddi} has no .ddb next to it.");
                return;
            }
            var name = Path.GetFileNameWithoutExtension(ddi);
            var target = Path.Combine(Path.GetDirectoryName(ddi)!, name + " (OpenUtau)");
            var stamp = $"{Version} {new FileInfo(ddi).Length} {File.GetLastWriteTimeUtc(ddi).Ticks} {new FileInfo(ddb).Length} {File.GetLastWriteTimeUtc(ddb).Ticks}";
            var stampFile = Path.Combine(target, "source.stamp");
            if (File.Exists(stampFile) && File.ReadAllText(stampFile) == stamp) {
                return;
            }
            var units = DdiDatabase.Read(ddi);
            Directory.CreateDirectory(target);
            using var audio = File.OpenRead(ddb);
            var pitches = RecordedPitches(units);
            var oto = new StringBuilder();
            int files = 0;
            foreach (int tone in pitches) {
                var suffix = pitches.Count > 1 ? "_" + ToneName(tone) : string.Empty;
                var mine = units.Where(u => Nearest(pitches, Tone(u)) == tone)
                    .OrderBy(u => Math.Abs(Tone(u) - tone))
                    .GroupBy(u => (u.From, u.To)).ToDictionary(g => g.Key, g => g.First());
                Build(audio, mine, suffix, target, oto, ref files);
            }
            if (files == 0) {
                throw new InvalidDataException("No usable Japanese units were found.");
            }
            var utf8 = new UTF8Encoding(false);
            File.WriteAllText(Path.Combine(target, "oto.ini"), oto.ToString(), utf8);
            File.WriteAllText(Path.Combine(target, "character.txt"), $"name={name.Replace('_', ' ')}\r\n", utf8);
            File.WriteAllText(Path.Combine(target, "character.yaml"),
                "text_file_encoding: utf-8\nsinger_type: UTAU\ndefault_phonemizer: OpenUtau.Plugin.Builtin.JapaneseCVVCPhonemizer\n", utf8);
            if (pitches.Count > 1) {
                // Each recorded pitch covers the notes nearest to it.
                var map = new StringBuilder();
                for (int note = 24; note <= 107; note++) {
                    int nearest = Nearest(pitches, note);
                    map.Append($"{ToneName(note)}\t\t_{ToneName(nearest)}\r\n");
                }
                File.WriteAllText(Path.Combine(target, "prefix.map"), map.ToString(), utf8);
            }
            File.WriteAllText(stampFile, stamp);
            Log.Information($"Imported {name}: {units.Count} units into {files} samples.");
        }

        static int Nearest(List<int> pitches, int note) => pitches.OrderBy(p => Math.Abs(p - note)).First();

        /// <summary>The pitches the bank was recorded at; single units' pitch estimates stray.</summary>
        static List<int> RecordedPitches(List<DdiUnit> units) {
            var groups = units.GroupBy(Tone).OrderByDescending(g => g.Count()).ToList();
            var pitches = new List<int>();
            foreach (var g in groups) {
                if (g.Count() * 4 >= groups[0].Count() && pitches.All(p => Math.Abs(p - g.Key) > 2)) {
                    pitches.Add(g.Key);
                }
            }
            pitches.Sort();
            return pitches;
        }

        static int Tone(DdiUnit u) => (int)Math.Round(69 + u.Pitch / 100.0);
        static string ToneName(int tone) => noteNames[tone % 12] + (tone / 12 - 1);

        static float[] Samples(Stream ddb, DdiUnit u, int from, int to) {
            from = Math.Max(0, from);
            to = Math.Max(from, to);
            var bytes = new byte[(to - from) * Hop * 2];
            ddb.Position = u.Start + from * Hop * 2L;
            ddb.ReadExactly(bytes);
            var result = new float[bytes.Length / 2];
            for (int i = 0; i < result.Length; i++) {
                result[i] = BitConverter.ToInt16(bytes, i * 2) / 32768f;
            }
            return result;
        }

        /// <summary>Appends b to a with a crossfade, shifting b within about a period so the waves line up.</summary>
        static float[] Join(float[] a, float[] b, int fade) {
            fade = Math.Min(fade, Math.Min(a.Length, b.Length / 2));
            if (fade <= 0) {
                return a.Concat(b).ToArray();
            }
            int reach = Math.Min(200, b.Length - fade), lag = 0;
            double best = double.MinValue;
            for (int shift = 0; shift < reach; shift++) {
                double dot = 0, energy = 1e-9;
                for (int i = 0; i < fade; i++) {
                    dot += a[a.Length - fade + i] * b[shift + i];
                    energy += b[shift + i] * b[shift + i];
                }
                if (dot / Math.Sqrt(energy) > best) {
                    best = dot / Math.Sqrt(energy);
                    lag = shift;
                }
            }
            var result = new float[a.Length + b.Length - lag - fade];
            Array.Copy(a, result, a.Length);
            for (int i = 0; i < b.Length - lag; i++) {
                int at = a.Length - fade + i;
                float t = i < fade ? (i + 0.5f) / fade : 1;
                result[at] = result[at] * (1 - t) + b[lag + i] * t;
            }
            return result;
        }

        static double Rms(float[] x, int from, int count) {
            double sum = 0;
            int end = Math.Min(x.Length, from + count);
            for (int i = Math.Max(0, from); i < end; i++) {
                sum += x[i] * x[i];
            }
            return Math.Sqrt(sum / Math.Max(1, end - from));
        }

        /// <summary>Follows a unit that ends in a vowel with that vowel's sustain, so long notes hold up.</summary>
        static float[] Sustain(Stream ddb, float[] head, Dictionary<(string, string), DdiUnit> units, string vowel) {
            if (!units.TryGetValue((vowel, string.Empty), out var held)) {
                return head;
            }
            var tail = Samples(ddb, held, held.Frames / 8, held.Frames);
            double gain = Math.Clamp(Rms(head, head.Length - 2048, 2048) / Math.Max(Rms(tail, 0, 4096), 1e-6), 0.5, 2.0);
            for (int i = 0; i < tail.Length; i++) {
                tail[i] *= (float)gain;
            }
            return Join(head, tail, 1323);
        }

        static DdiUnit? Find(Dictionary<(string, string), DdiUnit> units, string from, string to) {
            foreach (var a in from.Split('|')) {
                foreach (var b in to.Split('|')) {
                    if (units.TryGetValue((a, b), out var unit)) {
                        return unit;
                    }
                }
            }
            return null;
        }

        static void Build(Stream ddb, Dictionary<(string, string), DdiUnit> units, string suffix, string target, StringBuilder oto, ref int files) {
            int count = files;
            void Add(string[] aliases, float[] samples, double consonant, double preutter, double overlap) {
                var file = $"u{++count:0000}.wav";
                WriteWav(Path.Combine(target, file), samples);
                double length = samples.Length * 1000.0 / Rate;
                consonant = Math.Min(consonant, length - 10);
                preutter = Math.Min(preutter, consonant);
                foreach (var alias in aliases) {
                    // alias=offset,consonant,cutoff,preutterance,overlap; a negative cutoff is a length.
                    oto.Append(FormattableString.Invariant(
                        $"{file}={alias}{suffix},0,{consonant:F1},{-(length - 5):F1},{preutter:F1},{overlap:F1}\r\n"));
                }
            }

            // Held vowels and the moraic nasal.
            foreach (var (_, symbol, kana) in vowels) {
                if (units.TryGetValue((symbol, string.Empty), out var held)) {
                    Add(kana == "お" ? new[] { kana, "を" } : new[] { kana }, Samples(ddb, held, held.Frames / 10, held.Frames), 100, 30, 30);
                }
            }
            foreach (var n in moraicN) {
                if (units.TryGetValue((n, string.Empty), out var held)) {
                    Add(new[] { "ん" }, Samples(ddb, held, held.Frames / 10, held.Frames), 100, 30, 30);
                    break;
                }
            }

            // Phrase starts: silence into a vowel.
            foreach (var (_, symbol, kana) in vowels) {
                var u = Find(units, "Sil", symbol);
                if (u != null) {
                    int from = Math.Max(0, u.Boundary - 4);
                    var samples = Sustain(ddb, Samples(ddb, u, from, u.Frames), units, symbol);
                    double pre = (u.Boundary - from) * FrameMs;
                    Add(new[] { "- " + kana }, samples, (u.Settled - from) * FrameMs + 20, pre, 5);
                }
            }

            // Consonant plus vowel, alone and at the start of a phrase.
            foreach (var (kana, consonants, vowel) in syllables) {
                var u = Find(units, consonants, vowel);
                if (u == null) {
                    continue;
                }
                var body = Sustain(ddb, Samples(ddb, u, 0, u.Frames), units, vowel);
                double pre = u.Boundary * FrameMs, fixedMs = u.Settled * FrameMs + 10;
                Add(new[] { kana }, body, fixedMs, pre, pre / 3);
                var onset = Find(units, "Sil", consonants);
                if (onset != null) {
                    var lead = Samples(ddb, onset, Math.Max(0, onset.Boundary - 2), onset.Frames);
                    var whole = Join(lead, body, 441);
                    double added = (whole.Length - body.Length) * 1000.0 / Rate;
                    Add(new[] { "- " + kana }, whole, fixedMs + added, pre + added, 5);
                }
            }

            // Vowel into vowel or the moraic nasal.
            foreach (var (from, symbol, _) in vowels) {
                foreach (var (_, next, kana) in vowels) {
                    var u = Find(units, symbol, next);
                    if (u != null) {
                        var samples = Sustain(ddb, Samples(ddb, u, 0, u.Frames), units, next);
                        double pre = u.Boundary * FrameMs;
                        Add(new[] { $"{from} {kana}" }, samples, u.Settled * FrameMs + 10, pre, pre / 2);
                    }
                }
                var n = Find(units, symbol, string.Join("|", moraicN));
                if (n != null) {
                    var samples = Sustain(ddb, Samples(ddb, n, 0, n.Frames), units, n.To);
                    double pre = n.Boundary * FrameMs;
                    Add(new[] { $"{from} ん" }, samples, n.Settled * FrameMs + 10, pre, pre / 2);
                }
                // Vowel into the next consonant.
                foreach (var (name, consonants) in vcNames) {
                    var u = Find(units, symbol, consonants);
                    if (u != null) {
                        var samples = Samples(ddb, u, 0, u.Frames);
                        double pre = u.Boundary * FrameMs;
                        Add(new[] { $"{from} {name}" }, samples, samples.Length * 1000.0 / Rate, pre, pre / 2);
                    }
                }
            }
            files = count;
        }

        static void WriteWav(string path, float[] samples) {
            using var w = new BinaryWriter(File.Create(path));
            w.Write(Encoding.ASCII.GetBytes("RIFF"));
            w.Write(36 + samples.Length * 2);
            w.Write(Encoding.ASCII.GetBytes("WAVEfmt "));
            w.Write(16);
            w.Write((short)1);
            w.Write((short)1);
            w.Write(Rate);
            w.Write(Rate * 2);
            w.Write((short)2);
            w.Write((short)16);
            w.Write(Encoding.ASCII.GetBytes("data"));
            w.Write(samples.Length * 2);
            foreach (var s in samples) {
                w.Write((short)Math.Clamp(MathF.Round(s * 32768f), -32768, 32767));
            }
        }
    }
}

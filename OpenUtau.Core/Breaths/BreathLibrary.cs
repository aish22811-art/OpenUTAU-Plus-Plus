using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using NAudio.Wave;
using NAudio.Wave.SampleProviders;
using OpenUtau.Core.Format;
using OpenUtau.Core.Ustx;
using Serilog;

namespace OpenUtau.Core.Breaths {
    /// <summary>
    /// Breath recordings: the stock sets in Documents\\OpenUTAU++\\BRMF, and a
    /// UTAU voicebank's own breaths.
    /// </summary>
    public static class BreathLibrary {
        public static string Root => Path.Combine(PathManager.Inst.DataPath, "BRMF");

        /// <summary>
        /// Writes the bundled stock breaths to disk. A folder that already exists
        /// is left alone, so the user can replace or delete files.
        /// </summary>
        public static void InstallStock() {
            try {
                var assembly = typeof(BreathLibrary).Assembly;
                foreach (var gender in new[] { "Male", "Female" }) {
                    var folder = Path.Combine(Root, gender);
                    if (Directory.Exists(folder)) {
                        continue;
                    }
                    Directory.CreateDirectory(folder);
                    var prefix = $"BRMF.{gender}.";
                    foreach (var name in assembly.GetManifestResourceNames().Where(n => n.StartsWith(prefix))) {
                        using var input = assembly.GetManifestResourceStream(name)!;
                        using var output = File.Create(Path.Combine(folder, name.Substring(prefix.Length)));
                        input.CopyTo(output);
                    }
                }
            } catch (Exception e) {
                Log.Error(e, "Failed to install stock breaths.");
            }
        }

        public static List<string> Stock(string gender) {
            InstallStock();
            var folder = Path.Combine(Root, gender);
            return Directory.Exists(folder)
                ? Directory.GetFiles(folder, "*.wav").OrderBy(f => f).ToList()
                : new List<string>();
        }

        /// <summary>
        /// Cuts each breath entry of a UTAU voicebank into its own file. Empty if
        /// the bank has none.
        /// </summary>
        public static List<string> FromVoicebank(USinger? singer) {
            var result = new List<string>();
            if (singer == null || !singer.Found
                || (singer.SingerType != USingerType.Classic && singer.SingerType != USingerType.Enunu)) {
                return result;
            }
            singer.EnsureLoaded();
            var id = string.Join("_", singer.Id.Split(Path.GetInvalidFileNameChars()));
            var folder = Path.Combine(Root, "Voicebank", id);
            var seen = new HashSet<string>();
            foreach (var oto in singer.Otos.Where(o => BreathPlanner.IsBreathAlias(o.Alias))) {
                try {
                    if (!File.Exists(oto.File) || !seen.Add($"{oto.File}|{oto.Offset}|{oto.Cutoff}")) {
                        continue;
                    }
                    float[] samples;
                    using (var stream = Wave.OpenFile(oto.File)) {
                        samples = Wave.GetSamples(stream.ToSampleProvider().ToMono(1, 0));
                    }
                    // oto.ini: a negative cutoff counts from the offset, otherwise from the file end.
                    int from = Math.Clamp((int)(oto.Offset * 44.1), 0, samples.Length);
                    int to = oto.Cutoff < 0
                        ? from + (int)(-oto.Cutoff * 44.1)
                        : samples.Length - (int)(oto.Cutoff * 44.1);
                    to = Math.Clamp(to, from, samples.Length);
                    if (to - from < 2205) {
                        continue;
                    }
                    var cut = samples[from..to];
                    float peak = cut.Max(x => Math.Abs(x));
                    if (peak <= 0) {
                        continue;
                    }
                    float gain = 0.25f / peak; // -12 dB, same as the stock set
                    for (int i = 0; i < cut.Length; i++) {
                        float fade = Math.Min(1f, Math.Min(i, cut.Length - 1 - i) / 350f);
                        cut[i] *= gain * fade;
                    }
                    Directory.CreateDirectory(folder);
                    var path = Path.Combine(folder, $"{Path.GetFileName(Path.GetDirectoryName(oto.File))}_{Path.GetFileNameWithoutExtension(oto.File)}_{from}_{to}.wav");
                    if (!File.Exists(path)) {
                        Wave.WriteMono16Wav(path, cut);
                    }
                    result.Add(path);
                } catch (Exception e) {
                    Log.Error(e, $"Failed to read breath {oto.Alias}.");
                }
            }
            return result;
        }
    }
}

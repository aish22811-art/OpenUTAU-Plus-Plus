using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using OpenUtau.Core.Ustx;
using OpenUtau.Core.Util;
using Serilog;
using WanaKanaNet;

namespace OpenUtau.Core.DeepVocal {
    public class DeepVocalSinger : USinger {
        readonly string sksd, ski, skc, displayName;
        readonly List<string> errors = new List<string>();

        public DeepVocalBank? Bank { get; private set; }
        public override string Id => "DeepVocal:" + Path.GetFileName(Location);
        public override string Name => displayName;
        public override Dictionary<string, string> LocalizedNames { get; } = new Dictionary<string, string>();
        public override USingerType SingerType => USingerType.DeepVocal;
        public override string BasePath => PathManager.Inst.SingersPath;
        public override string Location => Path.GetDirectoryName(sksd)!;
        public override string DefaultPhonemizer => "OpenUtau.Core.DefaultPhonemizer";
        public override IList<string> Errors => errors;
        public override IList<USubbank> Subbanks { get; } = new List<USubbank>();

        DeepVocalSinger(string sksd, string ski, string skc) {
            this.sksd = sksd;
            this.ski = ski;
            this.skc = skc;
            using var json = JsonDocument.Parse(File.ReadAllText(sksd));
            displayName = json.RootElement.GetProperty("name").GetString()!;
            found = true;
        }

        public override void EnsureLoaded() {
            if (!Loaded) Reload();
        }

        public override void Reload() {
            try {
                errors.Clear();
                Bank = new DeepVocalBank(ski, skc);
                loaded = true;
            } catch (Exception e) {
                Log.Error(e, $"Failed to load {sksd}");
                errors.Add(e.Message);
            }
        }

        public override bool TryGetOto(string phoneme, out UOto oto) {
            var alias = ToAlias(phoneme);
            if (alias != null) {
                oto = UOto.OfDummy(alias);
                return true;
            }
            oto = default!;
            return false;
        }

        public override bool TryGetMappedOto(string phoneme, int tone, out UOto oto) => TryGetOto(phoneme, out oto);
        public override bool TryGetMappedOto(string phoneme, int tone, string color, out UOto oto) => TryGetOto(phoneme, out oto);

        string? ToAlias(string lyric) {
            if (Bank == null || string.IsNullOrEmpty(lyric)) return null;
            if (Has(lyric)) return lyric;
            var romaji = WanaKana.ToRomaji(lyric);
            return Has(romaji) ? romaji : null;
        }

        bool Has(string alias) => Bank!.Has(alias, "C4") || Bank.Has(alias, "C5");

        public static IEnumerable<USinger> FindAllSingers() {
            var found = new List<USinger>();
            var comparer = OS.IsWindows() ? StringComparer.OrdinalIgnoreCase : StringComparer.Ordinal;
            var roots = PathManager.Inst.SingersPaths
                .Concat(Preferences.GetResourcePaths(Preferences.ResourceCategories.DeepVocal))
                .Where(Directory.Exists)
                .Distinct(comparer);
            var seen = new HashSet<string>(comparer);
            foreach (var root in roots) {
                IEnumerable<string> sksds;
                try {
                    sksds = Directory.GetFiles(root, "*.sksd", SearchOption.AllDirectories);
                } catch (Exception e) {
                    Log.Warning(e, $"Failed to search DeepVocal singers in {root}");
                    continue;
                }
                foreach (var sksd in sksds) {
                    if (!seen.Add(Path.GetFullPath(sksd))) continue;
                    var files = Directory.GetFiles(Path.GetDirectoryName(sksd)!);
                    string? Find(string kind) => files.FirstOrDefault(f =>
                        Path.GetFileName(f).Equals(kind, StringComparison.OrdinalIgnoreCase) ||
                        f.EndsWith("." + kind, StringComparison.OrdinalIgnoreCase));
                    var ski = Find("ski");
                    var skc = Find("skc");
                    if (ski == null || skc == null) {
                        Log.Warning($"{sksd} needs its ski and skc files next to it.");
                        continue;
                    }
                    try {
                        found.Add(new DeepVocalSinger(sksd, ski, skc));
                    } catch (Exception e) {
                        Log.Error(e, $"Failed to read {sksd}");
                    }
                }
            }
            return found;
        }
    }
}

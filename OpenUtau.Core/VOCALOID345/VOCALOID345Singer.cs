using System;
using System.Collections.Generic;
using System.IO;
using System.Text;
using OpenUtau.Classic;
using System.Linq;
using OpenUtau.Core.Ustx;
using OpenUtau.Core.Util;
using Serilog;

namespace OpenUtau.Core.VOCALOID345 {
    /// <summary>A .ddi/.ddb pair rendered by OpenUtau++ itself.</summary>
    public class VOCALOID345Singer : USinger {
        readonly string ddi, id, name;
        readonly List<string> errors = new List<string>();
        readonly List<USubbank> subbanks = new List<USubbank>();

        public VOCALOID345Singer(string ddi) {
            this.ddi = ddi;
            id = "vocaloid345-" + (Path.GetFullPath(ddi).StartsWith(Path.GetFullPath(PathManager.Inst.SingersPath), OS.IsWindows() ? StringComparison.OrdinalIgnoreCase : StringComparison.Ordinal) ? Path.GetRelativePath(PathManager.Inst.SingersPath, ddi) : Path.GetFullPath(ddi)).Replace('\\', '/');
            name = Path.GetFileNameWithoutExtension(ddi).Replace('_', ' ');
            found = true;
            loaded = true;
            subbanks.Add(new USubbank(new Subbank {
                Prefix = string.Empty,
                Suffix = string.Empty,
                ToneRanges = new[] { "C1-B7" },
            }));
        }

        public string Ddi => ddi;
        public override string Id => id;
        public override string Name => name;
        public override Dictionary<string, string> LocalizedNames => new Dictionary<string, string>();
        public override USingerType SingerType => USingerType.VOCALOID345;
        public override string BasePath => Path.GetDirectoryName(ddi)!;
        public override string Author => string.Empty;
        public override string Voice => string.Empty;
        public override string Location => BasePath;
        public override string Version => string.Empty;
        public override string OtherInfo => ddi;
        public override IList<string> Errors => errors;
        public override string DefaultPhonemizer => "OpenUtau.Core.VOCALOID345.VOCALOID345Phonemizer";
        public override Encoding TextFileEncoding => Encoding.UTF8;
        public override IList<USubbank> Subbanks => subbanks;

        public override bool TryGetOto(string phoneme, out UOto oto) {
            // The renderer converts lyrics itself; any text is acceptable here.
            oto = UOto.OfDummy(phoneme);
            return true;
        }

        public static IEnumerable<USinger> FindAllSingers() {
            var found = new List<USinger>();
            var comparer = OS.IsWindows() ? StringComparer.OrdinalIgnoreCase : StringComparer.Ordinal;
            var roots = new[] {
                    Path.Combine(PathManager.Inst.SingersPath, "VOCALOID345"),
                    Path.Combine(PathManager.Inst.SingersPath, "VOCALOID"),
                }
                .Concat(Preferences.GetResourcePaths(Preferences.ResourceCategories.Vocaloid345))
                .Where(Directory.Exists)
                .Distinct(comparer);
            var seen = new HashSet<string>(comparer);
            foreach (var root in roots) {
                IEnumerable<string> ddis;
                try {
                    ddis = Directory.GetFiles(root, "*.ddi", SearchOption.AllDirectories);
                } catch (Exception e) {
                    Log.Warning(e, $"Failed to search VOCALOID345 singers in {root}");
                    continue;
                }
                foreach (var ddi in ddis) {
                    if (!seen.Add(Path.GetFullPath(ddi))) {
                        continue;
                    }
                    if (File.Exists(Path.ChangeExtension(ddi, ".ddb"))) {
                        found.Add(new VOCALOID345Singer(ddi));
                    } else {
                        Log.Warning($"{ddi} has no .ddb next to it.");
                    }
                }
            }
            return found;
        }
    }
}

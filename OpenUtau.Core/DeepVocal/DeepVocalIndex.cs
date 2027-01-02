using System;
using System.Collections.Generic;
using System.IO;
using System.Text;

namespace OpenUtau.Core.DeepVocal {
    public record DvEntry(string Alias, string Pitch, long Offset);

    /// <summary>Reads the sample table of a DeepVocal .ski index.</summary>
    public static class DeepVocalIndex {
        // Record: u32 size, u32 0, string alias, string pitch, u64 offset.
        // A string is a u32 length followed by its bytes; size = alias + pitch + 20.
        public static List<DvEntry> Load(string path) {
            var data = File.ReadAllBytes(path);
            for (int start = 0; start + 8 < data.Length; ++start) {
                var list = TryReadTable(data, start);
                if (list != null) return list;
            }
            throw new InvalidDataException($"No sample table found in {path}");
        }

        static List<DvEntry>? TryReadTable(byte[] d, int p) {
            var list = new List<DvEntry>();
            while (p < d.Length) {
                if (p + 8 > d.Length) return null;
                uint size = BitConverter.ToUInt32(d, p);
                if (BitConverter.ToUInt32(d, p + 4) != 0) return null;
                p += 8;
                if (!TryString(d, ref p, out var alias, out int a) ||
                    !TryString(d, ref p, out var pitch, out int b) ||
                    size != a + b + 20 || p + 8 > d.Length) return null;
                list.Add(new DvEntry(alias, pitch, BitConverter.ToInt64(d, p)));
                p += 8;
            }
            return list.Count > 0 ? list : null;
        }

        static bool TryString(byte[] d, ref int p, out string s, out int len) {
            s = ""; len = 0;
            if (p + 4 > d.Length) return false;
            len = BitConverter.ToInt32(d, p);
            if (len <= 0 || len > 32 || p + 4 + len > d.Length) return false;
            s = Encoding.UTF8.GetString(d, p + 4, len);
            p += 4 + len;
            return true;
        }
    }
}

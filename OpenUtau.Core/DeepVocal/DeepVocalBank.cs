using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace OpenUtau.Core.DeepVocal {
    /// <summary>Markers are header values in analysis hops; their roles are not confirmed yet.</summary>
    public record DvSample(float[] Audio, int SampleRate, int Hop, int[] Markers);

    /// <summary>Reads audio straight from a DeepVocal .skc using the .ski index.</summary>
    public class DeepVocalBank {
        readonly string skc;
        readonly Dictionary<(string, string), long> offsets;

        public DeepVocalBank(string skiPath, string skcPath) {
            skc = skcPath;
            offsets = DeepVocalIndex.Load(skiPath)
                .ToDictionary(e => (e.Alias, e.Pitch), e => e.Offset);
        }

        public bool Has(string alias, string pitch) => offsets.ContainsKey((alias, pitch));

        // Block: u32 size, 10 x i32 header, f32 rate, u32 count, 1 byte, int16 PCM.
        public DvSample Read(string alias, string pitch) {
            using var reader = new BinaryReader(File.OpenRead(skc));
            reader.BaseStream.Position = offsets[(alias, pitch)];
            uint size = reader.ReadUInt32();
            var head = Enumerable.Range(0, 10).Select(_ => reader.ReadInt32()).ToArray();
            int rate = (int)reader.ReadSingle();
            int count = reader.ReadInt32();
            reader.ReadByte();
            if (count <= 0 || count * 2L + 53 > size + 4L) {
                throw new InvalidDataException($"Unexpected sample block for {alias} {pitch}");
            }
            var bytes = reader.ReadBytes(count * 2);
            if (bytes.Length != count * 2) throw new EndOfStreamException();
            var audio = new float[count];
            for (int i = 0; i < count; ++i) {
                audio[i] = BitConverter.ToInt16(bytes, i * 2) / 32768f;
            }
            return new DvSample(audio, rate, head[8], head[0..4]);
        }
    }
}

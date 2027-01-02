// The .ddi reader is a C# port of the read path in Henkan's u2v/pack.py
// (https://github.com/GooberNiko/Henkan, MIT License, Copyright (c) 2026 utau2vocaloid contributors).
using System;
using System.Collections.Generic;
using System.IO;
using System.Text;

namespace OpenUtau.Core.Vocaloid3 {
    /// <summary>One recorded unit: a sustained phoneme (To empty) or a transition between two.</summary>
    public class DdiUnit {
        public string From = string.Empty, To = string.Empty;
        /// <summary>Pitch in cents from A4.</summary>
        public float Pitch;
        /// <summary>Byte position in the .ddb of the first analysis frame's audio (16-bit mono).</summary>
        public long Start;
        /// <summary>Number of 256-sample analysis frames.</summary>
        public int Frames;
        /// <summary>Frame where the second phoneme begins, and where the transition into it ends.</summary>
        public int Boundary, Settled;
    }

    public static class DdiDatabase {
        public static List<DdiUnit> Read(string path) {
            var bytes = File.ReadAllBytes(path);
            var units = new List<DdiUnit>();
            using var r = new BinaryReader(new MemoryStream(bytes), Encoding.Latin1);
            r.BaseStream.Position = Section(bytes, "STA ");
            ReadStationaries(r, units);
            r.BaseStream.Position = Section(bytes, "ART ");
            ReadArticulations(r, units);
            return units;
        }

        /// <summary>Position of the array header that opens the STA or ART section.</summary>
        static long Section(byte[] bytes, string tag) {
            var marker = Encoding.ASCII.GetBytes("\0\0\0\0\0\0\0\0" + tag);
            int at = bytes.AsSpan().IndexOf(marker);
            int arr = at < 0 ? -1 : bytes.AsSpan(0, at).LastIndexOf(Encoding.ASCII.GetBytes("ARR "));
            if (arr < 8) {
                throw new InvalidDataException($"No {tag.Trim()} section: not a VOCALOID3/4 singer index.");
            }
            return arr - 8;
        }

        static void Expect(bool ok) {
            if (!ok) {
                throw new InvalidDataException("Unexpected .ddi layout.");
            }
        }
        static void Tag(BinaryReader r, string tag) => Expect(Encoding.ASCII.GetString(r.ReadBytes(4)) == tag);
        static void Skip(BinaryReader r, int n) => r.BaseStream.Position += n;
        static string Text(BinaryReader r) {
            int n = r.ReadInt32();
            Expect(n >= 0 && n < 4096);
            return Encoding.Latin1.GetString(r.ReadBytes(n));
        }
        static int Array(BinaryReader r) {
            Tag(r, "ARR ");
            Skip(r, 4);
            Expect(r.ReadInt64() == 1);
            return r.ReadInt32();
        }

        static void ReadStationaries(BinaryReader r, List<DdiUnit> units) {
            Expect(r.ReadInt64() == 0);
            Expect(Array(r) == 1);
            Expect(r.ReadInt64() == 0);
            Tag(r, "STA ");
            Skip(r, 4);
            Expect(r.ReadInt64() == 1);
            int phonemes = r.ReadInt32();
            for (int i = 0; i < phonemes; i++) {
                Expect(r.ReadInt64() == 0);
                Tag(r, "STAu");
                Skip(r, 4 + 4 + 4 + 4 + 8);
                int takes = r.ReadInt32();
                var found = new List<DdiUnit>();
                for (int j = 0; j < takes; j++) {
                    Expect(r.ReadInt64() == 0);
                    Tag(r, "STAp");
                    Skip(r, 4 + 4 + 4 + 8);
                    Expect(r.ReadInt16() == 1);
                    float pitch = r.ReadSingle();
                    Skip(r, 4 * 4 + 4 + 4 + 8);
                    Tag(r, "EMPT");
                    Skip(r, 4);
                    Expect(Text(r) == "SND");
                    Skip(r, 4 + 4);
                    Tag(r, "EMPT");
                    Skip(r, 4);
                    Expect(Text(r) == "EpR");
                    Skip(r, 4);
                    int frames = r.ReadInt32();
                    Skip(r, frames * 8);
                    Skip(r, 4 + 2 + 4);
                    long start = r.ReadInt64();
                    Skip(r, 16);
                    Text(r); // take name
                    found.Add(new DdiUnit { Pitch = pitch, Start = start, Frames = frames });
                }
                string phoneme = Text(r);
                foreach (var unit in found) {
                    unit.From = phoneme;
                    units.Add(unit);
                }
            }
        }

        static void ReadArticulations(BinaryReader r, List<DdiUnit> units) {
            Skip(r, 8);
            Expect(Array(r) != 0);
            while (true) {
                long head = r.ReadInt64();
                if (head != 0 && head != -1) {
                    break;
                }
                Tag(r, "ART ");
                ReadBlock(r, units);
            }
        }

        static void ReadBlock(BinaryReader r, List<DdiUnit> units) {
            Skip(r, 4 + 4 + 4 + 4);
            int count = r.ReadInt32();
            var found = new List<DdiUnit>();
            for (int i = 0; i < count; i++) {
                Expect(r.ReadInt64() == 0);
                string tag = Encoding.ASCII.GetString(r.ReadBytes(4));
                if (tag == "ART ") {
                    // Three-phoneme units are read past and not used.
                    ReadBlock(r, new List<DdiUnit>());
                    continue;
                }
                Expect(tag == "ARTu");
                Skip(r, 4 + 4 + 4 + 4 + 8 + 4 + 4);
                int takes = r.ReadInt32();
                var group = new List<DdiUnit>();
                for (int j = 0; j < takes; j++) {
                    Skip(r, 8);
                    Tag(r, "ARTp");
                    Skip(r, 4 + 4 + 4 + 8);
                    Expect(r.ReadInt16() == 1);
                    float pitch = r.ReadSingle();
                    Skip(r, 4 * 4 + 4 + 8);
                    Tag(r, "EMPT");
                    Skip(r, 4);
                    Expect(Text(r) == "SND");
                    Skip(r, 4 + 4);
                    Tag(r, "EMPT");
                    Skip(r, 4);
                    Expect(Text(r) == "EpR");
                    // Some writers put four extra bytes before the frame table.
                    long table = r.BaseStream.Position;
                    int frames = FrameTable(r, table);
                    if (frames < 0) {
                        frames = FrameTable(r, table + 4);
                    }
                    Expect(frames >= 0);
                    Skip(r, 4); // second buffer id
                    r.ReadInt64(); // audio including lead-in
                    long start = r.ReadInt64();
                    int phonemes = r.ReadInt32();
                    var align = new int[Math.Clamp(phonemes, 0, 8) * 4];
                    for (int k = 0; k < align.Length; k++) {
                        align[k] = r.ReadInt32();
                    }
                    Expect(Text(r) == "default");
                    var unit = new DdiUnit { Pitch = pitch, Start = start, Frames = frames };
                    if (phonemes == 2) {
                        unit.Boundary = align[4];
                        unit.Settled = align[7];
                        group.Add(unit);
                    }
                }
                string to = Text(r);
                foreach (var unit in group) {
                    unit.To = to;
                    found.Add(unit);
                }
            }
            string from = Text(r);
            foreach (var unit in found) {
                unit.From = from;
                units.Add(unit);
            }
        }

        /// <summary>Reads count, offsets, sample rate and channels; -1 if they are not at this position.</summary>
        static int FrameTable(BinaryReader r, long at) {
            r.BaseStream.Position = at;
            int count = r.ReadInt32();
            if (count < 0 || at + 4 + count * 8L + 6 > r.BaseStream.Length) {
                return -1;
            }
            Skip(r, count * 8);
            int rate = r.ReadInt32();
            short channels = r.ReadInt16();
            return rate == 44100 && channels == 1 ? count : -1;
        }
    }
}

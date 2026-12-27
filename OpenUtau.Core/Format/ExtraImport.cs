using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Text;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using System.Xml.Linq;
using OpenUtau.Core.Ustx;

namespace OpenUtau.Core.Format {
    /// <summary>Imports VOCALOID (.vprx/.vpr, .vsq), CeVIO (.ccs) and VoiSona (.tssln): notes, lyrics, tempo, meter.</summary>
    public static class ExtraImport {
        public static bool Handles(string file) => Path.GetExtension(file).ToLowerInvariant()
            is ".vpr" or ".vprx" or ".vsq" or ".ccs" or ".tssln";

        public static UProject Load(string file) {
            var project = new UProject();
            Ustx.AddDefaultExpressions(project);
            var tempos = new SortedDictionary<int, double>();
            var meters = new SortedDictionary<int, (int, int)>(); // bar -> beats, unit
            switch (Path.GetExtension(file).ToLowerInvariant()) {
                case ".vsq": Vsq(project, file, tempos, meters); break;
                case ".ccs": Cevio(project, XDocument.Load(file).Root!, file, tempos, meters); break;
                case ".tssln":
                    var bytes = File.ReadAllBytes(file);
                    int i = 0;
                    Cevio(project, Tree(bytes, ref i), file, tempos, meters);
                    break;
                default: Vpr(project, file, tempos, meters); break;
            }
            if (!tempos.ContainsKey(0)) tempos[0] = tempos.Count > 0 ? tempos.First().Value : 120;
            if (!meters.ContainsKey(0)) meters[0] = (4, 4);
            project.tempos = tempos.Select(t => new UTempo(t.Key, t.Value)).ToList();
            project.timeSignatures = meters.Select(m => new UTimeSignature(m.Key, m.Value.Item1, m.Value.Item2)).ToList();
            project.FilePath = file;
            project.Saved = false;
            project.AfterLoad();
            project.ValidateFull();
            return project;
        }

        private static UTrack AddTrack(UProject project, string name) {
            var track = new UTrack(project) {
                TrackNo = project.tracks.Count, TrackName = name, Singer = USinger.CreateMissing("")
            };
            project.tracks.Add(track);
            return track;
        }

        private static void AddPart(UProject project, UTrack track, int position,
            IEnumerable<(int pos, int dur, int tone, string lyric)> notes, int minDuration = 0) {
            var part = new UVoicePart { name = track.TrackName, trackNo = track.TrackNo, position = position };
            int end = minDuration;
            foreach (var n in notes.Where(n => n.dur > 0 && n.pos >= 0)) {
                var note = project.CreateNote(n.tone, n.pos, n.dur);
                note.lyric = n.lyric is "-" or "ー" ? "+~" : n.lyric;
                part.notes.Add(note);
                end = Math.Max(end, n.pos + n.dur);
            }
            if (part.notes.Count == 0) return;
            part.Duration = end;
            project.parts.Add(part);
        }

        private static void AddAudio(UProject project, string name, string path, int position) {
            var track = AddTrack(project, name);
            var part = new UWavePart { name = name, FilePath = path, position = position, trackNo = track.TrackNo };
            part.Load(project);
            project.parts.Add(part);
        }

        // ---------- VOCALOID5/6/7 ----------
        private static void Vpr(UProject project, string file,
            SortedDictionary<int, double> tempos, SortedDictionary<int, (int, int)> meters) {
            using var zip = ZipFile.OpenRead(file);
            var entry = zip.Entries.First(e => e.FullName.Replace('\\', '/').EndsWith("sequence.json"));
            using var stream = entry.Open();
            var root = JsonNode.Parse(stream)!;
            static int Int(JsonNode? n) => (int)(n?.GetValue<double>() ?? 0);
            static IEnumerable<JsonNode> List(JsonNode? n) => n?.AsArray().Select(x => x!) ?? Enumerable.Empty<JsonNode>();
            var master = root["masterTrack"];
            foreach (var t in List(master?["tempo"]?["events"])) tempos[Int(t["pos"])] = Int(t["value"]) / 100.0;
            foreach (var m in List(master?["timeSig"]?["events"])) meters[Int(m["bar"])] = (Int(m["numer"]), Int(m["denom"]));
            foreach (var t in List(root["tracks"])) {
                string name = t["name"]?.GetValue<string>() ?? "Track";
                UTrack? voice = null;
                foreach (var p in List(t["parts"])) {
                    int pos = Int(p["pos"]);
                    var wav = p["wav"]?["name"]?.GetValue<string>();
                    if (wav != null) {
                        var audio = zip.Entries.FirstOrDefault(e => e.FullName.Replace('\\', '/').EndsWith("/" + wav));
                        if (audio == null) continue;
                        // Extract next to the project file so the audio part has a real path.
                        var dir = Path.Combine(Path.GetDirectoryName(Path.GetFullPath(file))!,
                            Path.GetFileNameWithoutExtension(file) + "_audio");
                        Directory.CreateDirectory(dir);
                        var target = Path.Combine(dir, Path.GetFileName(wav));
                        if (!File.Exists(target)) audio.ExtractToFile(target);
                        AddAudio(project, name, target, pos);
                        // Skip the trimmed head of the audio region (milliseconds).
                        var wavePart = (UWavePart)project.parts.Last();
                        double beginMs = Math.Max(0, p["region"]?["begin"]?.GetValue<double>() ?? 0);
                        double bpm = tempos.Count > 0 ? tempos.First().Value : 120;
                        wavePart.skip = (int)(beginMs * bpm * project.resolution / 60000);
                        continue;
                    }
                    var notes = List(p["notes"]).Select(n =>
                        (Int(n["pos"]), Int(n["duration"]), Int(n["number"]), n["lyric"]?.GetValue<string>() ?? "a")).ToList();
                    if (notes.Count == 0) continue;
                    voice ??= AddTrack(project, name);
                    AddPart(project, voice, pos, notes, Int(p["duration"]));
                }
            }
        }

        // ---------- VOCALOID2 (.vsq): MIDI with INI text in meta events ----------
        private static void Vsq(UProject project, string file,
            SortedDictionary<int, double> tempos, SortedDictionary<int, (int, int)> meters) {
            var sjis = Encoding.GetEncoding("shift_jis");
            var b = File.ReadAllBytes(file);
            int Be(int at, int n) { int v = 0; for (int k = 0; k < n; k++) v = v << 8 | b[at + k]; return v; }
            int division = Be(12, 2);
            int Scale(long t) => (int)(t * project.resolution / division);
            var texts = new List<List<byte>>();
            var sigs = new SortedDictionary<int, (int, int)>(); // tick -> meter
            for (int at = 8 + Be(4, 4); at + 8 <= b.Length;) {
                int i = at + 8, end = Math.Min(b.Length, i + Be(at + 4, 4));
                at = end;
                long tick = 0;
                int status = 0;
                var text = new List<byte>();
                int Var() { int v = 0; byte c; do { c = b[i++]; v = v << 7 | (c & 127); } while (c >= 128); return v; }
                while (i < end) {
                    tick += Var();
                    int s = b[i] >= 128 ? b[i++] : status;
                    if (s == 0xFF) {
                        int type = b[i++], len = Var();
                        if (type == 1) {
                            // Payload is "DM:0000:<chunk>".
                            int colon = Array.IndexOf(b, (byte)':', Math.Min(i + 3, i + len), Math.Max(0, len - 3));
                            if (colon >= 0) text.AddRange(b.Skip(colon + 1).Take(i + len - colon - 1));
                        } else if (type == 0x51) {
                            tempos[Scale(tick)] = 60000000.0 / Be(i, 3);
                        } else if (type == 0x58) {
                            sigs[Scale(tick)] = (b[i], 1 << b[i + 1]);
                        }
                        i += len;
                    } else if (s >= 0xF0) {
                        int len = Var();
                        i += len;
                    } else {
                        status = s;
                        i += (s & 0xF0) is 0xC0 or 0xD0 ? 1 : 2;
                    }
                }
                if (text.Count > 0) texts.Add(text);
            }
            int bar = 0, lastTick = 0;
            var last = (4, 4);
            foreach (var sig in sigs) {
                bar += (sig.Key - lastTick) / (project.resolution * 4 * last.Item1 / last.Item2);
                lastTick = sig.Key;
                last = sig.Value;
                meters[bar] = last;
            }
            foreach (var bytes in texts) {
                var sections = new Dictionary<string, Dictionary<string, string>>();
                var events = new List<(int tick, string id)>();
                string section = "";
                foreach (var line in sjis.GetString(bytes.ToArray()).Split('\n').Select(l => l.TrimEnd('\r'))) {
                    if (line.StartsWith('[') && line.EndsWith(']')) {
                        section = line[1..^1];
                        sections[section] = new Dictionary<string, string>();
                        continue;
                    }
                    var kv = line.Split('=', 2);
                    if (kv.Length != 2 || section == "") continue;
                    if (section == "EventList") {
                        if (int.TryParse(kv[0], out var t)) {
                            events.AddRange(kv[1].Split(',').Select(id => (t, id)));
                        }
                    } else {
                        sections[section][kv[0]] = kv[1];
                    }
                }
                var notes = new List<(int, int, int, string)>();
                foreach (var (t, id) in events) {
                    if (!sections.TryGetValue(id, out var e) || e.GetValueOrDefault("Type") != "Anote") continue;
                    var lyric = "a";
                    if (e.TryGetValue("LyricHandle", out var h) && sections.TryGetValue(h, out var handle)
                        && handle.TryGetValue("L0", out var l0)) {
                        lyric = l0.Split(',')[0].Trim('"');
                    }
                    notes.Add((Scale(t), Scale(long.Parse(e["Length"])), int.Parse(e["Note#"]), lyric));
                }
                var name = sections.GetValueOrDefault("Common")?.GetValueOrDefault("Name") ?? "Track";
                if (notes.Count > 0) AddPart(project, AddTrack(project, name), 0, notes);
            }
        }

        // ---------- CeVIO .ccs and VoiSona .tssln share the same score elements ----------
        private static void Cevio(UProject project, XElement root, string file,
            SortedDictionary<int, double> tempos, SortedDictionary<int, (int, int)> meters) {
            static double Num(XElement e, string key, double fallback = 0) =>
                double.TryParse((string?)e.Attribute(key), NumberStyles.Float, CultureInfo.InvariantCulture, out var v) ? v : fallback;
            // CeVIO clocks are 960 per quarter note; USTx uses 480.
            int Tick(XElement e, string key) => (int)(Num(e, key) * project.resolution / 960);

            foreach (var sound in root.Descendants("Sound").Where(e => e.Attribute("Tempo") != null)) {
                tempos[Tick(sound, "Clock")] = Num(sound, "Tempo", 120);
            }
            int bar = 0, lastTick = 0;
            var last = (4, 4);
            foreach (var time in root.Descendants("Time").Where(e => e.Attribute("Beats") != null)
                .OrderBy(e => Num(e, "Clock"))) {
                int tick = Tick(time, "Clock");
                bar += (tick - lastTick) / (project.resolution * 4 * last.Item1 / last.Item2);
                lastTick = tick;
                last = ((int)Num(time, "Beats", 4), (int)Num(time, "BeatType", 4));
                meters[bar] = last;
            }
            var names = root.Descendants("Group").Where(g => g.Attribute("Id") != null)
                .GroupBy(g => (string)g.Attribute("Id")!)
                .ToDictionary(g => g.Key, g => (string?)g.First().Attribute("Name") ?? "Track");
            // .ccs keeps one <Unit> per part; .tssln keeps one <Track> per singer.
            var units = root.Descendants("Unit").ToList();
            if (units.Count == 0) units = root.Descendants("Track").ToList();
            var tracks = new Dictionary<string, UTrack>();
            foreach (var unit in units) {
                var group = (string?)unit.Attribute("Group");
                var name = group != null ? names.GetValueOrDefault(group, "Track") : (string?)unit.Attribute("Name") ?? "Track";
                var audio = (string?)unit.Attribute("FilePath");
                if (audio != null) {
                    var path = Path.Combine(Path.GetDirectoryName(Path.GetFullPath(file))!, audio);
                    int start = TimeSpan.TryParse((string?)unit.Attribute("StartTime"), CultureInfo.InvariantCulture, out var ts)
                        ? (int)(ts.TotalMinutes * (tempos.Count > 0 ? tempos.First().Value : 120) * project.resolution) : 0;
                    AddAudio(project, name, path, start);
                    continue;
                }
                var notes = unit.Descendants("Note").Select(n => (
                    Tick(n, "Clock"), Tick(n, "Duration"),
                    ((int)Num(n, "PitchOctave") + 1) * 12 + (int)Num(n, "PitchStep"),
                    (string?)n.Attribute("Lyric") ?? "a")).ToList();
                if (notes.Count == 0) continue;
                var key = group ?? tracks.Count.ToString();
                if (!tracks.TryGetValue(key, out var track)) tracks[key] = track = AddTrack(project, name);
                AddPart(project, track, 0, notes);
            }
        }

        // Reads a JUCE binary ValueTree (.tssln) into XML elements, including nested plugin state.
        private static XElement Tree(byte[] b, ref int i) {
            var element = new XElement(Text(b, ref i));
            for (int n = Packed(b, ref i); n > 0; n--) {
                var key = Text(b, ref i);
                int size = Packed(b, ref i);
                if (size == 0) continue;
                int marker = b[i], start = i + 1, length = size - 1;
                i += size;
                if (marker == 1) element.SetAttributeValue(key, BitConverter.ToInt32(b, start));
                else if (marker == 6) element.SetAttributeValue(key, BitConverter.ToInt64(b, start));
                else if (marker == 4) element.SetAttributeValue(key, BitConverter.ToDouble(b, start).ToString(CultureInfo.InvariantCulture));
                else if (marker == 5) element.SetAttributeValue(key, Regex.Replace(
                    Encoding.UTF8.GetString(b, start, length).TrimEnd('\0'), @"[\x00-\x08\x0B\x0C\x0E-\x1F]", ""));
                else if (marker == 8 && key == "PluginData") {
                    var blob = b.AsSpan(start, length).ToArray();
                    int j = 0;
                    element.Add(Tree(blob, ref j));
                }
            }
            for (int n = Packed(b, ref i); n > 0; n--) element.Add(Tree(b, ref i));
            return element;
        }

        private static string Text(byte[] b, ref int i) {
            int end = Array.IndexOf(b, (byte)0, i);
            var s = Encoding.UTF8.GetString(b, i, end - i);
            i = end + 1;
            return s;
        }

        private static int Packed(byte[] b, ref int i) {
            int count = b[i++] & 127, value = 0;
            for (int k = 0; k < count; k++) value |= b[i++] << (8 * k);
            return value;
        }
    }
}

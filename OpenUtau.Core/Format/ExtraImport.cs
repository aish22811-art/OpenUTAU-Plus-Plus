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

        private static UVoicePart AddPart(UProject project, UTrack track, int position,
            IEnumerable<(int pos, int dur, int tone, string lyric)> notes, int minDuration = 0) {
            var part = new UVoicePart { name = track.TrackName, trackNo = track.TrackNo, position = position };
            int end = minDuration;
            foreach (var n in notes.Where(n => n.dur > 0 && n.pos >= 0)) {
                var note = project.CreateNote(n.tone, n.pos, n.dur);
                note.lyric = n.lyric is "-" or "ー" ? "+~" : n.lyric;
                part.notes.Add(note);
                end = Math.Max(end, n.pos + n.dur);
            }
            if (part.notes.Count == 0) return part;
            part.Duration = end;
            project.parts.Add(part);
            return part;
        }

        private static void WriteStepCurve(UProject project, UVoicePart part, string abbr, List<(int t, int v)> points) {
            if (points.Count == 0) return;
            if (!project.expressions.TryGetValue(abbr, out var desc)) {
                return;
            }
            var curve = part.curves.Find(c => c.abbr == abbr);
            if (curve == null) {
                curve = new UCurve(desc);
                part.curves.Add(curve);
            }
            points.Sort((a, b) => a.t.CompareTo(b.t));
            int? lastT = null;
            int? lastV = null;
            foreach (var (t, rawV) in points) {
                int v = Math.Clamp(rawV, (int)desc.min, (int)desc.max);
                if (t > 0 && lastV.HasValue && lastT.HasValue && t - UCurve.interval > lastT.Value) {
                    curve.Set(t - UCurve.interval, lastV.Value, lastT.Value, 0);
                    curve.Set(t, v, t - UCurve.interval, 0);
                } else {
                    curve.Set(t, v, lastT ?? t, 0);
                }
                lastT = t;
                lastV = v;
            }
            if (lastV.HasValue && lastT.HasValue && part.Duration > lastT.Value) {
                curve.Set(part.Duration, lastV.Value, lastT.Value, 0);
            }
        }

        private static void WritePitchBendCurve(UProject project, UVoicePart part,
            List<(int t, int v)> pitList, List<(int t, int v)> pbsList) {
            if (pitList.Count == 0) return;
            const int defaultPbs = 2;
            pbsList.Sort((a, b) => a.t.CompareTo(b.t));
            pitList.Sort((a, b) => a.t.CompareTo(b.t));
            var pitdPoints = new List<(int t, int v)>();
            foreach (var (t, pitVal) in pitList) {
                float norm = pitVal < 0 ? pitVal / 8192f : pitVal / 8191f;
                int pbs = defaultPbs;
                for (int k = pbsList.Count - 1; k >= 0; k--) {
                    if (pbsList[k].t <= t) {
                        pbs = pbsList[k].v;
                        break;
                    }
                }
                int cents = Math.Clamp((int)Math.Round(norm * pbs * 100f), -1200, 1200);
                pitdPoints.Add((t, cents));
            }
            WriteStepCurve(project, part, Ustx.PITD, pitdPoints);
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
                    var rawNotes = List(p["notes"]).ToList();
                    if (rawNotes.Count == 0) continue;
                    voice ??= AddTrack(project, name);
                    var part = new UVoicePart { name = name, trackNo = voice.TrackNo, position = pos };
                    int end = Int(p["duration"]);
                    foreach (var n in rawNotes) {
                        int nPos = Int(n["pos"]);
                        int nDur = Int(n["duration"]);
                        if (nDur <= 0 || nPos < 0) continue;
                        var note = project.CreateNote(Int(n["number"]), nPos, nDur);
                        string lyric = n["lyric"]?.GetValue<string>() ?? "a";
                        string phoneme = n["phoneme"]?.GetValue<string>()?.Trim() ?? string.Empty;
                        bool isLocked = n["isProtected"]?.GetValue<bool>() == true;
                        if (lyric is "-" or "ー") {
                            note.lyric = "+~";
                        } else if (isLocked && !string.IsNullOrEmpty(phoneme)) {
                            note.lyric = $"{lyric}[{phoneme}]";
                        } else {
                            note.lyric = lyric;
                        }
                        if (n["velocity"] != null) {
                            note.phonemeExpressions.Add(new UExpression(Ustx.VEL) {
                                index = 0,
                                value = Math.Clamp(Int(n["velocity"]) * 100 / 64, 0, 200),
                            });
                        }
                        var singing = n["singing"];
                        if (singing?["accent"] != null) {
                            note.phonemeExpressions.Add(new UExpression(Ustx.ATK) {
                                index = 0,
                                value = Math.Clamp(Int(singing["accent"]) * 2, 0, 200),
                            });
                        }
                        if (singing?["decay"] != null) {
                            note.phonemeExpressions.Add(new UExpression(Ustx.DEC) {
                                index = 0,
                                value = Math.Clamp(Math.Max(0, Int(singing["decay"]) - 50), 0, 100),
                            });
                        }
                        if (singing?["opening"] != null) {
                            note.phonemeExpressions.Add(new UExpression(Ustx.OPE) {
                                index = 0,
                                value = Math.Clamp(Int(singing["opening"]), 0, 127),
                            });
                        }
                        part.notes.Add(note);
                        end = Math.Max(end, nPos + nDur);
                    }
                    if (part.notes.Count == 0) continue;
                    part.Duration = end;
                    project.parts.Add(part);

                    // Preserve VPR/VPRX controllers (pitch, dynamics, gender, breathiness, brightness, clearness, opening, etc.).
                    var pitList = new List<(int t, int v)>();
                    var pbsList = new List<(int t, int v)>();
                    var ccCurves = new Dictionary<string, List<(int t, int v)>>();
                    void AddVprCc(string abbr, int t, int v) {
                        if (!ccCurves.TryGetValue(abbr, out var list)) {
                            ccCurves[abbr] = list = new List<(int t, int v)>();
                        }
                        list.Add((t, v));
                    }
                    foreach (var ctrl in List(p["controllers"])) {
                        string? ctrlName = ctrl["name"]?.GetValue<string>();
                        if (string.IsNullOrEmpty(ctrlName)) continue;
                        foreach (var ev in List(ctrl["events"])) {
                            int evTick = Int(ev["pos"]);
                            int evVal = Int(ev["value"]);
                            switch (ctrlName) {
                                case "pitchBend": pitList.Add((evTick, evVal)); break;
                                case "pitchBendSens": pbsList.Add((evTick, evVal)); break;
                                case "dynamics": {
                                    int d = evVal - 64;
                                    AddVprCc(Ustx.DYN, evTick, (int)(d < 0 ? d / 64.0 * 240 : d / 63.0 * 120));
                                    break;
                                }
                                case "breathiness": AddVprCc(Ustx.BREC, evTick, (int)Math.Round((evVal - 64) / 64.0 * 100.0)); break;
                                case "brightness": AddVprCc(Ustx.BRIC, evTick, (int)Math.Round((evVal - 64) / 64.0 * 100.0)); break;
                                case "clearness": AddVprCc(Ustx.CLRC, evTick, (int)Math.Round((evVal - 64) / 64.0 * 100.0)); break;
                                case "gender": AddVprCc(Ustx.GENC, evTick, (int)Math.Round((evVal - 64) / 64.0 * 100.0)); break;
                                case "opening": AddVprCc(Ustx.OPE, evTick, evVal); break;
                                case "growl": AddVprCc(Ustx.GRWC, evTick, (int)Math.Round(evVal / 127.0 * 100.0)); break;
                                case "air":
                                    if (!project.expressions.ContainsKey("v6ai")) {
                                        project.RegisterExpression(new UExpressionDescriptor("air (curve)", "v6ai", -100, 100, 0) { type = UExpressionType.Curve });
                                    }
                                    AddVprCc("v6ai", evTick, evVal);
                                    break;
                                case "character":
                                    if (!project.expressions.ContainsKey("v6ch")) {
                                        project.RegisterExpression(new UExpressionDescriptor("character (curve)", "v6ch", -64, 63, 0) { type = UExpressionType.Curve });
                                    }
                                    AddVprCc("v6ch", evTick, evVal);
                                    break;
                                case "expression":
                                    if (!project.expressions.ContainsKey("v6ex")) {
                                        project.RegisterExpression(new UExpressionDescriptor("expression (curve)", "v6ex", 0, 100, 50) { type = UExpressionType.Curve });
                                    }
                                    AddVprCc("v6ex", evTick, evVal);
                                    break;
                            }
                        }
                    }
                    WritePitchBendCurve(project, part, pitList, pbsList);
                    foreach (var kv in ccCurves) {
                        WriteStepCurve(project, part, kv.Key, kv.Value);
                    }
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
                if (notes.Count > 0) {
                    var part = AddPart(project, AddTrack(project, name), 0, notes);
                    List<(int t, int v)> ParseBp(string sectionName) {
                        var list = new List<(int t, int v)>();
                        if (sections.TryGetValue(sectionName, out var sec)) {
                            foreach (var kv in sec) {
                                if (int.TryParse(kv.Key, out var t) && int.TryParse(kv.Value, out var v)) {
                                    list.Add((Scale(t), v));
                                }
                            }
                        }
                        return list;
                    }
                    WritePitchBendCurve(project, part, ParseBp("PitchBendBPList"), ParseBp("PitchBendSensBPList"));
                    WriteStepCurve(project, part, Ustx.DYN, ParseBp("DynamicsBPList").Select(p => {
                        int d = p.v - 64;
                        return (p.t, (int)(d < 0 ? d / 64.0 * 240 : d / 63.0 * 120));
                    }).ToList());
                    WriteStepCurve(project, part, Ustx.BREC, ParseBp("BreathinessBPList").Select(p => (p.t, (int)Math.Round((p.v - 64) / 64.0 * 100.0))).ToList());
                    WriteStepCurve(project, part, Ustx.BRIC, ParseBp("BrightnessBPList").Select(p => (p.t, (int)Math.Round((p.v - 64) / 64.0 * 100.0))).ToList());
                    WriteStepCurve(project, part, Ustx.CLRC, ParseBp("ClearnessBPList").Select(p => (p.t, (int)Math.Round((p.v - 64) / 64.0 * 100.0))).ToList());
                    WriteStepCurve(project, part, Ustx.GENC, ParseBp("GenderFactorBPList").Select(p => (p.t, (int)Math.Round((p.v - 64) / 64.0 * 100.0))).ToList());
                    WriteStepCurve(project, part, Ustx.OPE, ParseBp("OpeningBPList"));
                }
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

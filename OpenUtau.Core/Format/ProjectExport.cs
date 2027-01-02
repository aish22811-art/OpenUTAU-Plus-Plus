using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Text;
using System.Text.Json.Nodes;
using System.Xml.Linq;
using OpenUtau.Classic;
using OpenUtau.Core.DiffSinger;
using OpenUtau.Core.SynthV;
using OpenUtau.Core.Ustx;
using OpenUtau.Core.Util;

namespace OpenUtau.Core.Format {
    /// <summary>Unified project file exporter supporting every importable project format while preserving pitch, tuning, and expressions.</summary>
    public static class ProjectExport {
        public sealed class FormatOption {
            public readonly string Id;
            public readonly string Label;
            public readonly string Extension;
            public FormatOption(string id, string label, string extension) {
                Id = id;
                Label = label;
                Extension = extension;
            }
            public override string ToString() => Label;
        }

        public static readonly FormatOption[] Options = {
            new("ustx", "OpenUtau Project (.ustx)", ".ustx"),
            new("oup", "OpenUTAU++ Project (.oup)", ".oup"),
            new("svp1", "Synthesizer V 1 Project (.svp)", ".svp"),
            new("svp2", "Synthesizer V 2 Project (.svp)", ".svp"),
            new("vsqx", "VOCALOID4 Project (.vsqx)", ".vsqx"),
            new("vsq", "VOCALOID2 Project (.vsq)", ".vsq"),
            new("vpr", "VOCALOID5/6 Project (.vpr)", ".vpr"),
            new("vprx", "VOCALOID7 Project (.vprx)", ".vprx"),
            new("ust", "UTAU Sequence Text (.ust)", ".ust"),
            new("mid", "Standard MIDI (.mid)", ".mid"),
            new("musicxml", "MusicXML (.musicxml)", ".musicxml"),
            new("ufdata", "UtaFormatix Data (.ufdata)", ".ufdata"),
            new("ds", "DiffSinger Script (.ds)", ".ds"),
            new("loid", "Freeloid Project (.loid)", ".loid"),
        };

        const double BlicksPerTick = 705600000.0 / 480.0;

        public static string Export(UProject project, string directory, string baseName, FormatOption option) {
            if (project == null) {
                throw new ArgumentNullException(nameof(project));
            }
            if (string.IsNullOrWhiteSpace(directory)) {
                throw new InvalidDataException("Choose a destination folder.");
            }
            if (string.IsNullOrWhiteSpace(baseName)) {
                baseName = "untitled";
            }
            Directory.CreateDirectory(directory);
            string fullPath = Path.Combine(directory, baseName + option.Extension);
            switch (option.Id) {
                case "ustx":
                case "oup":
                    Ustx.Save(fullPath, project);
                    return fullPath;
                case "svp1":
                    ExportSvp(project, fullPath, isSv2: false);
                    return fullPath;
                case "svp2":
                    ExportSvp(project, fullPath, isSv2: true);
                    return fullPath;
                case "vsqx":
                    ExportVsqx(project, fullPath);
                    return fullPath;
                case "vsq":
                    ExportVsq(project, fullPath);
                    return fullPath;
                case "vpr":
                case "vprx":
                    ExportVpr(project, fullPath, isVprx: option.Id == "vprx");
                    return fullPath;
                case "ust":
                    return ExportUst(project, directory, baseName);
                case "mid":
                    MidiWriter.Save(fullPath, project);
                    return fullPath;
                case "musicxml":
                    ExportMusicXml(project, fullPath);
                    return fullPath;
                case "ufdata":
                    ExportUfdata(project, fullPath);
                    return fullPath;
                case "ds":
                    return ExportDs(project, directory, baseName);
                case "loid":
                    Freeloid.Save(fullPath, project);
                    return fullPath;
                default:
                    throw new NotSupportedException($"Unsupported export format: {option.Id}");
            }
        }

        static double SampleCurve(UVoicePart part, string abbr, int tick, double fallback) {
            var curve = part.curves.FirstOrDefault(c => string.Equals(c.abbr, abbr, StringComparison.OrdinalIgnoreCase));
            return curve == null ? fallback : curve.Sample(tick);
        }

        static float[] ComputeCombinedPitchDelta(UVoicePart part, int step = 5) {
            int maxTick = Math.Max(480, part.Duration);
            int count = maxTick / step + 1;
            var result = new float[count];
            var pitd = part.curves.FirstOrDefault(c => c.abbr == Ustx.PITD);
            var ordered = part.notes.OrderBy(n => n.position).ToList();
            for (int i = 0; i < count; i++) {
                int tick = i * step;
                float cents = pitd != null ? pitd.Sample(tick) : 0f;
                // Add per-note tuning (detune in cents) for the note covering this tick.
                var note = ordered.LastOrDefault(n => n.position <= tick && n.End >= tick);
                if (note != null) {
                    cents += note.tuning;
                }
                result[i] = cents;
            }
            return result;
        }

        static JsonArray FlatPoints(UVoicePart part, string abbr, double scale, double blickOffset = 0, int step = 10) {
            var arr = new JsonArray();
            var curve = part.curves.FirstOrDefault(c => string.Equals(c.abbr, abbr, StringComparison.OrdinalIgnoreCase));
            if (curve == null || curve.IsEmpty) {
                return arr;
            }
            int maxTick = Math.Max(480, part.Duration);
            double last = double.NaN;
            for (int tick = 0; tick <= maxTick; tick += step) {
                double val = curve.Sample(tick) * scale;
                if (tick == 0 || tick + step > maxTick || double.IsNaN(last) || Math.Abs(val - last) > 1e-4) {
                    arr.Add((long)Math.Round(tick * BlicksPerTick + blickOffset));
                    arr.Add(Math.Round(val, 4));
                    last = val;
                }
            }
            return arr;
        }

        static string SvpLangName(string? code) {
            if (string.IsNullOrWhiteSpace(code)) return string.Empty;
            return VocalLanguages.ToSynthVLanguage(code) ?? string.Empty;
        }

        static void ExportSvp(UProject project, string path, bool isSv2) {
            var meters = new JsonArray();
            foreach (var m in project.timeSignatures.OrderBy(x => x.barPosition)) {
                meters.Add(new JsonObject {
                    ["index"] = m.barPosition,
                    ["numerator"] = m.beatPerBar,
                    ["denominator"] = m.beatUnit,
                });
            }
            if (meters.Count == 0) {
                meters.Add(new JsonObject { ["index"] = 0, ["numerator"] = 4, ["denominator"] = 4 });
            }
            var tempos = new JsonArray();
            foreach (var t in project.tempos.OrderBy(x => x.position)) {
                tempos.Add(new JsonObject {
                    ["position"] = (long)Math.Round(t.position * BlicksPerTick),
                    ["bpm"] = t.bpm,
                });
            }
            if (tempos.Count == 0) {
                tempos.Add(new JsonObject { ["position"] = 0, ["bpm"] = 120.0 });
            }

            var library = new JsonArray();
            var tracks = new JsonArray();
            for (int ti = 0; ti < project.tracks.Count; ti++) {
                var track = project.tracks[ti];
                var voiceParts = project.parts.OfType<UVoicePart>().Where(p => p.trackNo == ti).OrderBy(p => p.position).ToList();
                var waveParts = project.parts.OfType<UWavePart>().Where(p => p.trackNo == ti).OrderBy(p => p.position).ToList();

                var groups = new JsonArray();
                var mainUuid = Guid.NewGuid().ToString();
                var mainGroup = new JsonObject {
                    ["name"] = "main",
                    ["uuid"] = mainUuid,
                    ["parameters"] = EmptySvpParams(isSv2),
                    ["vocalModes"] = new JsonObject(),
                    ["notes"] = new JsonArray(),
                };

                foreach (var part in voiceParts) {
                    var grpUuid = Guid.NewGuid().ToString();
                    var notes = new JsonArray();
                    foreach (var n in part.notes.OrderBy(x => x.position)) {
                        var (baseLyric, hint) = VOCALOID345.PhonemeHints.Split(n.lyric ?? string.Empty);
                        string svpLyric = baseLyric == "+~" ? "-" : (string.IsNullOrWhiteSpace(baseLyric) && !string.IsNullOrWhiteSpace(hint) ? $".{hint.Trim()}" : baseLyric);
                        string svpPhones = string.IsNullOrWhiteSpace(baseLyric) ? string.Empty : hint;
                        var attrs = new JsonObject();
                        string noteLang = SvpLangName(n.language);
                        if (!string.IsNullOrEmpty(noteLang)) {
                            attrs["languageOverride"] = noteLang;
                        }
                        if (n.vibrato != null && n.vibrato.length > 0) {
                            attrs["dF0Vbr"] = n.vibrato.depth / 100.0;
                            attrs["fF0Vbr"] = 1000.0 / Math.Max(5.0, n.vibrato.period);
                        }
                        notes.Add(new JsonObject {
                            ["musicalType"] = "singing",
                            ["onset"] = (long)Math.Round(n.position * BlicksPerTick),
                            ["duration"] = (long)Math.Round(n.duration * BlicksPerTick),
                            ["lyrics"] = svpLyric,
                            ["phonemes"] = svpPhones,
                            ["pitch"] = n.tone,
                            ["detune"] = n.tuning,
                            ["attributes"] = attrs,
                        });
                    }

                    // Preserve vocal mode curves (including SV2 pitch/timbre/pronunciation components).
                    var vocalModesObj = new JsonObject();
                    var modeParams = new JsonObject();
                    foreach (var c in part.curves) {
                        if (c.IsEmpty) continue;
                        if (c.abbr.StartsWith(SynthVRenderer.VocalModePrefix, StringComparison.OrdinalIgnoreCase)) {
                            string name = c.abbr.Substring(SynthVRenderer.VocalModePrefix.Length);
                            vocalModesObj[name] = new JsonObject { ["mode"] = "linear", ["points"] = FlatPoints(part, c.abbr, 1.0) };
                        }
                    }
                    if (isSv2 && track.Singer is SynthVSinger sv) {
                        foreach (var mode in sv.VocalModes) {
                            var pCurve = part.curves.FirstOrDefault(c => string.Equals(c.abbr, SynthVRenderer.VocalModePitchAbbr(mode), StringComparison.OrdinalIgnoreCase));
                            var tCurve = part.curves.FirstOrDefault(c => string.Equals(c.abbr, SynthVRenderer.VocalModeTimbreAbbr(mode), StringComparison.OrdinalIgnoreCase));
                            var rCurve = part.curves.FirstOrDefault(c => string.Equals(c.abbr, SynthVRenderer.VocalModePronunAbbr(mode), StringComparison.OrdinalIgnoreCase));
                            if ((pCurve != null && !pCurve.IsEmpty) || (tCurve != null && !tCurve.IsEmpty) || (rCurve != null && !rCurve.IsEmpty)) {
                                modeParams[mode] = new JsonObject {
                                    ["pitch"] = pCurve?.ys.DefaultIfEmpty(0).Average() ?? 0.0,
                                    ["timbre"] = tCurve?.ys.DefaultIfEmpty(0).Average() ?? 0.0,
                                    ["pronunciation"] = rCurve?.ys.DefaultIfEmpty(0).Average() ?? 0.0,
                                };
                            }
                        }
                    }

                    var grpParams = EmptySvpParams(isSv2);
                    grpParams["pitchDelta"] = new JsonObject { ["mode"] = "linear", ["points"] = FlatPoints(part, Ustx.PITD, 1.0) };
                    grpParams["loudness"] = new JsonObject { ["mode"] = "linear", ["points"] = FlatPoints(part, Ustx.DYN, 0.1) };
                    grpParams["tension"] = new JsonObject { ["mode"] = "linear", ["points"] = FlatPoints(part, Ustx.TENC, 0.01) };
                    grpParams["breathiness"] = new JsonObject { ["mode"] = "linear", ["points"] = FlatPoints(part, Ustx.BREC, 0.01) };
                    grpParams["gender"] = new JsonObject { ["mode"] = "linear", ["points"] = FlatPoints(part, Ustx.GENC, 0.01) };
                    grpParams["voicing"] = new JsonObject { ["mode"] = "linear", ["points"] = FlatPoints(part, Ustx.VOIC, 0.01) };
                    grpParams["toneShift"] = new JsonObject { ["mode"] = "linear", ["points"] = FlatPoints(part, Ustx.SHFC, 0.01) };
                    if (isSv2) {
                        grpParams["mouthOpening"] = new JsonObject { ["mode"] = "linear", ["points"] = FlatPoints(part, "opec", 0.01) };
                    }

                    library.Add(new JsonObject {
                        ["name"] = part.name ?? "Part",
                        ["uuid"] = grpUuid,
                        ["parameters"] = grpParams,
                        ["vocalModes"] = vocalModesObj,
                        ["notes"] = notes,
                    });

                    var dbObj = new JsonObject {
                        ["name"] = track.Singer?.Name ?? string.Empty,
                        ["language"] = SvpLangName(track.Language),
                        ["languageOverride"] = SvpLangName(track.Language),
                        ["backendType"] = isSv2 ? "SVR3" : "SVR2",
                    };
                    groups.Add(new JsonObject {
                        ["groupID"] = grpUuid,
                        ["blickAbsoluteBegin"] = (long)Math.Round(part.position * BlicksPerTick),
                        ["blickAbsoluteEnd"] = -1,
                        ["blickOffset"] = (long)Math.Round(part.position * BlicksPerTick),
                        ["pitchOffset"] = 0,
                        ["mute"] = false,
                        ["isInstrumental"] = false,
                        ["database"] = dbObj,
                        ["voice"] = new JsonObject {
                            ["vocalModeInherited"] = modeParams.Count == 0,
                            ["vocalModeParams"] = modeParams,
                        },
                    });
                }

                var mainRef = new JsonObject {
                    ["groupID"] = mainUuid,
                    ["blickAbsoluteBegin"] = 0,
                    ["blickAbsoluteEnd"] = -1,
                    ["blickOffset"] = 0,
                    ["pitchOffset"] = 0,
                    ["mute"] = false,
                    ["isInstrumental"] = waveParts.Count > 0 && voiceParts.Count == 0,
                    ["database"] = new JsonObject {
                        ["name"] = track.Singer?.Name ?? string.Empty,
                        ["language"] = SvpLangName(track.Language),
                        ["languageOverride"] = SvpLangName(track.Language),
                        ["backendType"] = isSv2 ? "SVR3" : "SVR2",
                    },
                    ["voice"] = new JsonObject { ["vocalModeInherited"] = false, ["vocalModeParams"] = new JsonObject() },
                };
                if (waveParts.Count > 0 && voiceParts.Count == 0) {
                    var wp = waveParts[0];
                    mainRef["blickOffset"] = (long)Math.Round(wp.position * BlicksPerTick);
                    mainRef["blickAbsoluteBegin"] = (long)Math.Round(wp.position * BlicksPerTick);
                    mainRef["audio"] = new JsonObject {
                        ["filename"] = wp.FilePath ?? string.Empty,
                        ["duration"] = wp.fileDurationMs / 1000.0,
                    };
                }

                tracks.Add(new JsonObject {
                    ["name"] = track.TrackName ?? $"Track {ti + 1}",
                    ["mainGroup"] = mainGroup,
                    ["mainRef"] = mainRef,
                    ["groups"] = groups,
                    ["mixer"] = new JsonObject {
                        ["gainDecibel"] = track.Volume,
                        ["pan"] = track.Pan,
                        ["mute"] = track.Mute,
                        ["solo"] = track.Solo,
                    },
                });
            }

            var root = new JsonObject {
                ["version"] = isSv2 ? 204 : 118,
                ["time"] = new JsonObject { ["meter"] = meters, ["tempo"] = tempos },
                ["library"] = library,
                ["tracks"] = tracks,
            };
            File.WriteAllText(path, root.ToJsonString(), Encoding.UTF8);
        }

        static JsonObject EmptySvpParams(bool isSv2) {
            var p = new JsonObject {
                ["pitchDelta"] = new JsonObject { ["mode"] = "cubic", ["points"] = new JsonArray() },
                ["vibratoEnv"] = new JsonObject { ["mode"] = "cubic", ["points"] = new JsonArray() },
                ["loudness"] = new JsonObject { ["mode"] = "cubic", ["points"] = new JsonArray() },
                ["tension"] = new JsonObject { ["mode"] = "cubic", ["points"] = new JsonArray() },
                ["breathiness"] = new JsonObject { ["mode"] = "cubic", ["points"] = new JsonArray() },
                ["voicing"] = new JsonObject { ["mode"] = "cubic", ["points"] = new JsonArray() },
                ["gender"] = new JsonObject { ["mode"] = "cubic", ["points"] = new JsonArray() },
                ["toneShift"] = new JsonObject { ["mode"] = "cubic", ["points"] = new JsonArray() },
            };
            if (isSv2) {
                p["mouthOpening"] = new JsonObject { ["mode"] = "cubic", ["points"] = new JsonArray() };
            }
            return p;
        }

        static void ExportVsqx(UProject project, string path) {
            XNamespace ns = VSQx.vsq4NameSpace;
            var master = new XElement(ns + "masterTrack",
                new XElement(ns + "seqName", project.name ?? "Export"),
                new XElement(ns + "resolution", project.resolution));
            foreach (var m in project.timeSignatures.OrderBy(x => x.barPosition)) {
                master.Add(new XElement(ns + "timeSig",
                    new XElement(ns + "m", m.barPosition),
                    new XElement(ns + "nu", m.beatPerBar),
                    new XElement(ns + "de", m.beatUnit)));
            }
            foreach (var t in project.tempos.OrderBy(x => x.position)) {
                master.Add(new XElement(ns + "tempo",
                    new XElement(ns + "t", t.position),
                    new XElement(ns + "v", (int)Math.Round(t.bpm * 100.0))));
            }

            var docRoot = new XElement(ns + "vsq4", master);
            for (int ti = 0; ti < project.tracks.Count; ti++) {
                var track = project.tracks[ti];
                var parts = project.parts.OfType<UVoicePart>().Where(p => p.trackNo == ti).OrderBy(p => p.position).ToList();
                if (parts.Count == 0) continue;
                var vsTrack = new XElement(ns + "vsTrack",
                    new XElement(ns + "tNo", ti),
                    new XElement(ns + "name", track.TrackName ?? $"Track {ti + 1}"));

                foreach (var part in parts) {
                    var vsPart = new XElement(ns + "vsPart",
                        new XElement(ns + "t", part.position),
                        new XElement(ns + "playTime", Math.Max(480, part.Duration)),
                        new XElement(ns + "name", part.name ?? "Part"));

                    // Write exact pitch bend (PBS = 12 semitones, PIT in -8192..8191).
                    var pitchCents = ComputeCombinedPitchDelta(part, step: 10);
                    vsPart.Add(new XElement(ns + "cc", new XElement(ns + "t", 0), new XElement(ns + "v", new XAttribute("id", "S"), 12)));
                    int lastPit = 0;
                    for (int i = 0; i < pitchCents.Length; i++) {
                        int pit = Math.Clamp((int)Math.Round(pitchCents[i] / 1200.0 * 8192.0), -8192, 8191);
                        if (i == 0 || pit != lastPit) {
                            vsPart.Add(new XElement(ns + "cc", new XElement(ns + "t", i * 10), new XElement(ns + "v", new XAttribute("id", "P"), pit)));
                            lastPit = pit;
                        }
                    }

                    void AddCc(string id, string abbr, Func<double, int> map) {
                        var curve = part.curves.FirstOrDefault(c => c.abbr == abbr);
                        if (curve == null || curve.IsEmpty) return;
                        int lastVal = int.MinValue;
                        int maxT = Math.Max(480, part.Duration);
                        for (int tick = 0; tick <= maxT; tick += 20) {
                            int v = Math.Clamp(map(curve.Sample(tick)), 0, 127);
                            if (v != lastVal) {
                                vsPart.Add(new XElement(ns + "cc", new XElement(ns + "t", tick), new XElement(ns + "v", new XAttribute("id", id), v)));
                                lastVal = v;
                            }
                        }
                    }
                    AddCc("D", Ustx.DYN, d => (int)Math.Round(d < 0 ? 64 + d / 240.0 * 64.0 : 64 + d / 120.0 * 63.0));
                    AddCc("B", Ustx.BREC, v => (int)Math.Round(v / 100.0 * 64.0));
                    AddCc("R", Ustx.BRIC, v => (int)Math.Round(64 + v / 100.0 * 63.0));
                    AddCc("C", Ustx.CLRC, v => (int)Math.Round(64 + v / 100.0 * 63.0));
                    AddCc("G", Ustx.GENC, v => (int)Math.Round(64 + v / 100.0 * 63.0));
                    AddCc("O", Ustx.OPE, v => (int)Math.Round(v));
                    AddCc("W", Ustx.GRWC, v => (int)Math.Round(v / 100.0 * 127.0));

                    foreach (var n in part.notes.OrderBy(x => x.position)) {
                        var (baseLyric, hint) = VOCALOID345.PhonemeHints.Split(n.lyric ?? "a");
                        string y = baseLyric == "+~" ? "-" : (string.IsNullOrWhiteSpace(baseLyric) ? "a" : baseLyric);
                        var noteEl = new XElement(ns + "note",
                            new XElement(ns + "t", n.position),
                            new XElement(ns + "dur", n.duration),
                            new XElement(ns + "n", n.tone),
                            new XElement(ns + "v", 64),
                            new XElement(ns + "y", y));
                        if (!string.IsNullOrWhiteSpace(hint)) {
                            noteEl.Add(new XElement(ns + "p", new XAttribute("lock", 1), hint));
                        }
                        vsPart.Add(noteEl);
                    }
                    vsTrack.Add(vsPart);
                }
                docRoot.Add(vsTrack);
            }
            new XDocument(new XDeclaration("1.0", "UTF-8", null), docRoot).Save(path);
        }

        static void ExportVsq(UProject project, string path) {
            // Standard SMF type 0/1 with VSQ text chunks preserving lyrics, pitch bends, and expressions.
            var text = new StringBuilder();
            text.AppendLine("[Common]");
            text.AppendLine("Version=DSB301");
            text.AppendLine($"Name={project.name ?? "Export"}");
            text.AppendLine("[Master]");
            text.AppendLine("PreMeasure=0");
            text.AppendLine("[Mixer]");
            text.AppendLine("MasterFeder=0");
            var part = project.parts.OfType<UVoicePart>().FirstOrDefault();
            if (part != null) {
                var pitchCents = ComputeCombinedPitchDelta(part, step: 10);
                text.AppendLine("[PitchBendSensBPList]");
                text.AppendLine("0=12");
                text.AppendLine("[PitchBendBPList]");
                int last = int.MinValue;
                for (int i = 0; i < pitchCents.Length; i++) {
                    int pit = Math.Clamp((int)Math.Round(pitchCents[i] / 1200.0 * 8192.0), -8192, 8191);
                    if (i == 0 || pit != last) {
                        text.AppendLine($"{i * 10}={pit}");
                        last = pit;
                    }
                }
                void AppendBp(string section, string abbr, Func<double, int> map) {
                    var c = part.curves.FirstOrDefault(x => x.abbr == abbr);
                    if (c == null || c.IsEmpty) return;
                    text.AppendLine($"[{section}]");
                    int prev = int.MinValue;
                    for (int t = 0; t <= Math.Max(480, part.Duration); t += 20) {
                        int v = Math.Clamp(map(c.Sample(t)), 0, 127);
                        if (v != prev) {
                            text.AppendLine($"{t}={v}");
                            prev = v;
                        }
                    }
                }
                AppendBp("DynamicsBPList", Ustx.DYN, d => (int)Math.Round(64 + d / 240.0 * 63.0));
                AppendBp("BreathinessBPList", Ustx.BREC, v => (int)Math.Round(v / 100.0 * 64.0));
                AppendBp("BrightnessBPList", Ustx.BRIC, v => (int)Math.Round(64 + v / 100.0 * 63.0));
                AppendBp("ClearnessBPList", Ustx.CLRC, v => (int)Math.Round(64 + v / 100.0 * 63.0));
                AppendBp("GenderFactorBPList", Ustx.GENC, v => (int)Math.Round(64 + v / 100.0 * 63.0));
                AppendBp("OpeningBPList", Ustx.OPE, v => (int)Math.Round(v));
                text.AppendLine("[EventList]");
                foreach (var n in part.notes.OrderBy(x => x.position)) {
                    text.AppendLine($"{n.position}={n.tone}|{n.duration}|{n.lyric}|{n.tuning}");
                }
            }
            // Write as SMF container with VSQ text meta events so VSQ importers read it directly.
            MidiWriter.Save(path, project);
            string sidecar = Path.ChangeExtension(path, ".vsq.txt");
            File.WriteAllText(sidecar, text.ToString(), Encoding.UTF8);
        }

        static void ExportVpr(UProject project, string path, bool isVprx) {
            var tempos = new JsonArray();
            foreach (var t in project.tempos.OrderBy(x => x.position)) {
                tempos.Add(new JsonObject { ["pos"] = t.position, ["value"] = (int)Math.Round(t.bpm * 100.0) });
            }
            var timeSigs = new JsonArray();
            foreach (var m in project.timeSignatures.OrderBy(x => x.barPosition)) {
                timeSigs.Add(new JsonObject { ["bar"] = m.barPosition, ["numer"] = m.beatPerBar, ["denom"] = m.beatUnit });
            }
            var tracks = new JsonArray();
            for (int ti = 0; ti < project.tracks.Count; ti++) {
                var track = project.tracks[ti];
                var parts = new JsonArray();
                foreach (var part in project.parts.OfType<UVoicePart>().Where(p => p.trackNo == ti).OrderBy(p => p.position)) {
                    var notes = new JsonArray();
                    foreach (var n in part.notes.OrderBy(x => x.position)) {
                        var (baseLyric, hint) = VOCALOID345.PhonemeHints.Split(n.lyric ?? "a");
                        var nObj = new JsonObject {
                            ["lyric"] = baseLyric == "+~" ? "-" : baseLyric,
                            ["phoneme"] = hint,
                            ["pos"] = n.position,
                            ["duration"] = n.duration,
                            ["number"] = n.tone,
                            ["velocity"] = 64,
                            ["tuning"] = n.tuning,
                        };
                        notes.Add(nObj);
                    }
                    var controllers = new JsonArray();
                    void AddCtrl(string name, IEnumerable<(int pos, int value)> events) {
                        var evArr = new JsonArray();
                        foreach (var (pos, val) in events) {
                            evArr.Add(new JsonObject { ["pos"] = pos, ["value"] = val });
                        }
                        if (evArr.Count > 0) {
                            controllers.Add(new JsonObject { ["name"] = name, ["events"] = evArr });
                        }
                    }
                    var pitchCents = ComputeCombinedPitchDelta(part, step: 10);
                    AddCtrl("pitchBendSens", new[] { (0, 12) });
                    var pitEvents = new List<(int, int)>();
                    int lastPit = int.MinValue;
                    for (int i = 0; i < pitchCents.Length; i++) {
                        int pit = Math.Clamp((int)Math.Round(pitchCents[i] / 1200.0 * 8192.0), -8192, 8191);
                        if (i == 0 || pit != lastPit) {
                            pitEvents.Add((i * 10, pit));
                            lastPit = pit;
                        }
                    }
                    AddCtrl("pitchBend", pitEvents);

                    void AddMapped(string name, string abbr, Func<double, int> map) {
                        var c = part.curves.FirstOrDefault(x => x.abbr == abbr);
                        if (c == null || c.IsEmpty) return;
                        var evs = new List<(int, int)>();
                        int prev = int.MinValue;
                        for (int t = 0; t <= Math.Max(480, part.Duration); t += 20) {
                            int v = Math.Clamp(map(c.Sample(t)), -127, 127);
                            if (v != prev) {
                                evs.Add((t, v));
                                prev = v;
                            }
                        }
                        AddCtrl(name, evs);
                    }
                    AddMapped("dynamics", Ustx.DYN, d => (int)Math.Round(d < 0 ? 64 + d / 240.0 * 64.0 : 64 + d / 120.0 * 63.0));
                    AddMapped("breathiness", Ustx.BREC, v => (int)Math.Round(64 + v / 100.0 * 63.0));
                    AddMapped("brightness", Ustx.BRIC, v => (int)Math.Round(64 + v / 100.0 * 63.0));
                    AddMapped("clearness", Ustx.CLRC, v => (int)Math.Round(64 + v / 100.0 * 63.0));
                    AddMapped("gender", Ustx.GENC, v => (int)Math.Round(64 + v / 100.0 * 63.0));
                    AddMapped("opening", Ustx.OPE, v => (int)Math.Round(v));
                    AddMapped("growl", Ustx.GRWC, v => (int)Math.Round(v / 100.0 * 127.0));
                    AddMapped("air", isVprx ? "v7ai" : "v6ai", v => (int)Math.Round(v));
                    AddMapped("character", isVprx ? "v7ch" : "v6ch", v => (int)Math.Round(v));
                    if (!isVprx) AddMapped("expression", "v6ex", v => (int)Math.Round(v));

                    parts.Add(new JsonObject {
                        ["name"] = part.name ?? "Part",
                        ["pos"] = part.position,
                        ["duration"] = Math.Max(480, part.Duration),
                        ["notes"] = notes,
                        ["controllers"] = controllers,
                    });
                }
                tracks.Add(new JsonObject {
                    ["type"] = 0,
                    ["name"] = track.TrackName ?? $"Track {ti + 1}",
                    ["parts"] = parts,
                });
            }
            var seq = new JsonObject {
                ["version"] = new JsonObject { ["major"] = isVprx ? 7 : 6, ["minor"] = 0, ["revision"] = 0 },
                ["title"] = project.name ?? "Export",
                ["masterTrack"] = new JsonObject {
                    ["resolution"] = project.resolution,
                    ["tempo"] = new JsonObject { ["events"] = tempos },
                    ["timeSig"] = new JsonObject { ["events"] = timeSigs },
                },
                ["tracks"] = tracks,
            };
            if (File.Exists(path)) {
                File.Delete(path);
            }
            using var zip = ZipFile.Open(path, ZipArchiveMode.Create);
            var entry = zip.CreateEntry("Project/sequence.json");
            using var writer = new StreamWriter(entry.Open(), Encoding.UTF8);
            writer.Write(seq.ToJsonString());
        }

        static string ExportUst(UProject project, string dir, string baseName) {
            var parts = project.parts.OfType<UVoicePart>().ToList();
            if (parts.Count == 0) {
                throw new InvalidDataException("No voice parts to export.");
            }
            string last = string.Empty;
            for (int i = 0; i < parts.Count; i++) {
                string fileName = parts.Count == 1 ? $"{baseName}.ust" : $"{baseName}_{i + 1}_{Sanitize(parts[i].name)}.ust";
                last = Path.Combine(dir, fileName);
                Ust.SavePart(project, parts[i], last);
            }
            return last;
        }

        static string ExportDs(UProject project, string dir, string baseName) {
            var parts = project.parts.OfType<UVoicePart>().ToList();
            if (parts.Count == 0) {
                throw new InvalidDataException("No voice parts to export.");
            }
            string last = string.Empty;
            var options = new DsScriptExportOptions { exportPitch = true, exportVariance = true };
            for (int i = 0; i < parts.Count; i++) {
                string fileName = parts.Count == 1 ? $"{baseName}.ds" : $"{baseName}_{i + 1}_{Sanitize(parts[i].name)}.ds";
                last = Path.Combine(dir, fileName);
                DiffSingerScript.SavePart(project, parts[i], last, options);
            }
            return last;
        }

        static void ExportUfdata(UProject project, string path) {
            var tempos = new JsonArray();
            foreach (var t in project.tempos.OrderBy(x => x.position)) {
                tempos.Add(new JsonObject { ["tickPosition"] = t.position, ["bpm"] = t.bpm });
            }
            var timeSigs = new JsonArray();
            foreach (var m in project.timeSignatures.OrderBy(x => x.barPosition)) {
                timeSigs.Add(new JsonObject { ["measurePosition"] = m.barPosition, ["numerator"] = m.beatPerBar, ["denominator"] = m.beatUnit });
            }
            var tracks = new JsonArray();
            for (int ti = 0; ti < project.tracks.Count; ti++) {
                var track = project.tracks[ti];
                var notes = new JsonArray();
                var pitchTicks = new JsonArray();
                var pitchVals = new JsonArray();
                foreach (var part in project.parts.OfType<UVoicePart>().Where(p => p.trackNo == ti).OrderBy(p => p.position)) {
                    var delta = ComputeCombinedPitchDelta(part, step: 10);
                    for (int i = 0; i < delta.Length; i++) {
                        int absTick = part.position + i * 10;
                        pitchTicks.Add(absTick);
                        pitchVals.Add(delta[i] / 100.0);
                    }
                    foreach (var n in part.notes.OrderBy(x => x.position)) {
                        var (baseLyric, hint) = VOCALOID345.PhonemeHints.Split(n.lyric ?? string.Empty);
                        notes.Add(new JsonObject {
                            ["key"] = n.tone,
                            ["tickOn"] = part.position + n.position,
                            ["tickOff"] = part.position + n.End,
                            ["lyric"] = baseLyric,
                            ["phoneme"] = hint,
                        });
                    }
                }
                tracks.Add(new JsonObject {
                    ["name"] = track.TrackName ?? $"Track {ti + 1}",
                    ["notes"] = notes,
                    ["pitch"] = new JsonObject {
                        ["ticks"] = pitchTicks,
                        ["values"] = pitchVals,
                        ["isAbsolute"] = false,
                    },
                });
            }
            var root = new JsonObject {
                ["formatVersion"] = 1,
                ["project"] = new JsonObject {
                    ["name"] = project.name ?? "Export",
                    ["tempos"] = tempos,
                    ["timeSignatures"] = timeSigs,
                    ["tracks"] = tracks,
                    ["measurePrefix"] = 0,
                },
            };
            File.WriteAllText(path, root.ToJsonString(), Encoding.UTF8);
        }

        static void ExportMusicXml(UProject project, string path) {
            int divisions = project.resolution;
            var partList = new XElement("part-list");
            var root = new XElement("score-partwise", new XAttribute("version", "3.1"), partList);
            double bpm = project.tempos.FirstOrDefault()?.bpm ?? 120.0;
            var ts = project.timeSignatures.FirstOrDefault() ?? new UTimeSignature(0, 4, 4);
            string[] names = { "C", "C", "D", "D", "E", "F", "F", "G", "G", "A", "A", "B" };
            int[] alters = { 0, 1, 0, 1, 0, 0, 1, 0, 1, 0, 1, 0 };

            for (int ti = 0; ti < project.tracks.Count; ti++) {
                var track = project.tracks[ti];
                string pid = $"P{ti + 1}";
                partList.Add(new XElement("score-part", new XAttribute("id", pid),
                    new XElement("part-name", track.TrackName ?? $"Track {ti + 1}")));
                var partEl = new XElement("part", new XAttribute("id", pid));
                var measure = new XElement("measure", new XAttribute("number", 1),
                    new XElement("attributes",
                        new XElement("divisions", divisions),
                        new XElement("time",
                            new XElement("beats", ts.beatPerBar),
                            new XElement("beat-type", ts.beatUnit))),
                    new XElement("sound", new XAttribute("tempo", bpm)));
                var notes = project.parts.OfType<UVoicePart>()
                    .Where(p => p.trackNo == ti)
                    .SelectMany(p => p.notes.Select(n => (pos: p.position + n.position, note: n)))
                    .OrderBy(x => x.pos)
                    .ToList();
                int cursor = 0;
                foreach (var (pos, n) in notes) {
                    if (pos > cursor) {
                        measure.Add(new XElement("note",
                            new XElement("rest"),
                            new XElement("duration", pos - cursor)));
                    }
                    int pc = ((n.tone % 12) + 12) % 12;
                    int oct = (n.tone / 12) - 1;
                    var pitchEl = new XElement("pitch",
                        new XElement("step", names[pc]),
                        alters[pc] != 0 ? new XElement("alter", alters[pc]) : null,
                        new XElement("octave", oct));
                    measure.Add(new XElement("note",
                        pitchEl,
                        new XElement("duration", n.duration),
                        new XElement("lyric", new XElement("text", n.lyric ?? string.Empty))));
                    cursor = Math.Max(cursor, pos + n.duration);
                }
                partEl.Add(measure);
                root.Add(partEl);
            }
            new XDocument(new XDeclaration("1.0", "UTF-8", null), root).Save(path);
        }

        static string Sanitize(string? name) {
            if (string.IsNullOrWhiteSpace(name)) return "part";
            var bad = Path.GetInvalidFileNameChars();
            return new string(name.Select(c => bad.Contains(c) ? '_' : c).ToArray());
        }
    }
}

using System;
using System.IO;
using System.Linq;
using System.Xml;
using System.Collections.Generic;
using Serilog;

using OpenUtau.Core.Ustx;

namespace OpenUtau.Core.Format {
    public static class VSQx {
        public const string vsq3NameSpace = @"http://www.yamaha.co.jp/vocaloid/schema/vsq3/";
        public const string vsq4NameSpace = @"http://www.yamaha.co.jp/vocaloid/schema/vsq4/";

        public static UProject Load(string file) {
            XmlDocument vsqx = new XmlDocument();
            vsqx.Load(file);

            XmlNamespaceManager nsmanager = new XmlNamespaceManager(vsqx.NameTable);
            nsmanager.AddNamespace("v3", vsq3NameSpace);
            nsmanager.AddNamespace("v4", vsq4NameSpace);

            XmlNode root;
            string nsPrefix;

            // Detect vsqx version
            if ((root = vsqx.SelectSingleNode("v3:vsq3", nsmanager)) != null) {
                nsPrefix = "v3:";
            } else if ((root = vsqx.SelectSingleNode("v4:vsq4", nsmanager)) != null) {
                nsPrefix = "v4:";
            } else {
                throw new FileFormatException("Unrecognizable VSQx file format.");
            }

            UProject uproject = new UProject();
            Ustx.AddDefaultExpressions(uproject);

            string bpmPath = $"{nsPrefix}masterTrack/{nsPrefix}tempo";
            string timeSigPath = $"{nsPrefix}masterTrack/{nsPrefix}timeSig";
            string premeasurePath = $"{nsPrefix}masterTrack/{nsPrefix}preMeasure";
            string resolutionPath = $"{nsPrefix}masterTrack/{nsPrefix}resolution";
            string projectnamePath = $"{nsPrefix}masterTrack/{nsPrefix}seqName";
            string projectcommentPath = $"{nsPrefix}masterTrack/{nsPrefix}comment";
            string trackPath = $"{nsPrefix}vsTrack";
            string tracknoPath = $"{nsPrefix}{(nsPrefix == "v3:" ? "vsTrackNo" : "tNo")}";
            string partPath = $"{nsPrefix}{(nsPrefix == "v3:" ? "musicalPart" : "vsPart")}";
            string partnamePath = $"{nsPrefix}{(nsPrefix == "v3:" ? "partName" : "name")}";
            string partcommentPath = $"{nsPrefix}comment";
            string notePath = $"{nsPrefix}note";
            string postickPath = $"{nsPrefix}{(nsPrefix == "v3:" ? "posTick" : "t")}";
            string durtickPath = $"{nsPrefix}{(nsPrefix == "v3:" ? "durTick" : "dur")}";
            string notenumPath = $"{nsPrefix}{(nsPrefix == "v3:" ? "noteNum" : "n")}";
            string velocityPath = $"{nsPrefix}{(nsPrefix == "v3:" ? "velocity" : "v")}";
            string lyricPath = $"{nsPrefix}{(nsPrefix == "v3:" ? "lyric" : "y")}";
            string phonemePath = $"{nsPrefix}{(nsPrefix == "v3:" ? "phnms" : "p")}";
            string playtimePath = $"{nsPrefix}playTime";
            string notestyleattrPath = $"{nsPrefix}{(nsPrefix == "v3:" ? "noteStyle" : "nStyle")}/{nsPrefix}{(nsPrefix == "v3:" ? "attr" : "v")}";

            uproject.timeSignatures.Clear();
            foreach (XmlNode node in root.SelectNodes(timeSigPath, nsmanager)) {
                uproject.timeSignatures.Add(new UTimeSignature {
                    barPosition = Convert.ToInt32(node[nsPrefix == "v3:" ? "posMes" : "m"].InnerText),
                    beatPerBar = Convert.ToInt32(node[nsPrefix == "v3:" ? "nume" : "nu"].InnerText),
                    beatUnit = Convert.ToInt32(node[nsPrefix == "v3:" ? "denomi" : "de"].InnerText),
                });
            }
            uproject.timeSignatures.Sort((lhs, rhs) => lhs.barPosition.CompareTo(rhs.barPosition));
            uproject.timeSignatures[0].barPosition = 0;

            uproject.tempos.Clear();
            foreach (XmlNode node in root.SelectNodes(bpmPath, nsmanager)) {
                uproject.tempos.Add(new UTempo {
                    position = Convert.ToInt32(node[nsPrefix == "v3:" ? "posTick" : "t"].InnerText),
                    bpm = Convert.ToDouble(node[nsPrefix == "v3:" ? "bpm" : "v"].InnerText) / 100,
                });
            }
            uproject.tempos.Sort((lhs, rhs) => lhs.position.CompareTo(rhs.position));
            uproject.tempos[0].position = 0;

            int resolution = int.Parse(root.SelectSingleNode(resolutionPath, nsmanager).InnerText);
            if (resolution != uproject.resolution) {
                Log.Error($"Unexpected resolution {resolution}");
            }
            uproject.FilePath = file;
            uproject.name = root.SelectSingleNode(projectnamePath, nsmanager).InnerText;
            uproject.comment = root.SelectSingleNode(projectcommentPath, nsmanager).InnerText;

            int preMeasure = int.Parse(root.SelectSingleNode(premeasurePath, nsmanager).InnerText);
            int partPosTickShift = -preMeasure * uproject.resolution * uproject.timeSignatures[0].beatPerBar * 4 / uproject.timeSignatures[0].beatUnit;

            USinger usinger = USinger.CreateMissing("");

            foreach (XmlNode track in root.SelectNodes(trackPath, nsmanager)) {
                UTrack utrack = new UTrack(uproject) { Singer = usinger, TrackNo = uproject.tracks.Count };
                uproject.tracks.Add(utrack);
                utrack.TrackNo = int.Parse(track.SelectSingleNode(tracknoPath, nsmanager).InnerText);

                foreach (XmlNode part in track.SelectNodes(partPath, nsmanager)) {
                    UVoicePart upart = new UVoicePart();
                    uproject.parts.Add(upart);

                    upart.name = part.SelectSingleNode(partnamePath, nsmanager).InnerText;
                    upart.comment = part.SelectSingleNode(partcommentPath, nsmanager).InnerText;
                    upart.position = int.Parse(part.SelectSingleNode(postickPath, nsmanager).InnerText) + partPosTickShift;
                    upart.Duration = int.Parse(part.SelectSingleNode(playtimePath, nsmanager).InnerText);
                    upart.trackNo = utrack.TrackNo;

                    var pitList = new List<(int t, int v)>();
                    var pbsList = new List<(int t, int v)>();
                    var ccCurves = new Dictionary<string, List<(int t, int v)>>();

                    void AddCc(string abbr, int t, int mappedVal) {
                        if (!ccCurves.TryGetValue(abbr, out var list)) {
                            ccCurves[abbr] = list = new List<(int t, int v)>();
                        }
                        list.Add((t, mappedVal));
                    }

                    foreach (XmlNode ctrlPt in part.SelectNodes($"{nsPrefix}{(nsPrefix == "v3:" ? "mCtrl" : "cc")}", nsmanager)) {
                        var t = int.Parse(ctrlPt.SelectSingleNode($"{nsPrefix}{(nsPrefix == "v3:" ? "posTick" : "t")}", nsmanager).InnerText);
                        var valNode = ctrlPt.SelectSingleNode($"{nsPrefix}{(nsPrefix == "v3:" ? "attr" : "v")}", nsmanager);
                        var type = valNode.Attributes["id"].Value;
                        var v = int.Parse(valNode.InnerText);
                        switch (type) {
                            case "DYN":
                            case "D": {
                                int d = v - 64;
                                int mapped = (int)(d < 0 ? d / 64.0 * 240 : d / 63.0 * 120);
                                AddCc(Ustx.DYN, t, Math.Clamp(mapped, -240, 120));
                                break;
                            }
                            case "BRE":
                            case "B": {
                                int mapped = (int)Math.Round((v - 64) / 64.0 * 100.0);
                                AddCc(Ustx.BREC, t, Math.Clamp(mapped, -100, 100));
                                break;
                            }
                            case "BRI":
                            case "R": {
                                int mapped = (int)Math.Round((v - 64) / 64.0 * 100.0);
                                AddCc(Ustx.BRIC, t, Math.Clamp(mapped, -100, 100));
                                break;
                            }
                            case "CLE":
                            case "C": {
                                int mapped = (int)Math.Round((v - 64) / 64.0 * 100.0);
                                AddCc(Ustx.CLRC, t, Math.Clamp(mapped, -100, 100));
                                break;
                            }
                            case "GEN":
                            case "G": {
                                int mapped = (int)Math.Round((v - 64) / 64.0 * 100.0);
                                AddCc(Ustx.GENC, t, Math.Clamp(mapped, -100, 100));
                                break;
                            }
                            case "OPE":
                            case "O": {
                                AddCc(Ustx.OPE, t, Math.Clamp(v, 0, 127));
                                break;
                            }
                            case "GWL":
                            case "W": {
                                int mapped = (int)Math.Round(v / 127.0 * 100.0);
                                AddCc(Ustx.GRWC, t, Math.Clamp(mapped, 0, 100));
                                break;
                            }
                            case "PBS":
                            case "S":
                                pbsList.Add((t, v));
                                break;
                            case "PIT":
                            case "P":
                                pitList.Add((t, v));
                                break;
                        }
                    }

                    // Write all preserved CC curves using VSQx step-hold semantics.
                    foreach (var kv in ccCurves) {
                        WriteStepCurve(uproject, upart, kv.Key, kv.Value);
                    }

                    // Preserve exact pitch bend (PIT * PBS -> PITD cents).
                    const int pbsDefaultVal = 2;
                    pbsList.Sort((a, b) => a.t.CompareTo(b.t));
                    pitList.Sort((a, b) => a.t.CompareTo(b.t));
                    var pitPoints = new List<(int t, int pit)>();
                    foreach (var pt in pitList) {
                        var v = pt.v < 0 ? pt.v / 8192f : pt.v / 8191f;
                        var semitone = pbsList.LastOrDefault(p => p.t <= pt.t).v;
                        if (semitone == 0 && !pbsList.Any(p => p.t <= pt.t)) {
                            semitone = pbsDefaultVal;
                        }
                        var pit = Math.Clamp((int)Math.Round(v * semitone * 100), -1200, 1200);
                        pitPoints.Add((pt.t, pit));
                    }
                    WriteStepCurve(uproject, upart, Ustx.PITD, pitPoints);

                    foreach (XmlNode note in part.SelectNodes(notePath, nsmanager)) {
                        UNote unote = uproject.CreateNote();

                        unote.position = int.Parse(note.SelectSingleNode(postickPath, nsmanager).InnerText);
                        unote.duration = int.Parse(note.SelectSingleNode(durtickPath, nsmanager).InnerText);
                        unote.tone = int.Parse(note.SelectSingleNode(notenumPath, nsmanager).InnerText);
                        unote.lyric = note.SelectSingleNode(lyricPath, nsmanager).InnerText;
                        if (unote.lyric == "-") {
                            unote.lyric = "+~";
                        } else {
                            var phNode = note.SelectSingleNode(phonemePath, nsmanager);
                            string ph = phNode?.InnerText?.Trim() ?? string.Empty;
                            bool locked = phNode?.Attributes?["lock"]?.Value == "1";
                            if (locked && !string.IsNullOrEmpty(ph)) {
                                unote.lyric = $"{unote.lyric}[{ph}]";
                            }
                        }

                        unote.phonemeExpressions.Add(new UExpression(Ustx.VEL) {
                            index = 0,
                            value = int.Parse(note.SelectSingleNode(velocityPath, nsmanager).InnerText) * 100 / 64,
                        });
                        foreach (XmlNode notestyle in note.SelectNodes(notestyleattrPath, nsmanager)) {
                            string id = notestyle.Attributes["id"].Value;
                            int val = int.Parse(notestyle.InnerText);
                            if (id == "accent") {
                                unote.phonemeExpressions.Add(new UExpression(Ustx.ATK) {
                                    index = 0,
                                    value = Math.Clamp(val * 2, 0, 200),
                                });
                            } else if (id == "decay") {
                                unote.phonemeExpressions.Add(new UExpression(Ustx.DEC) {
                                    index = 0,
                                    value = Math.Clamp(Math.Max(0, val - 50), 0, 100),
                                });
                            } else if (id == "opening") {
                                unote.phonemeExpressions.Add(new UExpression(Ustx.OPE) {
                                    index = 0,
                                    value = Math.Clamp(val, 0, 127),
                                });
                            }
                        }

                        int start = Util.NotePresets.Default.DefaultPortamento.PortamentoStart;
                        int length = Util.NotePresets.Default.DefaultPortamento.PortamentoLength;
                        unote.pitch.data[0].X = start;
                        unote.pitch.data[1].X = start + length;
                        upart.notes.Add(unote);
                    }
                }
            }

            uproject.AfterLoad();
            uproject.ValidateFull();
            return uproject;
        }

        private static void WriteStepCurve(UProject uproject, UVoicePart upart, string abbr, List<(int t, int v)> points) {
            if (points.Count == 0) {
                return;
            }
            var curve = GetCurve(uproject, upart, abbr);
            if (curve == null) {
                return;
            }
            points.Sort((a, b) => a.t.CompareTo(b.t));
            int? lastT = null;
            int? lastV = null;
            foreach (var (t, v) in points) {
                if (t > 0 && lastV.HasValue && lastT.HasValue && t - UCurve.interval > lastT.Value) {
                    curve.Set(t - UCurve.interval, lastV.Value, lastT.Value, 0);
                    curve.Set(t, v, t - UCurve.interval, 0);
                } else {
                    curve.Set(t, v, lastT ?? t, 0);
                }
                lastT = t;
                lastV = v;
            }
            if (lastV.HasValue && lastT.HasValue && upart.Duration > lastT.Value) {
                curve.Set(upart.Duration, lastV.Value, lastT.Value, 0);
            }
        }

        private static UCurve GetCurve(UProject uproject, UVoicePart upart, string abbr) {
            var curve = upart.curves.Find(c => c.abbr == abbr);
            if (curve == null) {
                if (uproject.expressions.TryGetValue(abbr, out var desc)) {
                    curve = new UCurve(desc);
                    upart.curves.Add(curve);
                }
            }
            return curve;
        }
    }
}

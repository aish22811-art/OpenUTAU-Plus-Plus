using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using OpenUtau.Api;
using OpenUtau.Core.Ustx;
using OpenUtau.Core.Util;
using YamlDotNet.Core;
using YamlDotNet.Core.Events;
using YamlDotNet.Serialization;
using YamlDotNet.Serialization.EventEmitters;

namespace OpenUtau.Core.Format {
    /// <summary>
    /// Importer and exporter for Freeloid Editor project files (.loid).
    /// Preserves voicebanks (when installed in OpenUTAU++), notes, pitch bends,
    /// note pitch curves, vibrato, tuning, expressions, curves, and audio/instrumental tracks.
    /// </summary>
    public static class Freeloid {
        private static readonly HashSet<string> Yaml11BoolWords = new HashSet<string>(StringComparer.OrdinalIgnoreCase) {
            "y", "n", "yes", "no", "true", "false", "on", "off"
        };

        private static readonly Regex BracketsRegex = new Regex(@"\([^)]*\)|\[[^\]]*\]", RegexOptions.Compiled);
        private static readonly Regex WhitespaceSepRegex = new Regex(@"[\s_\-]+", RegexOptions.Compiled);
        private static readonly Regex EditionSuffixRegex = new Regex(
            @"\s+(ai\s*2|ai2|ai|lite|std|standard|r2|r3|v4x|v4|v5|v6|v7|sv1|sv2)$",
            RegexOptions.Compiled | RegexOptions.IgnoreCase);

        private sealed class LoidQuotingEmitter : ChainedEventEmitter {
            public LoidQuotingEmitter(IEventEmitter nextEmitter) : base(nextEmitter) { }

            public override void Emit(ScalarEventInfo eventInfo, IEmitter emitter) {
                if (eventInfo.Source.Value is string s &&
                    Yaml11BoolWords.Contains(s)) {
                    eventInfo.Style = ScalarStyle.SingleQuoted;
                }
                base.Emit(eventInfo, emitter);
            }
        }

        private static readonly ISerializer LoidSerializer = new SerializerBuilder()
            .DisableAliases()
            .WithQuotingNecessaryStrings()
            .WithEventEmitter(next => new LoidQuotingEmitter(next))
            .Build();

        private static readonly IDeserializer LoidDeserializer = new DeserializerBuilder()
            .Build();

        public static bool LooksLikeFreeloid(string filePath, string headerContents) {
            if (string.Equals(Path.GetExtension(filePath), ".loid", StringComparison.OrdinalIgnoreCase)) {
                return true;
            }
            if (!string.IsNullOrEmpty(headerContents) &&
                !headerContents.Contains("ustx_version:") &&
                headerContents.Contains("expression_descriptors:") &&
                headerContents.Contains("tracks:")) {
                return true;
            }
            return false;
        }

        public static UProject Load(string filePath) {
            if (string.IsNullOrWhiteSpace(filePath) || !File.Exists(filePath)) {
                throw new FileNotFoundException($"Freeloid project file not found: {filePath}", filePath);
            }
            string yamlText = File.ReadAllText(filePath, Encoding.UTF8);
            var raw = LoidDeserializer.Deserialize<Dictionary<object, object>>(yamlText)
                ?? throw new FileFormatException("Failed to parse Freeloid (.loid) file.");

            var project = new UProject {
                name = GetString(raw, "name") ?? Path.GetFileNameWithoutExtension(filePath),
                FilePath = filePath,
                Saved = false,
            };
            project.tracks.Clear();
            project.parts.Clear();
            Ustx.AddDefaultExpressions(project);

            // Tempo and time signature
            double bpm = GetDouble(raw, "bpm", 120.0);
            if (bpm <= 0) bpm = 120.0;
            int tsNum = Math.Max(1, GetInt(raw, "time_signature_numerator", 4));
            int tsDen = Math.Max(1, GetInt(raw, "time_signature_denominator", 4));
            project.tempos = new List<UTempo> { new UTempo(0, bpm) };
            project.timeSignatures = new List<UTimeSignature> { new UTimeSignature(0, tsNum, tsDen) };
            project.timeAxis.BuildSegments(project);

            // Project expression descriptors (never overwrite built-in defaults)
            var rawExpDescs = GetDict(raw, "expression_descriptors");
            if (rawExpDescs != null) {
                foreach (var kv in rawExpDescs) {
                    var desc = ParseExpressionDescriptor(kv.Key?.ToString(), kv.Value as Dictionary<object, object>);
                    if (desc != null) {
                        project.RegisterExpression(desc);
                    }
                }
            }

            string projectDir = Path.GetDirectoryName(Path.GetFullPath(filePath)) ?? string.Empty;
            var rawTracks = GetList(raw, "tracks");
            if (rawTracks != null) {
                foreach (var trackObj in rawTracks) {
                    if (trackObj is not Dictionary<object, object> tDict) continue;
                    ImportTrack(project, tDict, projectDir);
                }
            }

            if (project.tracks.Count == 0) {
                project.tracks.Add(new UTrack(project) {
                    TrackNo = 0,
                    Singer = USinger.CreateMissing(string.Empty),
                });
            }

            project.ValidateFull();
            return project;
        }

        private static void ImportTrack(UProject project, Dictionary<object, object> tDict, string projectDir) {
            string trackName = GetString(tDict, "name") ?? $"Track {project.tracks.Count + 1}";
            string engineId = GetString(tDict, "engine_id") ?? string.Empty;
            string phonemizerId = GetString(tDict, "phonemizer") ?? string.Empty;
            string? singerId = GetString(tDict, "singer_id");
            string? singerName = GetString(tDict, "singer_name");
            string? voicebankName = GetString(tDict, "voicebank_name");

            var track = new UTrack(project) {
                TrackNo = project.tracks.Count,
                TrackName = trackName,
                Mute = GetBool(tDict, "mute", false),
                Solo = GetBool(tDict, "solo", false),
                Volume = LinearVolumeToDb(GetDouble(tDict, "volume", 1.0)),
                Pan = ImportPan(GetDouble(tDict, "pan", 0.0)),
            };
            if (!track.Solo && track.Mute) {
                track.Muted = true;
            }

            // Track-level expression descriptors
            var trackExpList = GetList(tDict, "expression_descriptors");
            if (trackExpList != null) {
                foreach (var item in trackExpList) {
                    if (item is Dictionary<object, object> dDict) {
                        var desc = ParseExpressionDescriptor(null, dDict);
                        if (desc != null && !track.TrackExpressions.Any(e => e.abbr == desc.abbr)) {
                            track.TrackExpressions.Add(desc);
                        }
                    }
                }
            }

            // Match voicebank against OpenUTAU++ installed singers
            var candidates = new[] { singerId, singerName, voicebankName }
                .Where(s => !string.IsNullOrWhiteSpace(s))
                .Select(s => s!.Trim())
                .Distinct(StringComparer.OrdinalIgnoreCase)
                .ToList();

            USinger? matchedSinger = MatchInstalledSinger(candidates, engineId);
            if (matchedSinger != null) {
                track.Singer = matchedSinger;
                track.singer = matchedSinger.Id;
                // Let URendSettings.Validate auto-pick the renderer for the matched singer type.
                track.RendererSettings.renderer = null;
            } else {
                string missingLabel = candidates.FirstOrDefault() ?? string.Empty;
                track.Singer = USinger.CreateMissing(missingLabel);
                track.singer = missingLabel;
            }

            // Match phonemizer (falling back cleanly to the matched singer's default phonemizer)
            track.Phonemizer = ResolvePhonemizer(phonemizerId, matchedSinger);

            project.tracks.Add(track);

            // Voice parts
            var rawVoiceParts = GetList(tDict, "voice_parts");
            if (rawVoiceParts != null) {
                foreach (var vpObj in rawVoiceParts) {
                    if (vpObj is not Dictionary<object, object> vpDict) continue;
                    ImportVoicePart(project, track, vpDict);
                }
            }

            // Audio / instrumental parts
            var rawAudioParts = GetList(tDict, "audio_parts");
            if (rawAudioParts != null) {
                foreach (var apObj in rawAudioParts) {
                    if (apObj is not Dictionary<object, object> apDict) continue;
                    ImportAudioPart(project, track, apDict, projectDir);
                }
            }
        }

        private static void ImportVoicePart(UProject project, UTrack track, Dictionary<object, object> vpDict) {
            var part = new UVoicePart {
                name = GetString(vpDict, "name") ?? track.TrackName,
                position = Math.Max(0, GetInt(vpDict, "position", 0)),
                trackNo = track.TrackNo,
            };

            int maxEnd = Math.Max(project.resolution, GetInt(vpDict, "duration", 0));

            var rawNotes = GetList(vpDict, "notes");
            if (rawNotes != null) {
                foreach (var nObj in rawNotes) {
                    if (nObj is not Dictionary<object, object> nDict) continue;
                    int pos = Math.Max(0, GetInt(nDict, "position", 0));
                    int dur = Math.Max(10, GetInt(nDict, "duration", 480));
                    int tone = Math.Clamp(GetInt(nDict, "tone", 60), 0, 127);

                    var note = project.CreateNote(tone, pos, dur);
                    note.tuning = GetInt(nDict, "tuning", 0);

                    string lyric = GetLyricString(nDict, "lyric");
                    string? phoneme = GetString(nDict, "phoneme");
                    if (!string.IsNullOrWhiteSpace(phoneme) && !lyric.Contains('[')) {
                        lyric = string.IsNullOrWhiteSpace(lyric)
                            ? $"[{phoneme.Trim()}]"
                            : $"{lyric} [{phoneme.Trim()}]";
                    }
                    note.lyric = lyric;

                    string? notePhonemizer = GetString(nDict, "phonemizer");
                    if (!string.IsNullOrWhiteSpace(notePhonemizer)) {
                        note.PhonemizerOverride = notePhonemizer;
                    }

                    // Note pitch curve (pitch bend control points)
                    note.pitch = new UPitch {
                        snapFirst = GetBool(nDict, "snap_first", true),
                        data = new List<PitchPoint>(),
                    };
                    var rawPitchCurve = GetList(nDict, "pitch_curve");
                    if (rawPitchCurve != null) {
                        foreach (var ptObj in rawPitchCurve) {
                            if (ptObj is not Dictionary<object, object> ptDict) continue;
                            float px = (float)GetDouble(ptDict, "x", 0.0);
                            float py = (float)GetDouble(ptDict, "y", 0.0);
                            string shapeStr = GetString(ptDict, "shape") ?? "io";
                            if (!Enum.TryParse<PitchPointShape>(shapeStr, true, out var shape)) {
                                shape = PitchPointShape.io;
                            }
                            note.pitch.data.Add(new PitchPoint(px, py, shape));
                        }
                    }
                    if (note.pitch.data.Count == 0) {
                        note.pitch.data.Add(new PitchPoint(-40, 0, PitchPointShape.io));
                        note.pitch.data.Add(new PitchPoint(40, 0, PitchPointShape.io));
                    } else {
                        note.pitch.data.Sort();
                    }

                    // Vibrato
                    var rawVib = GetDict(nDict, "vibrato");
                    if (rawVib != null) {
                        note.vibrato = new UVibrato {
                            length = (float)GetDouble(rawVib, "length", 0.0),
                            period = (float)GetDouble(rawVib, "period", 175.0),
                            depth = (float)GetDouble(rawVib, "depth", 25.0),
                            @in = (float)GetDouble(rawVib, "in", 10.0),
                            @out = (float)GetDouble(rawVib, "out", 10.0),
                            shift = (float)GetDouble(rawVib, "shift", 0.0),
                            drift = (float)GetDouble(rawVib, "drift", 0.0),
                            volLink = (float)GetDouble(rawVib, "vol_link", 0.0),
                        };
                    }

                    // Note expressions (index 0)
                    ImportNoteExpressions(project, track, note, GetDict(nDict, "expressions"), 0);

                    // Per-phoneme expressions (either { index: { abbr: val } } or { abbr: val })
                    var rawPhExps = GetDict(nDict, "phoneme_expressions");
                    if (rawPhExps != null) {
                        foreach (var kv in rawPhExps) {
                            string key = kv.Key?.ToString() ?? string.Empty;
                            if (kv.Value is Dictionary<object, object> nested && int.TryParse(key, out int phIdx)) {
                                ImportNoteExpressions(project, track, note, nested, phIdx);
                            } else if (TryParseDouble(kv.Value, out double val)) {
                                AddNoteExpression(project, track, note, key, val, 0);
                            }
                        }
                    }

                    part.notes.Add(note);
                    maxEnd = Math.Max(maxEnd, pos + dur);
                }
            }

            part.Duration = Math.Max(project.resolution, maxEnd);

            // Part curves (e.g. pitd, dyn, genc, brec, tenc, voic, shfc, etc.)
            var rawCurves = GetDict(vpDict, "curves");
            if (rawCurves != null) {
                foreach (var kv in rawCurves) {
                    string abbr = (kv.Key?.ToString() ?? string.Empty).Trim().ToLowerInvariant();
                    if (string.IsNullOrEmpty(abbr)) continue;
                    if (!track.TryGetExpDescriptor(project, abbr, out var desc)) {
                        float min = abbr == Ustx.PITD ? -1200f : -100f;
                        float max = abbr == Ustx.PITD ? 1200f : 100f;
                        desc = new UExpressionDescriptor(abbr, abbr, min, max, 0) { type = UExpressionType.Curve };
                        project.RegisterExpression(desc);
                    }
                    var points = ParseCurvePoints(kv.Value);
                    if (points.Count == 0) continue;

                    var curve = new UCurve(desc);
                    int minY = (int)Math.Floor(desc.min);
                    int maxY = (int)Math.Ceiling(desc.max);
                    int lastX = int.MinValue;
                    foreach (var (tick, rawVal) in points.OrderBy(p => p.tick)) {
                        int x = Math.Max(0, tick);
                        int y = Math.Clamp(rawVal, minY, maxY);
                        if (x == lastX) {
                            curve.ys[curve.ys.Count - 1] = y;
                        } else {
                            curve.xs.Add(x);
                            curve.ys.Add(y);
                            lastX = x;
                        }
                        if (x > part.Duration) {
                            part.Duration = x;
                        }
                    }
                    if (curve.xs.Count > 0) {
                        part.curves.Add(curve);
                    }
                }
            }

            if (part.notes.Count > 0 || part.curves.Count > 0) {
                project.parts.Add(part);
            }
        }

        private static void ImportAudioPart(UProject project, UTrack track, Dictionary<object, object> apDict, string projectDir) {
            string rawPath = GetString(apDict, "path") ?? string.Empty;
            if (string.IsNullOrWhiteSpace(rawPath)) return;

            string resolvedPath = rawPath;
            try {
                if (!Path.IsPathRooted(resolvedPath) && !string.IsNullOrEmpty(projectDir)) {
                    resolvedPath = Path.GetFullPath(Path.Combine(projectDir, resolvedPath));
                }
            } catch {
                // Keep original path if invalid characters are present; Load() marks it missing safely.
            }

            int pos = Math.Max(0, GetInt(apDict, "position", 0));
            int dur = Math.Max(0, GetInt(apDict, "duration", 0));
            double sourceDurMs = GetDouble(apDict, "source_duration_ms", 0.0);
            double sourceOffsetMs = GetDouble(apDict, "source_offset_ms", 0.0);
            double trimEndMs = GetDouble(apDict, "trim_end_ms", 0.0);

            if (sourceDurMs <= 0 && dur > 0) {
                sourceDurMs = project.timeAxis.MsBetweenTickPos(pos, pos + dur);
            }

            double partStartMs = project.timeAxis.TickPosToMsPos(pos);
            int skipTicks = 0;
            if (sourceOffsetMs > 0) {
                skipTicks = Math.Max(0, (int)Math.Round((double)project.timeAxis.TicksBetweenMsPos(partStartMs, partStartMs + sourceOffsetMs)));
            }
            int trimTicks = 0;
            if (trimEndMs > 0) {
                double endMs = partStartMs + Math.Max(0, sourceDurMs - sourceOffsetMs);
                trimTicks = Math.Max(0, (int)Math.Round((double)project.timeAxis.TicksBetweenMsPos(Math.Max(partStartMs, endMs - trimEndMs), endMs)));
            }

            string relPath = resolvedPath;
            try {
                if (!string.IsNullOrEmpty(projectDir) && Path.IsPathRooted(resolvedPath)) {
                    relPath = Path.GetRelativePath(projectDir, resolvedPath);
                }
            } catch {
                relPath = resolvedPath;
            }

            var wavePart = new UWavePart {
                name = GetString(apDict, "name") ?? Path.GetFileName(resolvedPath),
                FilePath = resolvedPath,
                relativePath = relPath,
                position = pos,
                fileDurationMs = sourceDurMs > 0 ? sourceDurMs : 10000.0,
                skip = skipTicks,
                trim = trimTicks,
                fadein = Math.Max(0, GetInt(apDict, "fade_in", 0)),
                fadeout = Math.Max(0, GetInt(apDict, "fade_out", 0)),
                trackNo = track.TrackNo,
            };
            wavePart.Load(project);
            project.parts.Add(wavePart);
        }

        public static void Save(string filePath, UProject project) {
            if (project == null) throw new ArgumentNullException(nameof(project));

            var expDescs = new SortedDictionary<string, Dictionary<string, object?>>(StringComparer.Ordinal);
            foreach (var kv in project.expressions.OrderBy(e => e.Key, StringComparer.Ordinal)) {
                var d = kv.Value;
                if (d == null) continue;
                expDescs[kv.Key] = new Dictionary<string, object?> {
                    ["name"] = d.name ?? d.abbr,
                    ["abbr"] = d.abbr,
                    ["type"] = (int)d.type,
                    ["min"] = (double)d.min,
                    ["max"] = (double)d.max,
                    ["default_value"] = (double)d.defaultValue,
                    ["options"] = d.options != null ? new List<string>(d.options) : new List<string>(),
                    ["flag"] = string.IsNullOrEmpty(d.flag) ? null : d.flag,
                    ["skip_output_if_default"] = d.skipOutputIfDefault,
                    ["is_flag"] = d.isFlag,
                };
            }

            var firstTempo = project.tempos.OrderBy(t => t.position).FirstOrDefault();
            var firstTs = project.timeSignatures.OrderBy(ts => ts.barPosition).FirstOrDefault();

            var tracksOut = new List<Dictionary<string, object?>>();
            for (int ti = 0; ti < project.tracks.Count; ti++) {
                var track = project.tracks[ti];
                bool hasSinger = track.Singer != null && !string.IsNullOrWhiteSpace(track.Singer.Name) &&
                    !string.Equals(track.Singer.Id, "missing", StringComparison.OrdinalIgnoreCase);
                string? singerNameOut = hasSinger ? track.Singer!.Name : null;
                string? singerIdOut = hasSinger ? track.Singer!.Name : null;
                string engineId = MapEngineId(track.Singer?.SingerType);

                var voicePartsOut = new List<Dictionary<string, object?>>();
                foreach (var vp in project.parts.OfType<UVoicePart>().Where(p => p.trackNo == ti).OrderBy(p => p.position)) {
                    var notesOut = new List<Dictionary<string, object?>>();
                    foreach (var n in vp.notes.OrderBy(x => x.position)) {
                        var (baseLyric, hint) = VOCALOID345.PhonemeHints.Split(n.lyric ?? string.Empty);
                        string lyricOut = baseLyric == "+~" ? "+" : baseLyric;
                        string? phonemeOut = string.IsNullOrWhiteSpace(hint) ? null : hint;

                        var pitchPts = new List<Dictionary<string, object?>>();
                        if (n.pitch?.data != null) {
                            foreach (var pt in n.pitch.data.OrderBy(p => p.X)) {
                                pitchPts.Add(new Dictionary<string, object?> {
                                    ["x"] = Math.Round((double)pt.X, 4),
                                    ["y"] = Math.Round((double)pt.Y, 4),
                                    ["shape"] = pt.shape.ToString(),
                                });
                            }
                        }
                        if (pitchPts.Count == 0) {
                            pitchPts.Add(new Dictionary<string, object?> { ["x"] = -40.0, ["y"] = 0.0, ["shape"] = "io" });
                            pitchPts.Add(new Dictionary<string, object?> { ["x"] = 40.0, ["y"] = 0.0, ["shape"] = "io" });
                        }

                        var vib = n.vibrato ?? new UVibrato();
                        var noteExps = new Dictionary<string, object?>();
                        var phExps = new Dictionary<int, Dictionary<string, object?>>();
                        foreach (var exp in n.phonemeExpressions) {
                            if (string.IsNullOrEmpty(exp.abbr)) continue;
                            if (exp.index.HasValue && exp.index.Value != 0) {
                                if (!phExps.TryGetValue(exp.index.Value, out var dict)) {
                                    dict = new Dictionary<string, object?>();
                                    phExps[exp.index.Value] = dict;
                                }
                                dict[exp.abbr] = Math.Round((double)exp.value, 4);
                            } else {
                                noteExps[exp.abbr] = Math.Round((double)exp.value, 4);
                            }
                        }

                        notesOut.Add(new Dictionary<string, object?> {
                            ["id"] = Guid.NewGuid().ToString(),
                            ["position"] = n.position,
                            ["duration"] = n.duration,
                            ["tone"] = n.tone,
                            ["lyric"] = lyricOut,
                            ["tuning"] = n.tuning,
                            ["pitch_curve"] = pitchPts,
                            ["snap_first"] = n.pitch?.snapFirst ?? true,
                            ["vibrato"] = new Dictionary<string, object?> {
                                ["length"] = Math.Round((double)vib.length, 4),
                                ["period"] = Math.Round((double)vib.period, 4),
                                ["depth"] = Math.Round((double)vib.depth, 4),
                                ["in"] = Math.Round((double)vib.@in, 4),
                                ["out"] = Math.Round((double)vib.@out, 4),
                                ["shift"] = Math.Round((double)vib.shift, 4),
                                ["drift"] = Math.Round((double)vib.drift, 4),
                                ["vol_link"] = Math.Round((double)vib.volLink, 4),
                            },
                            ["expressions"] = noteExps,
                            ["phoneme_expressions"] = phExps.Count > 0
                                ? phExps.ToDictionary(kv => kv.Key, kv => (object?)kv.Value)
                                : new Dictionary<int, object?>(),
                            ["phoneme"] = phonemeOut,
                            ["phoneme_overrides"] = new Dictionary<string, object?>(),
                            ["phonemizer"] = string.IsNullOrWhiteSpace(n.PhonemizerOverride) ? null : n.PhonemizerOverride,
                        });
                    }

                    var curvesOut = new SortedDictionary<string, SortedDictionary<int, int>>(StringComparer.Ordinal);
                    foreach (var c in vp.curves) {
                        if (c == null || c.IsEmpty || string.IsNullOrEmpty(c.abbr)) continue;
                        var pts = new SortedDictionary<int, int>();
                        int count = Math.Min(c.xs.Count, c.ys.Count);
                        for (int i = 0; i < count; i++) {
                            pts[c.xs[i]] = c.ys[i];
                        }
                        if (pts.Count > 0) {
                            curvesOut[c.abbr] = pts;
                        }
                    }

                    voicePartsOut.Add(new Dictionary<string, object?> {
                        ["name"] = vp.name ?? $"Voice Part {voicePartsOut.Count + 1}",
                        ["position"] = vp.position,
                        ["duration"] = Math.Max(project.resolution, vp.Duration),
                        ["notes"] = notesOut,
                        ["curves"] = curvesOut,
                    });
                }

                var audioPartsOut = new List<Dictionary<string, object?>>();
                foreach (var wp in project.parts.OfType<UWavePart>().Where(p => p.trackNo == ti).OrderBy(p => p.position)) {
                    double offsetMs = wp.skip > 0 ? Math.Max(0.0, wp.GetSkipMs(project)) : 0.0;
                    double trimMs = wp.trim > 0 ? Math.Max(0.0, wp.GetTrimMs(project)) : 0.0;
                    int durTicks = wp.Duration;
                    if (durTicks <= 0 && wp.fileDurationMs > 0) {
                        double startMs = project.timeAxis.TickPosToMsPos(wp.position);
                        durTicks = Math.Max(0, project.timeAxis.TicksBetweenMsPos(startMs, startMs + Math.Max(0.0, wp.fileDurationMs - offsetMs - trimMs)));
                    }
                    audioPartsOut.Add(new Dictionary<string, object?> {
                        ["name"] = wp.name ?? Path.GetFileName(wp.FilePath ?? "audio.wav"),
                        ["path"] = wp.FilePath ?? string.Empty,
                        ["position"] = wp.position,
                        ["duration"] = Math.Max(0, durTicks),
                        ["source_duration_ms"] = Math.Round(wp.fileDurationMs, 3),
                        ["source_offset_ms"] = Math.Round(offsetMs, 3),
                        ["trim_end_ms"] = Math.Round(trimMs, 3),
                        ["fade_in"] = wp.fadein,
                        ["fade_out"] = wp.fadeout,
                        ["peaks"] = new List<object>(),
                        ["waveform"] = new List<object>(),
                    });
                }

                string phonemizerOut = track.Singer?.SingerType is USingerType.SynthV1 or USingerType.SynthV2
                    ? "synthv-phones"
                    : (track.Phonemizer?.Id ?? "OpenUtau.Core.DefaultPhonemizer");

                var trackOut = new Dictionary<string, object?> {
                    ["name"] = track.TrackName ?? $"Track {ti + 1}",
                    ["phonemizer"] = phonemizerOut,
                    ["engine_id"] = engineId,
                    ["engine_selected"] = hasSinger && voicePartsOut.Count > 0,
                    ["voicebank_name"] = singerNameOut,
                    ["singer_name"] = singerNameOut,
                    ["synthv_seed"] = 0,
                    ["synthv_pitch_seed"] = 0,
                    ["singer_id"] = singerIdOut,
                    ["voice_color"] = null,
                    ["expression_descriptors"] = new List<object>(),
                    ["voice_parts"] = voicePartsOut,
                    ["audio_parts"] = audioPartsOut,
                    ["mute"] = track.Mute,
                    ["solo"] = track.Solo,
                    ["volume"] = Math.Round(DbToLinearVolume(track.Volume), 6),
                    ["pan"] = Math.Round(Math.Clamp(track.Pan / 100.0, -1.0, 1.0), 6),
                };
                tracksOut.Add(trackOut);
            }

            var root = new Dictionary<string, object?> {
                ["id"] = Guid.NewGuid().ToString(),
                ["name"] = string.IsNullOrWhiteSpace(project.name) ? Path.GetFileNameWithoutExtension(filePath) : project.name,
                ["bpm"] = firstTempo?.bpm ?? 120.0,
                ["expression_descriptors"] = expDescs,
                ["time_signature_numerator"] = firstTs?.beatPerBar ?? 4,
                ["time_signature_denominator"] = firstTs?.beatUnit ?? 4,
                ["metronome"] = false,
                ["tracks"] = tracksOut,
            };

            string yaml = LoidSerializer.Serialize(root);
            File.WriteAllText(filePath, yaml, Encoding.UTF8);
        }

        private static USinger? MatchInstalledSinger(List<string> candidates, string engineId) {
            if (candidates.Count == 0) return null;
            Dictionary<string, USinger>? singers;
            try {
                singers = SingerManager.Inst?.Singers;
            } catch {
                return null;
            }
            if (singers == null || singers.Count == 0) return null;

            var all = singers.Values.Where(s => s != null && s.Found).ToList();
            if (all.Count == 0) return null;

            bool EngineMatches(USinger s) {
                if (string.IsNullOrWhiteSpace(engineId)) return true;
                string e = engineId.Trim().ToLowerInvariant();
                return e switch {
                    "synthv" or "synthv1" or "synthv2" or "sv" => s.SingerType is USingerType.SynthV1 or USingerType.SynthV2,
                    "vocaloid" or "vocaloid345" or "vocaloid6" or "vocaloid7" =>
                        s.SingerType is USingerType.VOCALOID345 or USingerType.Vocaloid6 or USingerType.Vocaloid7,
                    "diffsinger" => s.SingerType == USingerType.DiffSinger,
                    "utau" or "classic" => s.SingerType == USingerType.Classic,
                    "voicevox" => s.SingerType == USingerType.Voicevox,
                    "cevio" => s.SingerType == USingerType.CeVIO,
                    "deepvocal" => s.SingerType == USingerType.DeepVocal,
                    _ => true,
                };
            }

            USinger? PickBest(IEnumerable<USinger> matches) {
                var list = matches.ToList();
                if (list.Count == 0) return null;
                return list.FirstOrDefault(EngineMatches) ?? list[0];
            }

            // Tier 1: exact ID or Name match
            foreach (var cand in candidates) {
                var exactId = PickBest(all.Where(s => string.Equals(s.Id, cand, StringComparison.OrdinalIgnoreCase)));
                if (exactId != null) return exactId;
                var exactName = PickBest(all.Where(s => string.Equals(s.Name, cand, StringComparison.OrdinalIgnoreCase)));
                if (exactName != null) return exactName;
                var localized = PickBest(all.Where(s =>
                    s.LocalizedNames != null &&
                    s.LocalizedNames.Values.Any(ln => string.Equals(ln, cand, StringComparison.OrdinalIgnoreCase))));
                if (localized != null) return localized;
            }

            // Tier 2: folder name match
            foreach (var cand in candidates) {
                var byFolder = PickBest(all.Where(s => {
                    if (string.IsNullOrEmpty(s.Location)) return false;
                    string folder = Path.GetFileName(s.Location.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar));
                    return string.Equals(folder, cand, StringComparison.OrdinalIgnoreCase);
                }));
                if (byFolder != null) return byFolder;
            }

            // Tier 3: normalized match (ignores brackets, spaces, underscores, hyphens, case)
            foreach (var cand in candidates) {
                string nc = NormalizeName(cand);
                if (string.IsNullOrEmpty(nc)) continue;
                var byNorm = PickBest(all.Where(s =>
                    NormalizeName(s.Name) == nc || NormalizeName(s.Id) == nc));
                if (byNorm != null) return byNorm;
            }

            // Tier 4: normalized base name stripping common edition suffixes ("AI", "AI 2", "Lite", "V4X", etc.)
            foreach (var cand in candidates) {
                string bc = StripEditionSuffix(NormalizeName(cand));
                if (string.IsNullOrEmpty(bc)) continue;
                var byBase = PickBest(all.Where(s =>
                    EngineMatches(s) &&
                    (StripEditionSuffix(NormalizeName(s.Name)) == bc ||
                     StripEditionSuffix(NormalizeName(s.Id)) == bc)));
                if (byBase != null) return byBase;
            }

            return null;
        }

        private static string NormalizeName(string? name) {
            if (string.IsNullOrWhiteSpace(name)) return string.Empty;
            string s = BracketsRegex.Replace(name, " ");
            s = WhitespaceSepRegex.Replace(s.Trim(), " ").ToLowerInvariant();
            return s;
        }

        private static string StripEditionSuffix(string normalized) {
            if (string.IsNullOrEmpty(normalized)) return string.Empty;
            string prev;
            string cur = normalized;
            do {
                prev = cur;
                cur = EditionSuffixRegex.Replace(cur, string.Empty).Trim();
            } while (cur != prev);
            return cur;
        }

        private static Phonemizer ResolvePhonemizer(string phonemizerId, USinger? singer) {
            var allFactories = PhonemizerFactory.GetAll();
            if (!string.IsNullOrWhiteSpace(phonemizerId)) {
                var factory = allFactories.FirstOrDefault(f =>
                    string.Equals(f.type?.FullName, phonemizerId, StringComparison.OrdinalIgnoreCase) ||
                    string.Equals(f.tag, phonemizerId, StringComparison.OrdinalIgnoreCase) ||
                    string.Equals(f.name, phonemizerId, StringComparison.OrdinalIgnoreCase));
                if (factory != null) {
                    var created = factory.Create();
                    if (created != null) return created;
                }
            }
            if (singer != null && !string.IsNullOrWhiteSpace(singer.DefaultPhonemizer)) {
                var factory = PhonemizerFactory.Get(singer.DefaultPhonemizer);
                var created = factory?.Create();
                if (created != null) return created;
            }
            return PhonemizerFactory.Get(typeof(DefaultPhonemizer)).Create();
        }

        private static string MapEngineId(USingerType? type) => type switch {
            USingerType.SynthV1 or USingerType.SynthV2 => "synthv",
            USingerType.DiffSinger => "diffsinger",
            USingerType.VOCALOID345 or USingerType.Vocaloid6 or USingerType.Vocaloid7 => "vocaloid",
            USingerType.Voicevox => "voicevox",
            USingerType.CeVIO => "cevio",
            USingerType.DeepVocal => "deepvocal",
            _ => "utau",
        };

        private static double LinearVolumeToDb(double linear) {
            if (linear <= 0.0) return -24.0;
            return Math.Clamp(MusicMath.LinearToDecibel(linear), -24.0, 12.0);
        }

        private static double DbToLinearVolume(double db) {
            if (db <= -24.0) return 0.0;
            return MusicMath.DecibelToLinear(db);
        }

        private static double ImportPan(double pan) {
            if (Math.Abs(pan) <= 1.0) {
                return Math.Clamp(pan * 100.0, -100.0, 100.0);
            }
            return Math.Clamp(pan, -100.0, 100.0);
        }

        private static UExpressionDescriptor? ParseExpressionDescriptor(string? key, Dictionary<object, object>? dict) {
            if (dict == null) return null;
            string abbr = (GetString(dict, "abbr") ?? key ?? string.Empty).Trim().ToLowerInvariant();
            if (string.IsNullOrEmpty(abbr)) return null;
            string name = GetString(dict, "name") ?? abbr;
            int typeInt = GetInt(dict, "type", 0);
            var type = Enum.IsDefined(typeof(UExpressionType), typeInt) ? (UExpressionType)typeInt : UExpressionType.Numerical;
            if (type == UExpressionType.Options) {
                var opts = GetList(dict, "options")?.Select(o => o?.ToString() ?? string.Empty).ToArray() ?? Array.Empty<string>();
                if (opts.Length == 0) opts = new[] { "" };
                return new UExpressionDescriptor(name, abbr, GetBool(dict, "is_flag", false), opts);
            }
            float min = (float)GetDouble(dict, "min", 0.0);
            float max = (float)GetDouble(dict, "max", 100.0);
            if (max < min) (min, max) = (max, min);
            float def = (float)GetDouble(dict, "default_value", min);
            return new UExpressionDescriptor(name, abbr, min, max, def, GetString(dict, "flag") ?? string.Empty,
                skipOutputIfDefault: GetBool(dict, "skip_output_if_default", false)) {
                type = type,
                isFlag = GetBool(dict, "is_flag", false),
            };
        }

        private static void ImportNoteExpressions(UProject project, UTrack track, UNote note, Dictionary<object, object>? dict, int index) {
            if (dict == null) return;
            foreach (var kv in dict) {
                string abbr = (kv.Key?.ToString() ?? string.Empty).Trim().ToLowerInvariant();
                if (string.IsNullOrEmpty(abbr)) continue;
                if (TryParseDouble(kv.Value, out double val)) {
                    AddNoteExpression(project, track, note, abbr, val, index);
                }
            }
        }

        private static void AddNoteExpression(UProject project, UTrack track, UNote note, string abbr, double value, int index) {
            if (!track.TryGetExpDescriptor(project, abbr, out var desc)) return;
            if (desc.type == UExpressionType.Curve || desc.type == UExpressionType.MaskedCurve) return;
            note.phonemeExpressions.Add(new UExpression(desc) {
                index = index,
                value = (float)value,
            });
        }

        private static List<(int tick, int val)> ParseCurvePoints(object? rawCurve) {
            var result = new List<(int tick, int val)>();
            if (rawCurve is Dictionary<object, object> dict) {
                // Support either { tick: value } or { xs: [...], ys: [...] }
                if (dict.TryGetValue("xs", out var xsObj) && dict.TryGetValue("ys", out var ysObj) &&
                    xsObj is List<object> xs && ysObj is List<object> ys) {
                    int n = Math.Min(xs.Count, ys.Count);
                    for (int i = 0; i < n; i++) {
                        if (TryParseDouble(xs[i], out double x) && TryParseDouble(ys[i], out double y)) {
                            result.Add(((int)Math.Round(x), (int)Math.Round(y)));
                        }
                    }
                    return result;
                }
                foreach (var kv in dict) {
                    if (TryParseDouble(kv.Key, out double x) && TryParseDouble(kv.Value, out double y)) {
                        result.Add(((int)Math.Round(x), (int)Math.Round(y)));
                    }
                }
            }
            return result;
        }

        private static string GetLyricString(Dictionary<object, object> dict, string key) {
            if (!TryGet(dict, key, out var val) || val == null) return string.Empty;
            if (val is bool b) return b ? "yes" : "no";
            return val.ToString() ?? string.Empty;
        }

        private static bool TryGet(Dictionary<object, object> dict, string key, out object? value) {
            if (dict.TryGetValue(key, out value)) return true;
            foreach (var kv in dict) {
                if (string.Equals(kv.Key?.ToString(), key, StringComparison.OrdinalIgnoreCase)) {
                    value = kv.Value;
                    return true;
                }
            }
            value = null;
            return false;
        }

        private static string? GetString(Dictionary<object, object> dict, string key) {
            if (!TryGet(dict, key, out var val) || val == null) return null;
            return val.ToString();
        }

        private static bool GetBool(Dictionary<object, object> dict, string key, bool fallback) {
            if (!TryGet(dict, key, out var val) || val == null) return fallback;
            if (val is bool b) return b;
            return bool.TryParse(val.ToString(), out bool parsed) ? parsed : fallback;
        }

        private static int GetInt(Dictionary<object, object> dict, string key, int fallback) {
            if (!TryGet(dict, key, out var val) || val == null) return fallback;
            return TryParseDouble(val, out double d) ? (int)Math.Round(d) : fallback;
        }

        private static double GetDouble(Dictionary<object, object> dict, string key, double fallback) {
            if (!TryGet(dict, key, out var val) || val == null) return fallback;
            return TryParseDouble(val, out double d) ? d : fallback;
        }

        private static bool TryParseDouble(object? val, out double result) {
            result = 0;
            if (val == null) return false;
            switch (val) {
                case double d: result = d; return true;
                case float f: result = f; return true;
                case int i: result = i; return true;
                case long l: result = l; return true;
                case decimal m: result = (double)m; return true;
                default:
                    return double.TryParse(val.ToString(), NumberStyles.Float, CultureInfo.InvariantCulture, out result);
            }
        }

        private static Dictionary<object, object>? GetDict(Dictionary<object, object> dict, string key) {
            return TryGet(dict, key, out var val) ? val as Dictionary<object, object> : null;
        }

        private static List<object>? GetList(Dictionary<object, object> dict, string key) {
            return TryGet(dict, key, out var val) ? val as List<object> : null;
        }
    }
}

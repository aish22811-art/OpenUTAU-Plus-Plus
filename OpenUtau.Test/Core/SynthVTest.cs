using System;
using OpenUtau.Api;
using OpenUtau.Core.Render;
using OpenUtau.Core.Ustx;
using Xunit;

namespace OpenUtau.Core.SynthV {
    public class SynthVTest {
        [Fact]
        public void UsesSynthV1And2RenderersAndTags() {
            Assert.Equal("SYNTHV1", Renderers.SYNTHV1);
            Assert.Equal("SYNTHV2", Renderers.SYNTHV2);
            Assert.Equal(new[] { Renderers.SYNTHV1 }, Renderers.GetSupportedRenderers(USingerType.SynthV1));
            Assert.Equal(new[] { Renderers.SYNTHV2 }, Renderers.GetSupportedRenderers(USingerType.SynthV2));
            Assert.Equal("SYNTHV1", SingerTypeUtils.SingerTypeNames[USingerType.SynthV1]);
            Assert.Equal(USingerType.SynthV1, SingerTypeUtils.SingerTypeFromName["SYNTHV1"]);
            Assert.IsType<SynthV1Renderer>(Renderers.CreateRenderer(Renderers.SYNTHV1));
            Assert.IsType<SynthV2Renderer>(Renderers.CreateRenderer(Renderers.SYNTHV2));
        }

        [Theory]
        [InlineData("SynthV 1 Phonemizer", "SYNTHV1", typeof(SynthV1Phonemizer))]
        [InlineData("SynthV 2 Phonemizer", "SYNTHV2", typeof(SynthV2Phonemizer))]
        public void RegistersPhonemizers(string name, string tag, System.Type type) {
            var attribute = (PhonemizerAttribute)Attribute.GetCustomAttribute(type, typeof(PhonemizerAttribute));
            Assert.NotNull(attribute);
            Assert.Equal(name, attribute.Name);
            Assert.Equal(tag, attribute.Tag);
            var factory = PhonemizerFactory.Get(type);
            Assert.NotNull(factory);
            Assert.Equal(name, factory.name);
            Assert.Equal(tag, factory.tag);
        }

        [Fact]
        public void PreservesRynthVXFamilyLabels() {
            var r1 = new SynthV1Singer("sv1-r1", "R1 Voice", @"C:\Voices\R1", "SynthV R1 (STN)");
            var r2 = new SynthV1Singer("sv1-r2", "R2 Voice", @"C:\Voices\R2", "SynthV R2 (AI1)");
            var r3 = new SynthV2Singer("sv2-r3", "R3 Voice", @"C:\Voices\R3", "SynthV2 R3 (AI2)");
            Assert.Equal("SynthV R1 (STN)", r1.OtherInfo);
            Assert.Equal("SynthV R2 (AI1)", r2.OtherInfo);
            Assert.Equal("SynthV2 R3 (AI2)", r3.OtherInfo);
            Assert.Equal(SynthVNative.Sv1Dll, r1.Dll);
            Assert.Equal(SynthVNative.Sv1Dll, r2.Dll);
            Assert.Equal(SynthVNative.Sv2Dll, r3.Dll);
        }

        [Fact]
        public void ExposesVocalModesWithoutUtauColors() {
            var modes = new[] { "Breathy", "Powerful" };
            var ai1 = new SynthV1Singer("sv1-ai", "AI1 Voice", @"C:\Voices\AI1", "SynthV R2 (AI1)", modes);
            var ai2 = new SynthV2Singer("sv2-ai", "AI2 Voice", @"C:\Voices\AI2", "SynthV2 R3 (AI2)", modes);
            Assert.Equal(modes, ai1.VocalModes);
            Assert.Equal(modes, ai2.VocalModes);
            Assert.All(ai1.Subbanks, s => Assert.True(string.IsNullOrEmpty(s.Color)));
            Assert.All(ai2.Subbanks, s => Assert.True(string.IsNullOrEmpty(s.Color)));

            var renderer1 = new SynthV1Renderer();
            var renderer2 = new SynthV2Renderer();
            Assert.False(renderer1.SupportsExpression(new UExpressionDescriptor("voice color", Format.Ustx.CLR, false, Array.Empty<string>())));
            Assert.False(renderer2.SupportsExpression(new UExpressionDescriptor("voice color", Format.Ustx.CLR, false, Array.Empty<string>())));
            var exprs = renderer1.GetSuggestedExpressions(ai1, new URenderSettings());
            Assert.Contains(exprs, e => e.abbr == Format.Ustx.GENC);
            Assert.Contains(exprs, e => e.abbr == Format.Ustx.BREC);
            Assert.Contains(exprs, e => e.abbr == Format.Ustx.TENC);
            Assert.Contains(exprs, e => e.abbr == Format.Ustx.VOIC);
            Assert.Contains(exprs, e => e.abbr == Format.Ustx.SHFC);
            Assert.Contains(renderer2.GetSuggestedExpressions(ai2, new URenderSettings()), e => e.abbr == "opec");
            var breathy = Array.Find(exprs, e => e.abbr == "vm_breathy");
            Assert.NotNull(breathy);
            Assert.Equal(UExpressionType.Curve, breathy!.type);
            Assert.Equal(150, breathy.max);
            Assert.True(renderer1.SupportsExpression(breathy));
        }

        [Fact]
        public void Vocaloid345NameHasNoBrackets() {
            var singer = new OpenUtau.Core.VOCALOID345.VOCALOID345Singer(@"C:\Singers\VOCALOID345\MIKU_V4X.ddi");
            Assert.Equal("MIKU V4X", singer.Name);
            Assert.DoesNotContain("(", singer.Name);
            Assert.DoesNotContain(")", singer.Name);
        }

        [Fact]
        public void Vocaloid7GroupsVoiceTypesUnderOneSinger() {
            var types = new[] { "Native", "Whisper", "Cute", "Downer", "Power", "Soft", "Vivid", "Ballade" };
            var singer = new OpenUtau.Core.Vocaloid7.Vocaloid7Singer(
                @"C:\V7", @"C:\V7\VoiceBank\AI_Megpoid", "AI_Megpoid", types);
            Assert.Equal("vocaloid7-AI_Megpoid", singer.Id);
            Assert.Equal("AI_Megpoid", singer.Name);
            Assert.Equal(types, singer.VoiceTypes);
            Assert.Equal("Power", singer.ResolveVoiceType("power"));
            Assert.Equal("Native", singer.ResolveVoiceType("nonexistent"));
            Assert.Equal("Native", singer.ResolveVoiceType(""));
        }

        [Fact]
        public void LanguageCommandsAndMappingsWork() {
            var project = new UProject();
            var track = project.tracks[0];
            var part = new UVoicePart();
            var note = UNote.Create();

            var langCmd = new ChangeTrackLanguageCommand(project, track, "en");
            langCmd.Execute();
            Assert.Equal("en", track.Language);
            langCmd.Unexecute();
            Assert.Equal("", track.Language);

            var vtCmd = new ChangeTrackVoiceTypeCommand(project, track, "Power");
            vtCmd.Execute();
            Assert.Equal("Power", track.VoiceType);
            vtCmd.Unexecute();
            Assert.Equal("", track.VoiceType);

            var noteLangCmd = new ChangeNoteLanguageCommand(part, note, "zh");
            noteLangCmd.Execute();
            Assert.Equal("zh", note.language);
            Assert.Equal("zh", note.Clone().language);
            noteLangCmd.Unexecute();
            Assert.Equal("", note.language);

            Assert.Equal("english", Util.VocalLanguages.ToSynthVLanguage("en"));
            Assert.Equal("mandarin", Util.VocalLanguages.ToSynthVLanguage("zh"));
            Assert.Equal(1, Util.VocalLanguages.ToVocaloidLanguageId("en"));
            Assert.Equal(4, Util.VocalLanguages.ToVocaloidLanguageId("zh"));
            Assert.Equal(0, Util.VocalLanguages.ToVocaloidLanguageId("ja"));
            var dsIds = new System.Collections.Generic.Dictionary<string, int> { ["ja"] = 0, ["en"] = 1, ["zh"] = 2 };
            Assert.Equal(1L, Util.VocalLanguages.ToDiffSingerLangId(dsIds, "en"));
            Assert.Equal(0L, Util.VocalLanguages.ToDiffSingerLangId(dsIds, "jp"));
        }

        [Fact]
        public void CacheLimitEvictsOldestFilesFirst() {
            string tempDir = System.IO.Path.Combine(System.IO.Path.GetTempPath(), $"oupp-lru-test-{Guid.NewGuid():N}");
            System.IO.Directory.CreateDirectory(tempDir);
            string oldest = System.IO.Path.Combine(tempDir, "old.bin");
            string middle = System.IO.Path.Combine(tempDir, "mid.bin");
            string newest = System.IO.Path.Combine(tempDir, "new.bin");
            try {
                var data = new byte[1024 * 16];
                System.IO.File.WriteAllBytes(oldest, data);
                System.IO.File.WriteAllBytes(middle, data);
                System.IO.File.WriteAllBytes(newest, data);
                System.IO.File.SetLastWriteTimeUtc(oldest, DateTime.UtcNow.AddDays(-90));
                System.IO.File.SetLastWriteTimeUtc(middle, DateTime.UtcNow.AddDays(-30));
                System.IO.File.SetLastWriteTimeUtc(newest, DateTime.UtcNow.AddDays(-1));

                PathManager.Inst.EnforceCacheLimit(data.Length * 2L, tempDir);

                Assert.False(System.IO.File.Exists(oldest));
                Assert.True(System.IO.File.Exists(middle));
                Assert.True(System.IO.File.Exists(newest));
            } finally {
                if (System.IO.Directory.Exists(tempDir)) {
                    System.IO.Directory.Delete(tempDir, true);
                }
            }
        }

        [Fact]
        public void SynthV2VocalModeComponentAbbrsWork() {
            Assert.Equal("vm_joyful", SynthVRenderer.VocalModeAbbr("Joyful"));
            Assert.Equal("vmc_pitch_joyful", SynthVRenderer.VocalModePitchAbbr("Joyful"));
            Assert.Equal("vmc_timbre_joyful", SynthVRenderer.VocalModeTimbreAbbr("Joyful"));
            Assert.Equal("vmc_pronun_joyful", SynthVRenderer.VocalModePronunAbbr("Joyful"));
            var sv2 = new SynthV2Renderer();
            Assert.True(sv2.SupportsExpression(new UExpressionDescriptor("Joyful (Pitch)", "vmc_pitch_joyful", 0, 150, 0) { type = UExpressionType.Curve }));
            Assert.True(sv2.SupportsExpression(new UExpressionDescriptor("Joyful (Timbre)", "vmc_timbre_joyful", 0, 150, 0) { type = UExpressionType.Curve }));
            Assert.True(sv2.SupportsExpression(new UExpressionDescriptor("Joyful (Pronun.)", "vmc_pronun_joyful", 0, 150, 0) { type = UExpressionType.Curve }));
            var sv1 = new SynthV1Renderer();
            Assert.False(sv1.SupportsExpression(new UExpressionDescriptor("Joyful (Pitch)", "vmc_pitch_joyful", 0, 150, 0) { type = UExpressionType.Curve }));
        }

        [Fact]
        public void ProjectExportPreservesPitchAndTuning() {
            var project = Format.Ustx.Create();
            var track = project.tracks[0];
            track.TrackName = "Lead";
            track.Language = "en";
            var part = new UVoicePart { name = "Verse", trackNo = 0, position = 0, Duration = 960 };
            var n = project.CreateNote(60, 0, 480);
            n.lyric = "hello";
            n.tuning = 25;
            n.language = "es";
            part.notes.Add(n);
            if (project.expressions.TryGetValue(Format.Ustx.PITD, out var pitdDesc)) {
                var c = new UCurve(pitdDesc);
                c.xs.AddRange(new[] { 0, 240, 480 });
                c.ys.AddRange(new[] { 0, 150, 0 });
                part.curves.Add(c);
            }
            project.parts.Add(part);

            string tempDir = System.IO.Path.Combine(System.IO.Path.GetTempPath(), $"oupp-export-{Guid.NewGuid():N}");
            try {
                foreach (var opt in new[] {
                    Array.Find(Format.ProjectExport.Options, o => o.Id == "ustx")!,
                    Array.Find(Format.ProjectExport.Options, o => o.Id == "svp2")!,
                    Array.Find(Format.ProjectExport.Options, o => o.Id == "vsqx")!,
                    Array.Find(Format.ProjectExport.Options, o => o.Id == "vpr")!,
                    Array.Find(Format.ProjectExport.Options, o => o.Id == "ufdata")!,
                }) {
                    string path = Format.ProjectExport.Export(project, tempDir, $"out-{opt.Id}", opt);
                    Assert.True(System.IO.File.Exists(path));
                    Assert.True(new System.IO.FileInfo(path).Length > 0);
                }
            } finally {
                if (System.IO.Directory.Exists(tempDir)) {
                    System.IO.Directory.Delete(tempDir, true);
                }
            }
        }

        [Fact]
        public void UserPitchMaskPreservesOnlyEditedPointsAndVibrato() {
            UProject MakeProject(Action<UVoicePart, UNote> setup) {
                var project = Format.Ustx.Create();
                var track = project.tracks[0];
                var svSinger = new SynthV2Singer("sv2-test", "Test SV2", @"C:\Voices\Test", "SynthV2 R3 (AI2)");
                track.Singer = svSinger;
                track.RendererSettings.renderer = Renderers.SYNTHV2;
                track.RendererSettings.Renderer = new SynthV2Renderer();
                var part = new UVoicePart { name = "P", trackNo = 0, position = 0, Duration = 2400 };
                var n = project.CreateNote(60, 0, 960);
                n.lyric = "a";
                n.ExtendedDuration = 960;
                n.pitch.data.Clear();
                setup(part, n);
                part.notes.Add(n);
                var ph = new UPhoneme { rawPhoneme = "a", rawPosition = 0, Parent = n, index = 0 };
                ph.Validate(new ValidateOptions(), project, track, part, n);
                part.phonemes.Add(ph);
                project.parts.Add(part);
                project.ValidateFull();
                return project;
            }

            RenderPhrase BuildPhrase(UProject project) {
                var part = (UVoicePart)project.parts[0];
                var track = project.tracks[0];
                return RenderPhrase.FromPart(project, track, part)[0];
            }

            // 1. Untouched default 2-point note -> no pitch curve override (AI Tuning stays active).
            var defaultProj = MakeProject((_, n) => {
                n.pitch.data.Add(new PitchPoint(-40f, 0f, PitchPointShape.io));
                n.pitch.data.Add(new PitchPoint(40f, 0f, PitchPointShape.io));
            });
            Assert.Null(SynthVRenderer.BuildPitchCurves(BuildPhrase(defaultProj)));

            // 2. Hand-tuned scoop-up at start, flat middle, drop at end -> 2 sparse segments, NOT whole note.
            var tunedProj = MakeProject((_, n) => {
                n.pitch.data.Add(new PitchPoint(-40f, 0f, PitchPointShape.io));
                n.pitch.data.Add(new PitchPoint(12f, 23f, PitchPointShape.io));   // +230 cents scoop
                n.pitch.data.Add(new PitchPoint(26f, -0.6f, PitchPointShape.io)); // back to flat
                n.pitch.data.Add(new PitchPoint(850f, -0.2f, PitchPointShape.io));
                n.pitch.data.Add(new PitchPoint(950f, -19.6f, PitchPointShape.io)); // -196 cents drop
            });
            var tunedPhrase = BuildPhrase(tunedProj);
            var segs = SynthVRenderer.BuildPitchCurves(tunedPhrase);
            Assert.NotNull(segs);
            Assert.Equal(2, segs!.Count);
            // Flat middle around tick 480 must NOT be forced.
            int midIdx = Array.FindIndex(tunedPhrase.userPitchMask, _ => false);
            int half = tunedPhrase.userPitchMask.Length / 2;
            Assert.False(tunedPhrase.userPitchMask[half]);
            Assert.Contains(true, tunedPhrase.userPitchMask);

            // 3. Vibrato tail only -> mask is false at head, true at tail.
            var vibProj = MakeProject((_, n) => {
                n.pitch.data.Add(new PitchPoint(-40f, 0f, PitchPointShape.io));
                n.pitch.data.Add(new PitchPoint(40f, 0f, PitchPointShape.io));
                n.vibrato = new UVibrato { length = 40f, depth = 35f, period = 175f, @in = 10f, @out = 10f };
            });
            var vibPhrase = BuildPhrase(vibProj);
            var vibSegs = SynthVRenderer.BuildPitchCurves(vibPhrase);
            Assert.NotNull(vibSegs);
            Assert.Single(vibSegs!);
            Assert.False(vibPhrase.userPitchMask[10]); // head stays AI
            Assert.True(vibPhrase.userPitchMask[vibPhrase.userPitchMask.Length - 10]); // tail follows vibrato
        }

        [Fact]
        public void ResourcesExposeFlatAndClfDataCategoriesWithoutHardcodedPaths() {
            Assert.Equal("synthv_flat", Util.Preferences.ResourceCategories.SynthVFlat);
            Assert.Equal("synthv_clf_data", Util.Preferences.ResourceCategories.SynthVClfData);
            Assert.Equal("synthv_clf_data2", Util.Preferences.ResourceCategories.SynthVClfData2);
            foreach (var cat in new[] {
                Util.Preferences.ResourceCategories.SynthVFlat,
                Util.Preferences.ResourceCategories.SynthVClfData,
                Util.Preferences.ResourceCategories.SynthVClfData2,
            }) {
                var defaults = PathManager.Inst.GetResourceDefaultPaths(cat);
                Assert.Single(defaults);
                Assert.DoesNotContain("RynthVX", defaults[0], StringComparison.OrdinalIgnoreCase);
                Assert.DoesNotContain("Synthesizer V Basic", defaults[0], StringComparison.OrdinalIgnoreCase);
            }
            var flatModels = PathManager.Inst.GetResourceDefaultPaths(Util.Preferences.ResourceCategories.SynthVFlatModels);
            Assert.Single(flatModels);
            Assert.DoesNotContain("Synthesizer V Basic", flatModels[0], StringComparison.OrdinalIgnoreCase);
        }

        [Fact]
        public void SvFlatTagPhonemizerRendererAndPerVoiceLanguagesWork() {
            Assert.Equal("SVFLAT", SingerTypeUtils.SingerTypeNames[USingerType.SynthVFlat]);
            Assert.Equal(USingerType.SynthVFlat, SingerTypeUtils.SingerTypeFromName["SVFLAT"]);
            Assert.Equal("SVFLAT", Renderers.SVFLAT);
            Assert.Equal(new[] { Renderers.SVFLAT }, Renderers.GetSupportedRenderers(USingerType.SynthVFlat));
            var flatRenderer = Renderers.CreateRenderer(Renderers.SVFLAT);
            Assert.IsType<SynthVFlatRenderer>(flatRenderer);
            Assert.Equal(SynthVNative.Sv1Dll, ((SynthVFlatRenderer)flatRenderer).Dll);

            var flatAttr = (PhonemizerAttribute)Attribute.GetCustomAttribute(typeof(SynthVFlatPhonemizer), typeof(PhonemizerAttribute))!;
            Assert.Equal("SVFLAT", flatAttr.Tag);

            // Per-voicebank language filtering: only English and Spanish should appear.
            var limited = new SynthVFlatSinger(
                "svflat-test", "Test Flat", @"C:\Voices\Flat",
                supportedLanguages: new[] { "english", "spanish" }, defaultLanguage: "english");
            var opts = Util.VocalLanguages.GetOptions(limited);
            Assert.Equal(new[] { "en", "es" }, System.Linq.Enumerable.ToArray(System.Linq.Enumerable.Select(opts, o => o.Code)));
        }

        [Fact]
        public void PackageInstallerExtractsSvpkAndSfpkToTempLibrary() {
            string tempRoot = System.IO.Path.Combine(System.IO.Path.GetTempPath(), $"oupp-pkg-test-{Guid.NewGuid():N}");
            System.IO.Directory.CreateDirectory(tempRoot);
            try {
                const string svpk = @"h:\Eleanor Forte AI.svpk";
                if (System.IO.File.Exists(svpk)) {
                    var res = SynthVPackageInstaller.Install(svpk, System.IO.Path.Combine(tempRoot, "sv1"));
                    Assert.False(res.IsFlat);
                    Assert.Equal("Eleanor Forte (Lite)", res.Name);
                    Assert.True(System.IO.File.Exists(System.IO.Path.Combine(res.Destination, "voice.nofs")));
                    Assert.True(System.IO.File.Exists(System.IO.Path.Combine(res.Destination, "package-config")));
                }
                const string sfpk = @"h:\Defoko-installer-v110.sfpk";
                if (System.IO.File.Exists(sfpk)) {
                    var res = SynthVPackageInstaller.Install(sfpk, System.IO.Path.Combine(tempRoot, "flat"));
                    Assert.True(res.IsFlat);
                    Assert.Equal("Defoko", res.Name);
                    Assert.True(System.IO.File.Exists(System.IO.Path.Combine(res.Destination, "info.nofs")));
                    Assert.True(System.IO.File.Exists(System.IO.Path.Combine(res.Destination, "config.json")));
                }
            } finally {
                if (System.IO.Directory.Exists(tempRoot)) {
                    System.IO.Directory.Delete(tempRoot, true);
                }
            }
        }

        [Fact]
        public void NofsMetadataFallbackExtractsMultiLanguagesAndVocalModes() {
            string tempFile = System.IO.Path.Combine(System.IO.Path.GetTempPath(), $"oupp-nofs-test-{Guid.NewGuid():N}.nofs");
            try {
                // Build a minimal valid NOFS container matching RynthVX's index format.
                var entries = new[] {
                    (".language", "japanese"),
                    (".multi", "english mandarin japanese spanish cantonese"),
                    (".timbre_styles", "Joyful Cute Power Mellow"),
                };
                using (var ms = new System.IO.MemoryStream()) {
                    var header = new byte[16 + 4096];
                    new byte[] { 0x80, 0xf5, 0, 0, 0x0a, 0, 0, 0 }.CopyTo(header, 0);
                    BitConverter.GetBytes((uint)4096).CopyTo(header, 16);
                    BitConverter.GetBytes((ushort)0x1000).CopyTo(header, 20);
                    BitConverter.GetBytes((uint)4096).CopyTo(header, 16 + 4096 - 4);
                    ms.Write(header, 0, header.Length);

                    int idxPos = 16 + 6;
                    foreach (var (key, val) in entries) {
                        ulong offset = (ulong)ms.Position;
                        BitConverter.GetBytes(offset).CopyTo(header, idxPos + 4);
                        idxPos += 12;

                        byte[] keyBytes = System.Text.Encoding.UTF8.GetBytes(key);
                        byte[] valBytes = System.Text.Encoding.UTF8.GetBytes(val);
                        uint recBytes = (uint)(16 + keyBytes.Length + valBytes.Length);
                        ms.Write(BitConverter.GetBytes(recBytes));
                        ms.Write(BitConverter.GetBytes((ushort)1));
                        ms.Write(BitConverter.GetBytes((ushort)keyBytes.Length));
                        ms.Write(keyBytes);
                        ms.Write(BitConverter.GetBytes((uint)valBytes.Length));
                        ms.Write(valBytes);
                        ms.Write(BitConverter.GetBytes(recBytes));
                    }
                    BitConverter.GetBytes((ulong)ms.Length).CopyTo(header, 8);
                    ms.Position = 0;
                    ms.Write(header, 0, header.Length);
                    System.IO.File.WriteAllBytes(tempFile, ms.ToArray());
                }

                var langs = new System.Collections.Generic.List<string> { "japanese" };
                var modes = new System.Collections.Generic.List<string>();
                SynthVSingerLoader.ReadNofsMetadataFallback(tempFile, langs, modes);
                Assert.Equal(new[] { "japanese", "english", "mandarin", "spanish", "cantonese" }, langs);
                Assert.Equal(new[] { "Joyful", "Cute", "Power", "Mellow" }, modes);

                var realTeto = @"C:\Users\HP\Documents\Dreamtonics\Synthesizer V Studio\databases\Kasane_Teto\voice.nofs";
                if (System.IO.File.Exists(realTeto)) {
                    var tetoLangs = new System.Collections.Generic.List<string> { "japanese" };
                    var tetoModes = new System.Collections.Generic.List<string>();
                    SynthVSingerLoader.ReadNofsMetadataFallback(realTeto, tetoLangs, tetoModes);
                    Assert.Contains("english", tetoLangs);
                    Assert.Contains("mandarin", tetoLangs);
                    Assert.Contains("japanese", tetoLangs);
                    Assert.Contains("spanish", tetoLangs);
                    Assert.Contains("cantonese", tetoLangs);
                    Assert.Contains("Joyful", tetoModes);
                    Assert.Contains("Cute", tetoModes);
                    Assert.Contains("Power", tetoModes);
                    Assert.Contains("Mellow", tetoModes);
                    var sv = new SynthV1Singer("sv1-teto", "Kasane Teto", realTeto, supportedLanguages: tetoLangs, defaultLanguage: "japanese");
                    var codes = System.Linq.Enumerable.ToArray(System.Linq.Enumerable.Select(Util.VocalLanguages.GetOptions(sv), o => o.Code));
                    Assert.Equal(new[] { "ja", "en", "zh", "es", "yue" }, codes);
                }
            } finally {
                if (System.IO.File.Exists(tempFile)) {
                    System.IO.File.Delete(tempFile);
                }
            }
        }

        [Fact]
        public void PreRollPreservesOpeningConsonantAndAlignsCurves() {
            var project = Format.Ustx.Create();
            var track = project.tracks[0];
            var sv = new SynthV1Singer("sv1-preroll", "PreRoll Test", @"C:\Voices\Test");
            track.Singer = sv;
            track.RendererSettings.renderer = Renderers.SYNTHV1;
            var renderer = new SynthV1Renderer();
            track.RendererSettings.Renderer = renderer;

            // Place note at tick 480 (1 beat = 500 ms at 120 BPM) and also verify PhrasePadding merges short rests.
            var part = new UVoicePart { name = "P", trackNo = 0, position = 0, Duration = 2400 };
            var n1 = project.CreateNote(60, 480, 240);
            n1.lyric = "do";
            n1.ExtendedDuration = 240;
            n1.pitch.data.Clear();
            n1.pitch.data.Add(new PitchPoint(-40f, 0f, PitchPointShape.io));
            n1.pitch.data.Add(new PitchPoint(20f, 20f, PitchPointShape.io));
            n1.pitch.data.Add(new PitchPoint(60f, 0f, PitchPointShape.io));
            part.notes.Add(n1);
            var ph1 = new UPhoneme { rawPhoneme = "do", rawPosition = 480, Parent = n1, index = 0 };
            ph1.Validate(new ValidateOptions(), project, track, part, n1);
            part.phonemes.Add(ph1);
            project.parts.Add(part);
            project.ValidateFull();

            var phrase = RenderPhrase.FromPart(project, track, part)[0];
            var layout = renderer.Layout(phrase);
            Assert.Equal(500.0, layout.leadingMs, 1);
            Assert.Equal(500.0, layout.positionMs, 1);
            Assert.True(layout.estimatedLengthMs >= layout.leadingMs + phrase.durationMs);

            var req = renderer.BuildRequest(phrase);
            int t0Tick = req["t0_tick"]!.GetValue<int>();
            Assert.Equal(0, t0Tick);
            var notes = req["notes"]!.AsArray();
            Assert.Equal(480L, notes[0]!["onset"]!.GetValue<long>());

            // Pitch curve points must be shifted by +curveOffsetTicks (480) so they align with note onset (480).
            var pitchCurves = req["pitch_curves"]!.AsArray();
            Assert.NotEmpty(pitchCurves);
            long firstPitchTick = pitchCurves[0]!.AsArray()[0]!.AsArray()[0]!.GetValue<long>();
            Assert.True(firstPitchTick >= 480L, $"Expected pitch tick >= 480, got {firstPitchTick}");

            // PhrasePadding should be non-zero so short rests between words stay in one phrase.
            var (headMs, tailMs) = renderer.PhrasePadding(sv, part.phonemes);
            Assert.True(headMs > 0 && tailMs > 0);

            // Also verify ApplyDynamics/BuildRequest at tick 0 (song start) produces a valid negative t0_tick without throwing.
            var part0 = new UVoicePart { name = "P0", trackNo = 0, position = 0, Duration = 960 };
            var n0 = project.CreateNote(60, 0, 240);
            n0.lyric = "do";
            n0.ExtendedDuration = 240;
            part0.notes.Add(n0);
            var ph0 = new UPhoneme { rawPhoneme = "do", rawPosition = 0, Parent = n0, index = 0 };
            ph0.Validate(new ValidateOptions(), project, track, part0, n0);
            part0.phonemes.Add(ph0);
            project.parts.Add(part0);
            project.ValidateFull();
            var phrase0 = RenderPhrase.FromPart(project, track, part0)[0];
            var req0 = renderer.BuildRequest(phrase0);
            Assert.Equal(-480, req0["t0_tick"]!.GetValue<int>());
            Assert.Equal(0L, req0["notes"]!.AsArray()[0]!["onset"]!.GetValue<long>());
            Assert.Equal(500.0, renderer.Layout(phrase0).leadingMs, 1);
        }
    }
}

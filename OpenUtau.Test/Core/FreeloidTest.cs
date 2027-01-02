using System.IO;
using System.Linq;
using OpenUtau.Core.Format;
using OpenUtau.Core.Ustx;
using Xunit;

namespace OpenUtau.Test.Core {
    public class FreeloidTest {
        [Fact]
        public void DetectFormatByExtensionAndHeader() {
            Assert.Equal(ProjectFormats.Loid, Formats.DetectProjectFormat(@"h:\Test.loid"));
        }

        [Fact]
        public void LoadSampleTestLoidPreservesNotesPitchAndInstrumental() {
            const string samplePath = @"h:\Test.loid";
            if (!File.Exists(samplePath)) {
                return;
            }
            var project = Freeloid.Load(samplePath);
            Assert.Equal("Untitled Freeloid Project", project.name);
            Assert.Single(project.tempos);
            Assert.Equal(120.0, project.tempos[0].bpm);
            Assert.Equal(4, project.timeSignatures[0].beatPerBar);
            Assert.Equal(4, project.timeSignatures[0].beatUnit);
            Assert.Equal(2, project.tracks.Count);

            // Track 1: voicebank name retained (missing or matched if installed), 14 notes + pitd curve
            var voiceTrack = project.tracks[0];
            Assert.Equal("Track 1", voiceTrack.TrackName);
            Assert.NotNull(voiceTrack.Singer);
            Assert.Contains("Kasane Teto", voiceTrack.Singer.Name);
            Assert.Equal(0.0, voiceTrack.Volume, precision: 2);

            var voicePart = project.parts.OfType<UVoicePart>().Single();
            Assert.Equal(0, voicePart.trackNo);
            Assert.Equal(14, voicePart.notes.Count);
            Assert.Equal("ki", voicePart.notes.ElementAt(6).lyric);
            Assert.Equal("te", voicePart.notes.ElementAt(13).lyric);

            var pitd = voicePart.curves.FirstOrDefault(c => c.abbr == Ustx.PITD);
            Assert.NotNull(pitd);
            Assert.Equal(1122, pitd!.xs.Count);
            Assert.Equal(375, pitd.xs.First());
            Assert.Equal(59365, pitd.xs.Last());
            Assert.Equal(-123, pitd.ys[1]);

            // Track 2: instrumental audio part retained
            var wavePart = project.parts.OfType<UWavePart>().Single();
            Assert.Equal(1, wavePart.trackNo);
            Assert.Equal("All Save Challenge_inst.wav", wavePart.name);
            Assert.Equal(0, wavePart.position);
            Assert.Contains("All Save Challenge_inst.wav", wavePart.FilePath);
            Assert.True(wavePart.fileDurationMs > 180000);
        }

        [Fact]
        public void RoundTripPreservesPitchTuningVoicebankNotesAndInstrumentals() {
            var project = new UProject { name = "RoundTrip Loid" };
            Ustx.AddDefaultExpressions(project);
            project.tempos = new() { new UTempo(0, 142.5) };
            project.timeSignatures = new() { new UTimeSignature(0, 3, 4) };
            project.tracks.Clear();
            project.parts.Clear();

            var vocalTrack = new UTrack(project) {
                TrackNo = 0,
                TrackName = "Lead Vocal",
                Singer = USinger.CreateMissing("Kasane Teto"),
                Volume = -3.0,
                Pan = 25.0,
                Mute = false,
                Solo = true,
            };
            var instTrack = new UTrack(project) {
                TrackNo = 1,
                TrackName = "Instrumental",
                Singer = USinger.CreateMissing(string.Empty),
                Volume = 0.0,
                Pan = 0.0,
            };
            project.tracks.Add(vocalTrack);
            project.tracks.Add(instTrack);

            var vp = new UVoicePart { name = "Chorus", position = 480, duration = 2400, trackNo = 0 };
            var n1 = project.CreateNote(64, 0, 480);
            n1.lyric = "no"; // YAML 1.1 boolean-like word must stay string "no"
            n1.tuning = -15;
            n1.pitch.snapFirst = false;
            n1.pitch.data.Clear();
            n1.pitch.data.Add(new PitchPoint(-35f, -20f, PitchPointShape.l));
            n1.pitch.data.Add(new PitchPoint(45f, 12.5f, PitchPointShape.sp));
            n1.vibrato = new UVibrato { length = 65f, period = 180f, depth = 40f, @in = 20f, @out = 15f };
            vp.notes.Add(n1);

            var pitdDesc = project.expressions[Ustx.PITD];
            var pitd = new UCurve(pitdDesc);
            pitd.xs.AddRange(new[] { 10, 20, 30 });
            pitd.ys.AddRange(new[] { -120, 0, 245 });
            vp.curves.Add(pitd);
            project.parts.Add(vp);

            var wp = new UWavePart {
                name = "Backing.wav",
                FilePath = @"H:\Fake\Backing.wav",
                relativePath = @"H:\Fake\Backing.wav",
                position = 0,
                fileDurationMs = 12345.5,
                trackNo = 1,
            };
            project.parts.Add(wp);

            string tempPath = Path.Combine(Path.GetTempPath(), $"oupp_test_{System.Guid.NewGuid():N}.loid");
            try {
                var opt = ProjectExport.Options.Single(o => o.Id == "loid");
                string saved = ProjectExport.Export(project, Path.GetDirectoryName(tempPath)!, Path.GetFileNameWithoutExtension(tempPath), opt);
                Assert.True(File.Exists(saved));
                string yamlText = File.ReadAllText(saved);
                Assert.True(yamlText.Contains("lyric: 'no'") || yamlText.Contains("lyric: \"no\""),
                    $"Expected quoted YAML 1.1 lyric 'no' for PyYAML compatibility, got:\n{yamlText}");

                var reloaded = Formats.ReadProject(new[] { saved });
                Assert.NotNull(reloaded);
                Assert.Equal("RoundTrip Loid", reloaded!.name);
                Assert.Equal(142.5, reloaded.tempos[0].bpm);
                Assert.Equal(3, reloaded.timeSignatures[0].beatPerBar);
                Assert.Equal(2, reloaded.tracks.Count);

                var rTrack = reloaded.tracks[0];
                Assert.Equal("Lead Vocal", rTrack.TrackName);
                Assert.Equal("Kasane Teto", rTrack.Singer.Name);
                Assert.Equal(-3.0, rTrack.Volume, precision: 1);
                Assert.Equal(25.0, rTrack.Pan, precision: 1);
                Assert.True(rTrack.Solo);

                var rvp = reloaded.parts.OfType<UVoicePart>().Single();
                Assert.Equal(480, rvp.position);
                var rn = rvp.notes.Single();
                Assert.Equal("no", rn.lyric);
                Assert.Equal(-15, rn.tuning);
                Assert.False(rn.pitch.snapFirst);
                Assert.Equal(2, rn.pitch.data.Count);
                Assert.Equal(-35f, rn.pitch.data[0].X);
                Assert.Equal(-20f, rn.pitch.data[0].Y);
                Assert.Equal(PitchPointShape.l, rn.pitch.data[0].shape);
                Assert.Equal(65f, rn.vibrato.length);
                Assert.Equal(40f, rn.vibrato.depth);

                var rPitd = rvp.curves.Single(c => c.abbr == Ustx.PITD);
                Assert.Equal(new[] { 10, 20, 30 }, rPitd.xs);
                Assert.Equal(new[] { -120, 0, 245 }, rPitd.ys);

                var rwp = reloaded.parts.OfType<UWavePart>().Single();
                Assert.Equal(1, rwp.trackNo);
                Assert.Equal("Backing.wav", rwp.name);
                Assert.Equal(@"H:\Fake\Backing.wav", rwp.FilePath);
                Assert.Equal(12345.5, rwp.fileDurationMs, precision: 1);
            } finally {
                if (File.Exists(tempPath)) File.Delete(tempPath);
            }
        }
    }
}

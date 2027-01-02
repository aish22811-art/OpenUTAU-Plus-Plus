using OpenUtau.Api;
using OpenUtau.Core.Ustx;

namespace OpenUtau.Core.SynthV {
    /// <summary>Keeps one entry per note: the SynthV engine performs its own G2P.</summary>
    [Phonemizer("SynthV 1 Phonemizer", "SYNTHV1")]
    public class SynthV1Phonemizer : Phonemizer {
        public override void SetSinger(USinger singer) { }

        public override Result Process(Note[] notes, Note? prev, Note? next, Note? prevNeighbour, Note? nextNeighbour, Note[] prevNeighbours) {
            return new Result {
                phonemes = new Phoneme[] { new Phoneme { phoneme = notes[0].lyric } },
            };
        }
    }

    [Phonemizer("SynthV 2 Phonemizer", "SYNTHV2")]
    public class SynthV2Phonemizer : Phonemizer {
        public override void SetSinger(USinger singer) { }

        public override Result Process(Note[] notes, Note? prev, Note? next, Note? prevNeighbour, Note? nextNeighbour, Note[] prevNeighbours) {
            return new Result {
                phonemes = new Phoneme[] { new Phoneme { phoneme = notes[0].lyric } },
            };
        }
    }

    [Phonemizer("SynthV Flat Phonemizer", "SVFLAT")]
    public class SynthVFlatPhonemizer : Phonemizer {
        public override void SetSinger(USinger singer) { }

        public override Result Process(Note[] notes, Note? prev, Note? next, Note? prevNeighbour, Note? nextNeighbour, Note[] prevNeighbours) {
            return new Result {
                phonemes = new Phoneme[] { new Phoneme { phoneme = notes[0].lyric } },
            };
        }
    }
}

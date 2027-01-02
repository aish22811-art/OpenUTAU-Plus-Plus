using System.Linq;
using OpenUtau.Core.Render;
using OpenUtau.Core.Ustx;
using OpenUtau.Core.VOCALOID345;
using Xunit;

namespace OpenUtau.Core {
    public class VOCALOID345G2pTest {
        [Fact]
        public void SingerTypeTagsAreUppercaseAndV345IsGone() {
            Assert.All(SingerTypeUtils.SingerTypeNames.Values, tag => Assert.Equal(tag.ToUpperInvariant(), tag));
            Assert.All(SingerTypeUtils.SingerTypeFromName.Keys, tag => Assert.Equal(tag.ToUpperInvariant(), tag));
            Assert.Equal("VOCALOID345", SingerTypeUtils.SingerTypeNames[USingerType.VOCALOID345]);
            Assert.Equal(USingerType.VOCALOID345, SingerTypeUtils.SingerTypeFromName["VOCALOID345"]);
        }

        [Fact]
        public void RendererIsNamedVOCALOID345() {
            Assert.Equal("VOCALOID345", Renderers.VOCALOID345);
            Assert.Equal(new[] { "VOCALOID345" }, Renderers.GetSupportedRenderers(USingerType.VOCALOID345));
            var renderer = Renderers.CreateRenderer(Renderers.VOCALOID345);
            Assert.IsType<VOCALOID345Renderer>(renderer);
            Assert.Equal("VOCALOID345", renderer!.ToString());
        }

        [Theory]
        [InlineData("あ", "a")]
        [InlineData("ka", "k a")]
        [InlineData("カ", "k a")]
        [InlineData("ん", "N\\")]
        public void JapaneseKanaAndRomaji(string lyric, string expected) {
            var phonemes = VOCALOID345G2p.Guess(lyric);
            Assert.NotNull(phonemes);
            Assert.Equal(expected, string.Join(" ", phonemes!));
        }

        [Fact]
        public void EnglishWordsConvertToVocaloidPhonemes() {
            var phonemes = VOCALOID345G2p.Guess("hello", language: VOCALOID345Language.English);
            Assert.NotNull(phonemes);
            Assert.Contains("h", phonemes!);
            Assert.Contains("l", phonemes!);
            // Plain English lyrics are auto-detected as English, not Spanish.
            Assert.Equal(phonemes, VOCALOID345G2p.Guess("hello"));
            Assert.Equal(phonemes, VOCALOID345G2p.Guess("en:hello"));
        }

        [Fact]
        public void KoreanHangulConvertsToVocaloidPhonemes() {
            var phonemes = VOCALOID345G2p.Guess("안녕");
            Assert.NotNull(phonemes);
            Assert.NotEmpty(phonemes!);
            Assert.Contains(phonemes!, p => p == "n" || p == "N" || p == "N\\");
        }

        [Fact]
        public void SpanishWordsConvertToVocaloidPhonemes() {
            var phonemes = VOCALOID345G2p.Guess("hola", language: VOCALOID345Language.Spanish);
            Assert.NotNull(phonemes);
            Assert.Contains("o", phonemes!);
            Assert.Equal(phonemes, VOCALOID345G2p.Guess("es:hola"));
        }

        [Theory]
        [InlineData("你好", "n i h a U")]
        [InlineData("zhong", "dZ o N")]
        [InlineData("ni", "n i")]
        public void ChineseHanziAndPinyinConvertToVocaloidPhonemes(string lyric, string expected) {
            var phonemes = VOCALOID345G2p.Guess(lyric, language: VOCALOID345Language.Chinese);
            Assert.NotNull(phonemes);
            Assert.Equal(expected, string.Join(" ", phonemes!));
            Assert.Equal(phonemes, VOCALOID345G2p.Guess("zh:" + lyric));
        }

        [Fact]
        public void SymbolsAreResolvedAgainstTheBank() {
            var phonemes = VOCALOID345G2p.Guess("en:father", symbolExists: s => s == "A");
            Assert.NotNull(phonemes);
            Assert.Contains("A", phonemes!);
            Assert.DoesNotContain("a", phonemes!);
        }

        [Fact]
        public void ReadingUsesExplicitHint() {
            Assert.Equal("h a I", PhonemeHints.Of("hi[h a I]"));
        }
    }
}

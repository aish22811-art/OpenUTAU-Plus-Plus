using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using OpenUtau.Core.Vocaloid3;
using Xunit;

namespace OpenUtau.Core {
    public class VOCALOID345BankDiag {
        readonly ITestOutputHelper output;
        public VOCALOID345BankDiag(ITestOutputHelper output) => this.output = output;

        [Fact]
        public void DumpDdiSymbols() {
            string root = @"H:\Vocal Synthesizer Softwares\VOCALOID\VOICEBANK DATABASE";
            foreach (var ddi in Directory.GetFiles(root, "*.ddi", SearchOption.AllDirectories).OrderBy(p => p)) {
                try {
                    var units = DdiDatabase.Read(ddi);
                    var symbols = units.SelectMany(u => new[] { u.From, u.To })
                        .Where(s => s.Length > 0)
                        .Distinct().OrderBy(s => s).ToArray();
                    output.WriteLine($"{Path.GetFileName(ddi)}: {units.Count} units, {symbols.Length} symbols");
                    output.WriteLine("  " + string.Join(" ", symbols));
                } catch (Exception e) {
                    output.WriteLine($"{Path.GetFileName(ddi)}: ERROR {e.Message}");
                }
            }
            Assert.True(true);
        }
    }
}

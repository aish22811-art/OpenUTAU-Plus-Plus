// OpenUtau.CeVIO.Host: line-delimited JSON over stdin/stdout (same idea as OpenUtau.Vocaloid.Host).
//   {"cmd":"init","installDir":"H:\\...\\CeVIO"}
//   {"cmd":"list"}
//   {"cmd":"render","voice":"CSNV-JPF-THR1","lengthMs":2600,"out":"C:\\tmp\\x.wav",
//    "notes":[{"posMs":100,"durMs":500,"tone":60,"lyric":"あ"}],
//    "pitchMidi":[60.0,60.1,null,...]}      // optional, MIDI note numbers per 5 ms frame from t=0; null = engine default
//   {"cmd":"quit"}
// Every reply is one JSON line: {"ok":true,...} or {"ok":false,"error":"..."}.
//
// Smoke test without OpenUTAU (also verifies the pitch-control path by measuring F0 of the rendered audio):
//   OpenUtau.CeVIO.Host.exe --selftest "<CeVIO AI install folder>" [voiceId] [outFolder]
using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Web.Script.Serialization;
using OpenUtau.CeVIO.Host;

static class Program {
    static readonly JavaScriptSerializer Json = new JavaScriptSerializer { MaxJsonLength = int.MaxValue, RecursionLimit = 64 };

    static int Main(string[] args) {
        if (args.Length >= 2 && args[0] == "--selftest") return SelfTest.Run(args);

        var protocolOut = new StreamWriter(Console.OpenStandardOutput(), new UTF8Encoding(false)) { AutoFlush = true };
        Console.SetOut(Console.Error);   // the engine may print; keep stdout clean for the protocol
        var protocolIn = new StreamReader(Console.OpenStandardInput(), new UTF8Encoding(false));
        var engine = new CevioEngine();

        string line;
        while ((line = protocolIn.ReadLine()) != null) {
            if (string.IsNullOrWhiteSpace(line)) continue;
            Dictionary<string, object> reply;
            try {
                var req = Json.Deserialize<Dictionary<string, object>>(line);
                string cmd = (string)req["cmd"];
                if (cmd == "quit") { protocolOut.WriteLine(Json.Serialize(new Dictionary<string, object> { { "ok", true } })); break; }
                switch (cmd) {
                    case "init":
                        engine.Initialize((string)req["installDir"]);
                        reply = Ok("sampleRate", engine.SampleRate);
                        break;
                    case "list":
                        Ready(engine);
                        reply = Ok("voices", engine.ListVoices().Select(v => new Dictionary<string, object> {
                            { "id", v.Id }, { "name", v.Name }, { "language", v.Language }, { "tsnvoice", v.TsnVoice } }).ToList());
                        break;
                    case "render":
                        Ready(engine);
                        reply = Render(engine, req);
                        break;
                    default: throw new Exception("unknown command '" + cmd + "'");
                }
            } catch (Exception e) {
                Console.Error.WriteLine(e);
                reply = new Dictionary<string, object> { { "ok", false }, { "error", (e.InnerException ?? e).Message } };
            }
            protocolOut.WriteLine(Json.Serialize(reply));
        }
        return 0;
    }

    static void Ready(CevioEngine e) { if (!e.Ready) throw new Exception("engine not initialized; send 'init' first"); }
    static Dictionary<string, object> Ok(string k, object v) { return new Dictionary<string, object> { { "ok", true }, { k, v } }; }

    static double D(object o) { return o == null ? double.NaN : Convert.ToDouble(o, CultureInfo.InvariantCulture); }
    static IEnumerable<object> L(object o) { return o == null ? new object[0] : ((IEnumerable)o).Cast<object>(); }

    static Dictionary<string, object> Render(CevioEngine engine, Dictionary<string, object> req) {
        var notes = new List<RenderNote>();
        foreach (Dictionary<string, object> n in L(req["notes"]).Cast<Dictionary<string, object>>()) {
            notes.Add(new RenderNote {
                PosMs = D(n["posMs"]), DurMs = D(n["durMs"]), Tone = (int)Math.Round(D(n["tone"])),
                Lyric = n.ContainsKey("lyric") ? (string)n["lyric"] : "",
                Syllabic = n.ContainsKey("syl") && n["syl"] != null ? (string)n["syl"] : "single",
            });
        }
        double[] pitch = req.ContainsKey("pitchMidi") && req["pitchMidi"] != null ? L(req["pitchMidi"]).Select(D).ToArray() : null;
        double lengthMs = req.ContainsKey("lengthMs") ? D(req["lengthMs"]) : 0;
        string outPath = Path.GetFullPath((string)req["out"]);
        string info;
        var pcm = engine.RenderPcm((string)req["voice"], notes, lengthMs, pitch, out info);
        Wav.Write(outPath, pcm, engine.SampleRate);
        return new Dictionary<string, object> {
            { "ok", true }, { "path", outPath }, { "sampleRate", engine.SampleRate },
            { "wavMs", pcm.Length * 1000.0 / engine.SampleRate }, { "info", info } };
    }
}

static class Wav {
    public static void Write(string path, short[] pcm, int sr) {
        Directory.CreateDirectory(Path.GetDirectoryName(path));
        using (var fs = File.Create(path)) using (var w = new BinaryWriter(fs)) {
            int bytes = pcm.Length * 2;
            w.Write(Encoding.ASCII.GetBytes("RIFF")); w.Write(36 + bytes); w.Write(Encoding.ASCII.GetBytes("WAVE"));
            w.Write(Encoding.ASCII.GetBytes("fmt ")); w.Write(16); w.Write((short)1); w.Write((short)1);
            w.Write(sr); w.Write(sr * 2); w.Write((short)2); w.Write((short)16);
            w.Write(Encoding.ASCII.GetBytes("data")); w.Write(bytes);
            foreach (var v in pcm) w.Write(v);
        }
    }
}

static class SelfTest {
    static void Say(string s) { Console.Error.WriteLine(s); }

    // Autocorrelation F0 estimate around time t (seconds); 0 = no clear pitch.
    static double F0(short[] x, int sr, double t) {
        int n = (int)(0.04 * sr), minLag = sr / 1000, maxLag = sr / 80;
        int start = (int)(t * sr) - n / 2;
        if (start < 0 || start + n + maxLag >= x.Length) return 0;
        double mean = 0; for (int i = 0; i < n + maxLag; i++) mean += x[start + i]; mean /= n + maxLag;
        double e0 = 0; for (int i = 0; i < n; i++) { double v = x[start + i] - mean; e0 += v * v; }
        if (e0 < 1e5) return 0;
        var nac = new double[maxLag + 1]; double best = 0;
        for (int lag = minLag; lag <= maxLag; lag++) {
            double s = 0, e1 = 0;
            for (int i = 0; i < n; i++) { double a = x[start + i] - mean, b = x[start + i + lag] - mean; s += a * b; e1 += b * b; }
            nac[lag] = s / Math.Sqrt(e0 * e1 + 1e-9);
            best = Math.Max(best, nac[lag]);
        }
        if (best < 0.5) return 0;
        for (int lag = minLag + 1; lag < maxLag; lag++)   // first strong local peak (avoids octave-down picks)
            if (nac[lag] >= 0.9 * best && nac[lag] >= nac[lag - 1] && nac[lag] >= nac[lag + 1]) return (double)sr / lag;
        return 0;
    }

    static double Hz(double midi) { return 440.0 * Math.Pow(2, (midi - 69) / 12.0); }

    static double[] Curve(double totalMs, Func<double, double> f) {
        var c = new double[(int)(totalMs / CevioEngine.FrameMs) + 1];
        for (int i = 0; i < c.Length; i++) c[i] = f(i * CevioEngine.FrameMs);
        return c;
    }

    static int Failures;
    static void Check(string name, short[] pcm, int sr, double tSec, double expectHz) {
        double hz = F0(pcm, sr, tSec);
        bool ok = hz > 0 && Math.Abs(12 * Math.Log(hz / expectHz, 2)) < 0.8;   // within ~80 cents
        if (!ok) Failures++;
        Say($"    {name} @ {tSec:0.00}s: expected {expectHz:0.0} Hz, measured {hz:0.0} Hz  {(ok ? "OK" : "MISMATCH")}");
    }

    public static int Run(string[] args) {
        Console.OutputEncoding = Encoding.UTF8;
        try {
            string dir = Path.GetFullPath(args[1]);
            string outDir = Path.GetFullPath(args.Length >= 4 ? args[3] : ".");   // before Initialize(): it changes the working directory
            Directory.CreateDirectory(outDir);
            var e = new CevioEngine();
            e.Initialize(dir);
            Say($"engine ready, sample rate {e.SampleRate}");
            var voices = e.ListVoices();
            foreach (var v in voices) Say($"  voice {v.Id}  '{v.Name}'  {v.Language}");
            string voice = args.Length >= 3 ? args[2] : voices.First(v => v.Language == "ja_JP").Id;
            Say("using " + voice);
            int sr = e.SampleRate;

            var notes = new List<RenderNote> {
                new RenderNote { PosMs = 100, DurMs = 500, Tone = 60, Lyric = "あ" }, new RenderNote { PosMs = 600, DurMs = 500, Tone = 62, Lyric = "い" },
                new RenderNote { PosMs = 1100, DurMs = 500, Tone = 64, Lyric = "う" }, new RenderNote { PosMs = 1600, DurMs = 800, Tone = 65, Lyric = "え" } };
            string info; short[] pcm;

            Say("== A) plain (no pitch curve): expect C4 D4 E4 F4 ==");
            pcm = e.RenderPcm(voice, notes, 2600, null, out info);
            Wav.Write(Path.Combine(outDir, "selftest-A-plain.wav"), pcm, sr);
            Say($"    {pcm.Length * 1000.0 / sr:0} ms, {info}");
            Check("C4", pcm, sr, 0.35, Hz(60)); Check("D4", pcm, sr, 0.85, Hz(62)); Check("E4", pcm, sr, 1.35, Hz(64)); Check("F4", pcm, sr, 2.0, Hz(65));

            Say("== B) pitch curve = notes + 12 semitones: expect every pitch one octave higher ==");
            var up = Curve(2600, t => { foreach (var n in notes) if (t >= n.PosMs && t < n.PosMs + n.DurMs) return n.Tone + 12; return double.NaN; });
            pcm = e.RenderPcm(voice, notes, 2600, up, out info);
            Wav.Write(Path.Combine(outDir, "selftest-B-octave.wav"), pcm, sr);
            Say($"    {pcm.Length * 1000.0 / sr:0} ms, {info}");
            Check("C5", pcm, sr, 0.35, Hz(72)); Check("D5", pcm, sr, 0.85, Hz(74)); Check("E5", pcm, sr, 1.35, Hz(76)); Check("F5", pcm, sr, 2.0, Hz(77));

            Say("== C) one long note with a glide C4 -> C5 over 1.9 s ==");
            var one = new List<RenderNote> { new RenderNote { PosMs = 100, DurMs = 1900, Tone = 60, Lyric = "あ" } };
            var glide = Curve(2200, t => t >= 100 && t < 2000 ? 60 + 12 * (t - 100) / 1900.0 : double.NaN);
            pcm = e.RenderPcm(voice, one, 2200, glide, out info);
            Wav.Write(Path.Combine(outDir, "selftest-C-glide.wav"), pcm, sr);
            Say($"    {pcm.Length * 1000.0 / sr:0} ms, {info}");
            Check("glide", pcm, sr, 0.4, Hz(60 + 12 * 300 / 1900.0)); Check("glide", pcm, sr, 1.0, Hz(60 + 12 * 900 / 1900.0)); Check("glide", pcm, sr, 1.7, Hz(60 + 12 * 1600 / 1900.0));

            Say("== D) 7 s phrase: one note across what would be many 4/4 barlines (checks the single-big-measure approach) ==");
            var longNote = new List<RenderNote> { new RenderNote { PosMs = 0, DurMs = 3500, Tone = 62, Lyric = "あ" }, new RenderNote { PosMs = 4000, DurMs = 2500, Tone = 67, Lyric = "い" } };
            pcm = e.RenderPcm(voice, longNote, 7000, null, out info);
            Wav.Write(Path.Combine(outDir, "selftest-D-long.wav"), pcm, sr);
            Say($"    {pcm.Length * 1000.0 / sr:0} ms (asked 7000), {info}");
            Check("D4", pcm, sr, 1.5, Hz(62)); Check("D4", pcm, sr, 3.0, Hz(62)); Check("G4", pcm, sr, 5.0, Hz(67));

            Say(Failures == 0 ? "ALL CHECKS PASSED" : $"{Failures} CHECK(S) FAILED (see MISMATCH lines; listen to the WAVs in {outDir})");
            return Failures == 0 ? 0 : 2;
        } catch (Exception ex) { Say(ex.ToString()); return 3; }
    }
}

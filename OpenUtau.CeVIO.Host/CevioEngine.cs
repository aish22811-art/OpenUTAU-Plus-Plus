// Reflection wrapper around CeVIO AI's song engine (CeVIO.Song.dll, tssinger2.TSSingerCLI).
// Everything here was established with CeVIO.Song.Probe on a real install:
//   * TSVoicesCLI.Load wants the full path of the voice's .tsnvoice file
//   * SetLanguages("ja_JP", "<install>\Configuration\Dictionary\Song") works
//   * Note.Duration unit = 960 per quarter note; the engine pads the score to the end of its last measure
//   * Audio callback: (IntPtr, int n) = n samples as DOUBLES in int16 range, 240 per 5 ms frame, 48 kHz mono
//   * GenerateParameter(IpInt9) arrays: #2 timing(25), #3 c0, #4 logF0 (ln Hz, 5 ms frames, -1e10 = unvoiced), ...
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using System.Threading;
using System.Xml.Linq;

namespace OpenUtau.CeVIO.Host {
    public sealed class VoiceInfo { public string Id, Name, Language, TsnVoice; }

    public sealed class RenderNote {
        public double PosMs, DurMs;
        public int Tone;               // MIDI note number, 60 = C4
        public string Lyric = "";
        public string Syllabic = "single"; // single | begin | middle | end
    }

    static class Native {
        [StructLayout(LayoutKind.Sequential)]
        struct MBI { public IntPtr BaseAddress, AllocationBase; public uint AllocationProtect; public IntPtr RegionSize; public uint State, Protect, Type; }
        [DllImport("kernel32.dll")] static extern UIntPtr VirtualQuery(IntPtr addr, out MBI mbi, UIntPtr len);
        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] public static extern bool SetDllDirectory(string path);

        // Copies up to `want` bytes, never beyond the readable region that contains p.
        public static byte[] SafeRead(IntPtr p, long want) {
            long avail = want; MBI m;
            if (VirtualQuery(p, out m, (UIntPtr)Marshal.SizeOf(typeof(MBI))) != UIntPtr.Zero) {
                bool readable = m.State == 0x1000 && (m.Protect & 0x101) == 0;
                long end = m.BaseAddress.ToInt64() + m.RegionSize.ToInt64();
                avail = readable ? Math.Min(want, end - p.ToInt64()) : 0;
            }
            var b = new byte[Math.Max(0, avail)];
            if (b.Length > 0) Marshal.Copy(p, b, 0, b.Length);
            return b;
        }
    }

    sealed class AudioSink {
        readonly List<byte[]> chunks = new List<byte[]>();
        public readonly ManualResetEvent Done = new ManualResetEvent(false);
        public void OnAudio(IntPtr p, int n) {
            if (p == IntPtr.Zero || n <= 0) return;
            var b = Native.SafeRead(p, (long)n * 8);
            lock (chunks) chunks.Add(b);
        }
        public void OnEnd() { Done.Set(); }
        public double[] Samples() {
            byte[] all;
            lock (chunks) all = chunks.SelectMany(x => x.Take(x.Length / 8 * 8)).ToArray();
            var d = new double[all.Length / 8];
            Buffer.BlockCopy(all, 0, d, 0, d.Length * 8);
            return d;
        }
    }

    sealed class ParamSink {
        public readonly List<double[]> Arrays = new List<double[]>();
        public readonly ManualResetEvent Done = new ManualResetEvent(false);
        void P(IntPtr p, int n) {
            var bytes = (p == IntPtr.Zero || n <= 0) ? new byte[0] : Native.SafeRead(p, (long)n * 8);
            var d = new double[bytes.Length / 8];
            Buffer.BlockCopy(bytes, 0, d, 0, d.Length * 8);
            Arrays.Add(d);
        }
        public void OnParams(IntPtr p0, int n0, IntPtr p1, int n1, IntPtr p2, int n2, IntPtr p3, int n3, IntPtr p4, int n4,
                             IntPtr p5, int n5, IntPtr p6, int n6, IntPtr p7, int n7, IntPtr p8, int n8) {
            P(p0, n0); P(p1, n1); P(p2, n2); P(p3, n3); P(p4, n4); P(p5, n5); P(p6, n6); P(p7, n7); P(p8, n8);
            Done.Set();
        }
    }

    public sealed class CevioEngine {
        public const double TicksPerMs = 1.92;      // 120 BPM, 960 ticks per quarter note
        public const double FrameMs = 5.0;          // engine parameter frame = 240 samples at 48 kHz

        public bool Ready { get; private set; }
        public string InstallDir { get; private set; }
        public int SampleRate { get; private set; }
        string dictSong;
        Assembly asm;
        Type tSinger, tVoices, tNote, tPitch, tBeat, tRest, tMode, tSyl, tStep;
        object singer;
        object loadedVoices;   // must stay referenced while the voice is in use
        string loadedVoiceId;

        public void Initialize(string installDir) {
            InstallDir = Path.GetFullPath(installDir);
            string dll = Path.Combine(InstallDir, "CeVIO.Song.dll");
            if (!File.Exists(dll)) throw new Exception("CeVIO.Song.dll not found in " + InstallDir);
            dictSong = Path.Combine(InstallDir, "Configuration", "Dictionary", "Song");
            Native.SetDllDirectory(InstallDir);
            Environment.SetEnvironmentVariable("PATH", InstallDir + ";" + Environment.GetEnvironmentVariable("PATH"));
            Directory.SetCurrentDirectory(InstallDir);   // NOTE: relative paths passed later resolve against the install folder
            AppDomain.CurrentDomain.AssemblyResolve += (s, e) => {
                string p = Path.Combine(InstallDir, new AssemblyName(e.Name).Name + ".dll");
                return File.Exists(p) ? Assembly.LoadFrom(p) : null;
            };
            asm = Assembly.LoadFrom(dll);
            Func<string, Type> T = n => FindType(n);
            tSinger = T("TSSingerCLI"); tVoices = T("TSVoicesCLI"); tNote = T("Note"); tPitch = T("Pitch");
            tBeat = T("Beat"); tRest = T("Rest"); tMode = T("Mode"); tSyl = T("Note+Syllabics"); tStep = T("Pitch+Steps");
            singer = Activator.CreateInstance(tSinger);
            // Do NOT call GetSamplingFrequency here: before a voice is loaded it throws a native SEHException.
            // The probe established 48 kHz mono output.
            SampleRate = 48000;
            Ready = true;
        }

        Type FindType(string n) {
            var t = asm.GetType("tssinger2." + n);
            if (t == null) throw new Exception("type not found: " + n);
            return t;
        }

        public List<VoiceInfo> ListVoices() {
            var res = new List<VoiceInfo>();
            string vs = Path.Combine(InstallDir, "Configuration", "VocalSource", "Song");
            if (!Directory.Exists(vs)) return res;
            foreach (var d in Directory.GetDirectories(vs)) {
                try {
                    string cfg = Path.Combine(d, "setting.cfg");
                    if (!File.Exists(cfg)) continue;
                    var root = XDocument.Load(cfg).Root;
                    string comp = root.Descendants("Component").Select(c => (string)c.Attribute("Id")).FirstOrDefault(x => x != null && x.EndsWith(".tsnvoice", StringComparison.OrdinalIgnoreCase))
                                  ?? Directory.GetFiles(d, "*.tsnvoice").Select(Path.GetFileName).FirstOrDefault();
                    if (comp == null) continue;
                    string tsn = Path.Combine(d, comp);
                    if (!File.Exists(tsn)) continue;
                    var m = Regex.Match(comp, "_([a-z]{2}_[A-Z]{2})_");
                    res.Add(new VoiceInfo {
                        Id = (string)root.Attribute("Id") ?? Path.GetFileName(d).Replace(" (x64)", ""),
                        Name = (string)root.Attribute("Name") ?? Path.GetFileName(d),
                        Language = m.Success ? m.Groups[1].Value : "ja_JP",
                        TsnVoice = tsn,
                    });
                } catch (Exception e) { Console.Error.WriteLine("voice scan " + d + ": " + e.Message); }
            }
            return res;
        }

        public void LoadVoice(string voiceId) {
            if (loadedVoiceId == voiceId) return;
            var v = ListVoices().FirstOrDefault(x => string.Equals(x.Id, voiceId, StringComparison.OrdinalIgnoreCase));
            if (v == null) throw new Exception("voice '" + voiceId + "' not found");
            object voices = Activator.CreateInstance(tVoices);
            Check("TSVoicesCLI.Load(" + v.TsnVoice + ")", Call(voices, "Load", v.TsnVoice));
            Check("SetVoices", Call(singer, "SetVoices", voices));
            Check("SetLanguages(" + v.Language + ")", Call(singer, "SetLanguages", v.Language, dictSong));
            loadedVoices = voices; loadedVoiceId = voiceId;
        }

        // Renders one phrase. pitchMidi (optional): absolute pitch in MIDI note numbers (fractional ok) per 5 ms frame from t=0;
        // NaN = leave the engine's own pitch for that frame. Returns mono 16-bit samples at SampleRate.
        public short[] RenderPcm(string voiceId, List<RenderNote> notes, double lengthMs, double[] pitchMidi, out string info) {
            LoadVoice(voiceId);
            notes = notes.Where(n => n.DurMs > 0.5).OrderBy(n => n.PosMs).ToList();
            if (notes.Count == 0) throw new Exception("no notes");

            // plan in ticks; keep notes strictly ordered and non-overlapping
            var plan = new List<long[]>(); long cursor = 0;
            foreach (var n in notes) {
                long s = Math.Max(cursor, Ticks(n.PosMs));
                long e = Math.Max(s + 1, Ticks(n.PosMs + n.DurMs));
                plan.Add(new[] { s, e }); cursor = e;
            }
            long total = Math.Max(cursor, Ticks(lengthMs));
            // One single measure for the whole phrase: avoids ties across barlines. The engine pads to the end of the measure.
            uint beats = (uint)Math.Max(1, (total + 959) / 960);

            Check("ClearScore", Call(singer, "ClearScore"));
            Check("AddKeyMark", Call(singer, "AddKeyMark", EnumVal(tMode, "MAJOR"), 0));
            Check("AddTempoMark", Call(singer, "AddTempoMark", 120.0));
            Check("AddBeatMark(" + beats + "/4)", Call(singer, "AddBeatMark", Activator.CreateInstance(tBeat, beats, 4u)));
            cursor = 0;
            for (int i = 0; i < notes.Count; i++) {
                long s = plan[i][0], e = plan[i][1];
                if (s > cursor) {
                    var rest = Activator.CreateInstance(tRest); SetP(rest, "Duration", (uint)(s - cursor));
                    Check("AddRest", Call(singer, "AddRest", rest));
                }
                int tone = Math.Max(12, Math.Min(127, notes[i].Tone));
                var pitch = Activator.CreateInstance(tPitch, (uint)(tone / 12 - 1), Enum.ToObject(tStep, tone % 12));
                var note = Activator.CreateInstance(tNote);
                SetP(note, "Lyric", string.IsNullOrEmpty(notes[i].Lyric) ? "あ" : notes[i].Lyric);
                SetP(note, "Duration", (uint)(e - s));
                SetP(note, "Pitch", pitch);
                SetP(note, "Syllabic", EnumVal(tSyl, (notes[i].Syllabic ?? "single").ToUpperInvariant()));
                Check("AddNote(" + notes[i].Lyric + ")", Call(singer, "AddNote", note));
                cursor = e;
            }

            double endSec = total / (TicksPerMs * 1000.0) + 1.0;
            double[] audio;
            bool pitched = pitchMidi != null && pitchMidi.Length > 0;
            if (!pitched) {
                audio = Synth4(endSec);
                info = "plain";
            } else {
                var A = GenerateParameters();
                if (A.Count < 9) throw new Exception("GenerateParameter returned " + A.Count + " arrays");
                var timing = A[2]; var c0 = A[3]; var f0 = (double[])A[4].Clone(); var vA = A[5]; var vF = A[6]; var husky = A[8];
                var alpha = Enumerable.Repeat(0.55, c0.Length).ToArray();   // 0.55 = the voice's default Alpha
                int replaced = 0;
                for (int i = 0; i < f0.Length && i < pitchMidi.Length; i++) {
                    if (double.IsNaN(pitchMidi[i]) || f0[i] < -1e9) continue;   // keep the engine's unvoiced frames
                    f0[i] = Math.Log(440.0 * Math.Pow(2.0, (pitchMidi[i] - 69.0) / 12.0));
                    replaced++;
                }
                audio = Synth12(endSec, timing, c0, f0, vA, vF, alpha, husky);
                info = "pitched: " + replaced + " of " + f0.Length + " frames replaced";
            }

            int count = audio.Length;
            if (lengthMs > 0) count = Math.Min(count, (int)Math.Round(lengthMs * SampleRate / 1000.0));
            var pcm = new short[count];
            for (int i = 0; i < count; i++) pcm[i] = (short)Math.Max(-32768, Math.Min(32767, Math.Round(audio[i])));
            return pcm;
        }

        double[] Synth4(double endSec) {
            var sink = new AudioSink();
            var m = tSinger.GetMethods().First(x => x.Name == "Synthesize" && x.GetParameters().Length == 4);
            Check("Synthesize", m.Invoke(singer, new object[] { 0.0, endSec, AudioCb(sink), EndCb(sink) }));
            if (!sink.Done.WaitOne(TimeSpan.FromSeconds(180))) throw new Exception("Synthesize timed out");
            return sink.Samples();
        }

        double[] Synth12(double endSec, double[] timing, double[] c0, double[] logF0, double[] vibAmp, double[] vibFrq, double[] alpha, double[] husky) {
            var sink = new AudioSink();
            var m = tSinger.GetMethods().First(x => x.Name == "Synthesize" && x.GetParameters().Length == 12);
            Check("Synthesize(params)", m.Invoke(singer, new object[] { 0.0, endSec, AudioCb(sink), EndCb(sink), timing, c0, logF0, vibAmp, vibFrq, alpha, husky, false }));
            if (!sink.Done.WaitOne(TimeSpan.FromSeconds(180))) throw new Exception("Synthesize(params) timed out");
            return sink.Samples();
        }

        List<double[]> GenerateParameters() {
            var sink = new ParamSink();
            var m = tSinger.GetMethods().First(x => x.Name == "GenerateParameter" && x.GetParameters().Length == 1 && x.GetParameters()[0].ParameterType.Name.EndsWith("IpInt9"));
            var cb = Delegate.CreateDelegate(m.GetParameters()[0].ParameterType, sink, "OnParams");
            Check("GenerateParameter", m.Invoke(singer, new object[] { cb }));
            if (!sink.Done.WaitOne(TimeSpan.FromSeconds(120))) throw new Exception("GenerateParameter timed out");
            return sink.Arrays;
        }

        Delegate AudioCb(AudioSink s) { return Delegate.CreateDelegate(asm.GetType("tssinger2.TSSingerCLI+CallbackDelegateIpInt"), s, "OnAudio"); }
        Delegate EndCb(AudioSink s) { return Delegate.CreateDelegate(asm.GetType("tssinger2.TSSingerCLI+CallbackDelegate"), s, "OnEnd"); }

        public static long Ticks(double ms) { return (long)Math.Round(ms * TicksPerMs); }

        static void Check(string what, object r) {
            if (!(r is bool) || !(bool)r) throw new Exception(what + " returned false");
        }
        static object Call(object o, string name, params object[] args) {
            var m = o.GetType().GetMethods().First(x => x.Name == name && x.GetParameters().Length == args.Length);
            try { return m.Invoke(o, args); } catch (TargetInvocationException e) { throw e.InnerException ?? e; }
        }
        static void SetP(object o, string prop, object val) {
            var p = o.GetType().GetProperty(prop);
            if (p == null || !p.CanWrite) throw new Exception("cannot set " + o.GetType().Name + "." + prop);
            p.SetValue(o, val);
        }
        static object EnumVal(Type t, string name) {
            foreach (var en in Enum.GetNames(t)) if (string.Equals(en, name, StringComparison.OrdinalIgnoreCase)) return Enum.Parse(t, en);
            return Enum.GetValues(t).GetValue(0);
        }
    }
}

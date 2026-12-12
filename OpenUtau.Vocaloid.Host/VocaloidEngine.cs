// Reflection-only driver for the installed VOCALOID6/7 engine (STN voicebanks: VOCALOID3/4/5).
// Derived from the working VocaloidRender probe. No Yamaha code is copied or referenced at build time.
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Diagnostics;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Runtime.Loader;
using System.Text.Json.Nodes;

namespace OpenUtau.Vocaloid.Host;

sealed class VocaloidEngine {
    const BindingFlags All = BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.Static;

    // The probe measured 3840 ticks == 2.0 s, i.e. 480 ticks per quarter at 120 BPM = 960 ticks per second.
    public const double TicksPerSecond = 960.0;
    // Known-good start tick for a part (the probe tried this first).
    const long PartStartTick = 1920;

    [DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern bool SetDllDirectory(string path);

    Assembly asm = null!;
    string dir = "";
    string appId = "OpenUtauBridge";
    object dbMgr = null!, dseMgr = null!, seqMgr = null!;
    Type seqMgrType = null!;

    public string EngineVersion { get; private set; } = "";
    public string ExplibDir { get; private set; } = "";
    public bool Ready { get; private set; }

    // ---------- reflection helpers ----------
    Type T(string name) => asm.GetType(name) ?? throw new Exception($"type not found: {name}");

    static bool Has(Type type, string method, int argc) =>
        type.GetMethods(All).Any(x => x.Name == method && x.GetParameters().Length == argc);

    static object? Call(object? target, Type type, string method, params object?[] args) {
        var m = type.GetMethods(All).FirstOrDefault(x => x.Name == method && x.GetParameters().Length == args.Length)
            ?? throw new Exception($"method not found: {type.Name}.{method}/{args.Length}");
        var ps = m.GetParameters();
        for (int i = 0; i < ps.Length; i++)
            if (ps[i].ParameterType.IsByRef && args[i] == null)
                args[i] = Activator.CreateInstance(ps[i].ParameterType.GetElementType()!);
        object? inst = m.IsStatic ? null : (target ?? Activator.CreateInstance(type));
        try { return m.Invoke(inst, args); }
        catch (TargetInvocationException e) when (e.InnerException != null) { throw new Exception($"{type.Name}.{method}: {e.InnerException.GetType().Name}: {e.InnerException.Message}", e.InnerException); }
    }

    static object? Prop(object? o, string name) {
        if (o == null) return null;
        try { return o.GetType().GetProperty(name, All)?.GetValue(o); } catch { return null; }
    }

    object Enum_(string type, string value) => Enum.Parse(T(type), value);
    object Tick(long v) => Activator.CreateInstance(T("Yamaha.VOCALOID.VSM.VSMRelTick"), v)!;

    // Like Activator.CreateInstance, but on failure reports the DLL and the constructors that really exist.
    object Create(string typeName, params object[] args) {
        var type = T(typeName);
        try { return Activator.CreateInstance(type, args)!; }
        catch (MissingMethodException) {
            var ctors = string.Join(" | ", type.GetConstructors(All)
                .Select(c => "(" + string.Join(", ", c.GetParameters().Select(p => p.ParameterType.Name + " " + p.Name)) + ")"));
            throw new Exception($"No matching ctor on {typeName} in {type.Assembly.Location} v{type.Assembly.GetName().Version}. " +
                $"Tried ({string.Join(", ", args.Select(a => a.GetType().Name))}). Available: {ctors}");
        }
    }

    // ---------- start-up ----------
    public void Initialize(string installDir, string app, string? explibOverride) {
        // V6 only: if the folder we were given has no V6 plugin, use the V6 install instead.
        if (!File.Exists(Path.Combine(installDir, "VOCALOID6Plugin.dll"))) {
            const string v6 = @"C:\Program Files\VOCALOID6\Editor";
            if (File.Exists(Path.Combine(v6, "VOCALOID6Plugin.dll"))) installDir = v6;
        }
        dir = Path.GetFullPath(installDir);
        appId = app;
        if (!Directory.Exists(dir)) throw new DirectoryNotFoundException($"VOCALOID install folder not found: {dir}");

        SetDllDirectory(dir);
        Directory.SetCurrentDirectory(dir);
        AssemblyLoadContext.Default.Resolving += (ctx, name) => {
            string p = Path.Combine(dir, name.Name + ".dll");
            return File.Exists(p) ? ctx.LoadFromAssemblyPath(p) : null;
        };

        string pluginDll = File.Exists(Path.Combine(dir, "VOCALOID6Plugin.dll")) ? "VOCALOID6Plugin.dll" : "VOCALOID7Plugin.dll";
        asm = AssemblyLoadContext.Default.LoadFromAssemblyPath(Path.Combine(dir, pluginDll));
        EngineVersion = $"{asm.GetName().Name} {asm.GetName().Version}";
        Console.Error.WriteLine($"[diag] engine dir={dir} plugin={pluginDll} version={EngineVersion}");

        ExplibDir = explibOverride is { Length: > 0 } ? explibOverride : (FindExplib() ?? throw new Exception("Could not find the VOCALOID expression library (Explib). Set it in OpenUtau++ preferences."));

        var dbArgs = new object?[] { appId, ExplibDir, null };
        dbMgr = Call(null, T("Yamaha.VOCALOID.VDM.DatabaseManagerIF"), "CreateDatabaseManager", dbArgs)
            ?? throw new Exception($"CreateDatabaseManager failed: {dbArgs[2]}");
        dseMgr = Call(null, T("Yamaha.VOCALOID.DSE.DSEManagerIF"), "CreateManager", dbMgr)
            ?? throw new Exception("DSEManagerIF.CreateManager returned null");
        seqMgr = Call(null, T("Yamaha.VOCALOID.VSM.WVSMModuleIF"), "CreateManager", appId, "1.0.0")
            ?? throw new Exception("WVSMModuleIF.CreateManager returned null");
        seqMgrType = seqMgr.GetType();
        // The engine throws if .NET finalizes these before they are closed properly; process exit cleans up.
        foreach (var o in new[] { dbMgr, dseMgr, seqMgr }) GC.SuppressFinalize(o);
        Call(seqMgr, seqMgrType, "SetDatabaseManager", dbMgr);
        Call(seqMgr, seqMgrType, "SetDSEManager", dseMgr);
        Ready = true;
    }

    string? FindExplib() {
        var roots = new List<string> { dir };
        var parent = Path.GetDirectoryName(dir);
        if (parent != null) roots.Add(parent);
        foreach (var sf in new[] { Environment.SpecialFolder.CommonApplicationData, Environment.SpecialFolder.CommonProgramFiles,
                                   Environment.SpecialFolder.ApplicationData, Environment.SpecialFolder.LocalApplicationData }) {
            var b = Environment.GetFolderPath(sf);
            if (!Directory.Exists(b)) continue;
            foreach (var d in Directory.GetDirectories(b)) {
                var n = Path.GetFileName(d);
                if (n.Contains("VOCALOID", StringComparison.OrdinalIgnoreCase) || n.Contains("Yamaha", StringComparison.OrdinalIgnoreCase))
                    roots.Add(d);
            }
        }
        var opts = new EnumerationOptions { RecurseSubdirectories = true, MaxRecursionDepth = 4, IgnoreInaccessible = true };
        foreach (var root in roots.Distinct(StringComparer.OrdinalIgnoreCase)) {
            try {
                foreach (var d in Directory.EnumerateDirectories(root, "*", opts))
                    if (Path.GetFileName(d).Equals("Explib", StringComparison.OrdinalIgnoreCase)) return d;
                foreach (var f in Directory.EnumerateFiles(root, "*", opts)) {
                    var fn = Path.GetFileName(f);
                    if (fn.Equals("VQM.vdb", StringComparison.OrdinalIgnoreCase) ||
                        (fn.StartsWith("expa", StringComparison.OrdinalIgnoreCase) && (fn.EndsWith(".ddb", StringComparison.OrdinalIgnoreCase) || fn.EndsWith(".ddi", StringComparison.OrdinalIgnoreCase))))
                        return Path.GetDirectoryName(f);
                }
            } catch { }
        }
        return null;
    }

    // ---------- voicebank listing ----------
    public JsonArray ListBanks(bool includeAi) {
        var licenses = new Dictionary<string, (string result, int trial)>();
        try {
            if (Call(dseMgr, dseMgr.GetType(), "GetLicenses") is System.Collections.IEnumerable lic)
                foreach (var l in lic)
                    if (Prop(l, "CompID") is string id)
                        licenses[id] = (Prop(l, "Result")?.ToString() ?? "?", Prop(l, "RemainingTrialDays") is int d ? d : 0);
        } catch { }

        var result = new JsonArray();
        foreach (var kind in includeAi ? new[] { "Dse", "Dnn" } : new[] { "Dse" }) {
            var type = Enum_("Yamaha.VOCALOID.VDM.VDMVoiceBankType", kind);
            ulong n = Convert.ToUInt64(Call(dbMgr, dbMgr.GetType(), "GetNumVoiceBanks", type));
            for (ulong i = 0; i < n; i++) {
                var bank = Call(dbMgr, dbMgr.GetType(), "GetVoiceBankByIndex", i, type);
                if (bank == null) continue;
                string compId = (Prop(bank, "CompID") as string) ?? "";
                var langs = new JsonArray();
                if (Prop(bank, "LangIDs") is IEnumerable<int> li) foreach (var x in li) langs.Add(x);
                licenses.TryGetValue(compId, out var lic);
                int? major = Prop(bank, "MajorVersion") as int?;
                int nativeLang = Prop(bank, "NativeLangID") as int? ?? 0;
                result.Add(new JsonObject {
                    ["compId"] = compId,
                    ["name"] = Prop(bank, "Name") as string ?? compId,
                    ["groupName"] = Prop(bank, "GroupName") as string,
                    ["ai"] = kind == "Dnn",
                    ["majorVersion"] = major,
                    ["nativeLangId"] = nativeLang,
                    ["langIds"] = langs,
                    ["directory"] = Prop(bank, "DirectoryPath") as string,
                    ["availableInSequence"] = Prop(bank, "IsAvailableInSequence") is true,
                    ["synthesizable"] = Prop(bank, "IsSynthesizableVersion") is true,
                    ["license"] = lic.result,
                    ["trialDays"] = lic.trial,
                });
            }
        }
        return result;
    }

    // ---------- sequence / part building ----------
    sealed class Built { public object Seq = null!; public object Part = null!; public Type PartType = null!; public long PartTicks; }

    object MakeTrack(object seq, Type seqType, string name) {
        object TrackType(string n) => Enum_("Yamaha.VOCALOID.VSM.VSMTrackType", n);
        if (Has(seqType, "InsertMidiTrack", 2)) {
            var t = Call(seq, seqType, "InsertMidiTrack", 0UL, name);
            if (t != null) return t;
        }
        if (Has(seqType, "InsertMidiTrack", 3)) {
            var t = Call(seq, seqType, "InsertMidiTrack", 0UL, name, TrackType("Midi"));
            if (t != null) return t;
        }
        if (Has(seqType, "InsertTrackEx", 3)) {
            var t = Call(seq, seqType, "InsertTrackEx", 0UL, TrackType("Midi"), name);
            if (t != null) return t;
        }
        throw new Exception("Could not create a MIDI track.");
    }

    Built BuildPart(string compId, double lengthMs) {
        const string SeqDataType = "Yamaha.VOCALOID.VSM.VSMSequenceData";
        var rate = Enum_("Yamaha.VOCALOID.VSM.VSMSamplingRate", "_44100");
        bool hasVexArg = T(SeqDataType).GetConstructors(All).Any(c => c.GetParameters().Length == 4);
        var seqData = hasVexArg
            ? Create(SeqDataType, rate, 4UL, 10UL, false)   // V7: vexEnabled = false
            : Create(SeqDataType, rate, 4UL, 10UL);         // V6
        var seq = Call(seqMgr, seqMgrType, "CreateSequence", seqData) ?? throw new Exception($"CreateSequence failed: {Prop(seqMgr, "LastError")}");
        GC.SuppressFinalize(seq);
        var seqType = seq.GetType();
        var track = MakeTrack(seq, seqType, "track");
        long partTicks = Math.Max(480, (long)Math.Ceiling(lengthMs / 1000.0 * TicksPerSecond));
        var part = Call(track, track.GetType(), "InsertPart",
            Activator.CreateInstance(T("Yamaha.VOCALOID.VSM.VSMAbsTick"), PartStartTick), Tick(partTicks), "part")
            ?? throw new Exception("Could not create a part.");
        var partType = part.GetType();
        bool ok = (bool)(Call(part, partType, "SetVoiceBankID", compId) ?? false);
        if (!ok) throw new Exception($"The engine refused voicebank '{compId}' (not installed, not licensed, or not available in sequence).");
        return new Built { Seq = seq, Part = part, PartType = partType, PartTicks = partTicks };
    }

    object? InsertNote(Built b, long tick, long durTicks, int tone, int velocity, string lyric, string? phonemes, int langId, bool flat) {
        var defExp = Call(b.Part, b.PartType, "GetDefaultNoteExpression")!;
        var defAi = Call(b.Part, b.PartType, "GetDefaultAiNoteExpression");
        object exp = defExp;
        if (flat) {
            // OpenUtau++ owns the pitch curve: switch off the engine's own bend/portamento so edits are WYSIWYG.
            try {
                var t = defExp.GetType();
                int G(string p) => Prop(defExp, p) is int v ? v : 0;
                exp = Activator.CreateInstance(t, G("Accent"), G("Decay"), 0, 0, G("Opening"), false, false)!;
            } catch (Exception e) {
                Console.Error.WriteLine($"[diag] flat expression unavailable, using default: {e.Message}");
                exp = defExp;
            }
        }
        // The engine does NOT convert lyrics itself: empty phonemes => lastErr=InvalidPhoneme.
        // So we supply phonemes: the caller's explicit ones, else our built-in kana/romaji G2P, then a vowel-only fallback.
        var cands = new List<string>();
        if (!string.IsNullOrWhiteSpace(phonemes)) cands.Add(phonemes!.Trim());
        else {
            var g = KanaG2p.Convert(lyric, langId);
            if (g != null) cands.Add(g);
            var v = KanaG2p.VowelOnly(g);
            if (v != null && !cands.Contains(v)) cands.Add(v);
            if (g == null && lyric.All(c => c < 128)) cands.Add(lyric.Trim().ToLowerInvariant()); // let the engine try raw (e.g. English X-SAMPA)
        }
        foreach (var ph in cands) {
            try {
                var note = Call(b.Part, b.PartType, "InsertNote",
                    Tick(tick),
                    Activator.CreateInstance(T("Yamaha.VOCALOID.VSM.VSMNoteEvent"), (int)durTicks, tone, velocity)!,
                    exp, defAi, lyric, ph, true, langId);
                if (note != null) return note;
                Console.Error.WriteLine($"[diag] InsertNote rejected lyric='{lyric}' ph='{ph}' lastErr={Prop(b.Part, "LastError")}");
            } catch (Exception e) {
                Console.Error.WriteLine($"[diag] InsertNote threw lyric='{lyric}' ph='{ph}': {e.Message}");
            }
        }
        return null;
    }

    // ---------- lyric -> phoneme probe ----------
    public JsonArray G2p(string compId, int langId, IEnumerable<string> lyrics) {
        var res = new JsonArray();
        foreach (var lyric in lyrics) {
            string? ph = null, err = null;
            try {
                var b = BuildPart(compId, 2000);
                var note = InsertNote(b, 0, 480, 60, 64, lyric, null, langId, true);
                ph = Prop(note, "Phonemes") as string;
                if (note != null && Prop(note, "IsValidPhonemes") is bool v && !v) err = "engine marked phonemes invalid";
            } catch (Exception e) { err = e.Message; }
            res.Add(new JsonObject { ["lyric"] = lyric, ["phonemes"] = ph, ["error"] = err });
        }
        return res;
    }

    // ---------- render ----------
    public JsonObject Render(JsonObject req) {
        string compId = req["compId"]!.GetValue<string>();
        string rawOut = req["out"]!.GetValue<string>();
        // The working directory is the (read-only) VOCALOID install folder after Initialize(),
        // so a relative path must never be resolved against it.
        string outPath = Path.IsPathRooted(rawOut)
            ? Path.GetFullPath(rawOut)
            : Path.Combine(Path.GetTempPath(), "OpenUtauVocaloid", Path.GetFileName(rawOut));
        int langId = req["langId"]?.GetValue<int>() ?? 0;
        bool flat = req["flatNotes"]?.GetValue<bool>() ?? true;
        double lengthMs = req["lengthMs"]!.GetValue<double>();
        var notes = req["notes"]!.AsArray();
        Directory.CreateDirectory(Path.GetDirectoryName(outPath)!);
        if (File.Exists(outPath)) File.Delete(outPath);

        var sw = Stopwatch.StartNew();
        var b = BuildPart(compId, lengthMs);
        var diag = new JsonArray();
        long MsToTick(double ms) => (long)Math.Round(ms / 1000.0 * TicksPerSecond);

        // Controllers first (pitch-bend sensitivity must exist before pitch-bend values).
        if (req["controllers"] is JsonObject ctrls) {
            foreach (var name in ctrls.Select(kv => kv.Key).OrderBy(k => k == "PitchBendSens" ? 0 : 1)) {
                var type = Enum_("Yamaha.VOCALOID.VSM.VSMControllerType", name);
                int? last = null; int count = 0;
                foreach (var pt in ctrls[name]!.AsArray()) {
                    var a = pt!.AsArray();
                    long t = Math.Clamp(MsToTick(a[0]!.GetValue<double>()), 0, b.PartTicks - 1);
                    int v = (int)Math.Round(a[1]!.GetValue<double>());
                    if (last == v) continue;
                    last = v;
                    Call(b.Part, b.PartType, "InsertController", Tick(t), type, v);
                    count++;
                }
                diag.Add($"controller {name}: {count} events");
            }
        }

        int idx = 0;
        foreach (var n in notes) {
            var o = n!.AsObject();
            long t = MsToTick(o["posMs"]!.GetValue<double>());
            long d = Math.Max(1, MsToTick(o["durMs"]!.GetValue<double>()));
            var note = InsertNote(b, t, d, o["tone"]!.GetValue<int>(), o["velocity"]?.GetValue<int>() ?? 64,
                o["lyric"]!.GetValue<string>(), o["phonemes"]?.GetValue<string>(), langId, flat);
            if (note == null) diag.Add($"note {idx}: insert FAILED ('{o["lyric"]}' @ tick {t})");
            else diag.Add($"note {idx}: '{o["lyric"]}' -> phonemes '{Prop(note, "Phonemes")}'");
            idx++;
        }

        var res = Call(b.Part, b.PartType, "Render", outPath);
        if (res?.ToString() == "FailedToOpenRenderedFile")
            Console.Error.WriteLine($"[diag] render failed: outPath={outPath} partLastErr={Prop(b.Part, "LastError")} seqLastErr={Prop(seqMgr, "LastError")}");
        bool exists = File.Exists(outPath);
        var reply = new JsonObject {
            ["result"] = res?.ToString(),
            ["path"] = exists ? outPath : null,
            ["elapsedMs"] = sw.ElapsedMilliseconds,
            ["diag"] = diag,
        };
        if (exists) {
            var info = WavInfo.Read(outPath);
            reply["wavMs"] = info.DurationMs;
            reply["sampleRate"] = info.SampleRate;
            reply["channels"] = info.Channels;
            reply["bits"] = info.Bits;
        }
        return reply;
    }
}

static class WavInfo {
    public readonly record struct Info(double DurationMs, int SampleRate, int Channels, int Bits);
    public static Info Read(string path) {
        using var f = File.OpenRead(path);
        using var r = new BinaryReader(f);
        r.ReadBytes(12); // RIFF, size, WAVE
        int sr = 44100, ch = 1, bits = 16; long dataLen = 0;
        while (f.Position + 8 <= f.Length) {
            string id = new string(r.ReadChars(4));
            int size = r.ReadInt32();
            if (id == "fmt ") {
                r.ReadInt16(); ch = r.ReadInt16(); sr = r.ReadInt32(); r.ReadInt32(); r.ReadInt16(); bits = r.ReadInt16();
                f.Position += size - 16;
            } else if (id == "data") { dataLen = Math.Min(size, f.Length - f.Position); break; }
            else f.Position += size;
        }
        double secs = dataLen / (double)(sr * ch * Math.Max(1, bits / 8));
        return new Info(secs * 1000, sr, ch, bits);
    }
}

// OpenUtau.Vocaloid.Host: line-delimited JSON over stdin/stdout.
//   {"cmd":"init","installDir":"C:\\Program Files\\VOCALOID6\\Editor","appId":"OpenUtauBridge","explibDir":null}
//   {"cmd":"list","includeAi":false}
//   {"cmd":"g2p","compId":"...","langId":0,"lyrics":["あ","ka"]}
//   {"cmd":"render","compId":"...","langId":0,"lengthMs":2000,"out":"x.wav","notes":[...],"controllers":{...}}
//   {"cmd":"quit"}
// Every reply is one JSON line: {"ok":true,...} or {"ok":false,"error":"..."}.
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.Json.Nodes;
using OpenUtau.Vocaloid.Host;

// The engine may print to the console; keep stdout clean for the protocol.
var protocolOut = new StreamWriter(Console.OpenStandardOutput(), new UTF8Encoding(false)) { AutoFlush = true };
Console.SetOut(Console.Error);
var protocolIn = new StreamReader(Console.OpenStandardInput(), new UTF8Encoding(false));

var engine = new VocaloidEngine();

// Smoke test without OpenUTAU:
//   OpenUtau.Vocaloid.Host.exe --selftest "<VOCALOID install folder>" [compId] [out.wav]
// Lists voicebanks, prints the engine's lyric->phoneme conversion, then renders a short phrase with a pitch bend.
if (args.Length >= 2 && args[0] == "--selftest") {
    Console.SetOut(Console.Error);
    Console.OutputEncoding = Encoding.UTF8;
    void Say(string s) => Console.Error.WriteLine(s);
    try {
        // Resolve the output path BEFORE Initialize(): it changes the working directory to the VOCALOID install folder,
        // and a relative "test.wav" would otherwise land in C:\Program Files (not writable -> FailedToOpenRenderedFile).
        string wav = Path.GetFullPath(args.Length >= 4 ? args[3] : "selftest.wav");
        engine.Initialize(args[1], "OpenUtauBridge", null);
        Say($"engine: {engine.EngineVersion}\nexplib: {engine.ExplibDir}\nlyric converters: {engine.G2paStatus}");
        var banks = engine.ListBanks(false);
        foreach (var b in banks) Say($"  {b!["compId"]}  {b["name"]}  V{b["majorVersion"]}  langs={b["langIds"]!.ToJsonString()}  license={b["license"]}");
        string compId = args.Length >= 3 ? args[2] : banks[0]!["compId"]!.GetValue<string>();
        Say($"using {compId}");
        foreach (var r in engine.G2p(compId, 0, new[] { "あ", "か", "さくら", "a" }))
            Say($"  g2p '{r!["lyric"]}' -> '{r["phonemes"]}' {r["error"]}");
        var req = JsonNode.Parse("""
        {"compId":"%ID%","langId":0,"lengthMs":3000,"out":"%OUT%","flatNotes":true,
         "notes":[{"posMs":100,"durMs":500,"tone":60,"lyric":"あ"},{"posMs":600,"durMs":500,"tone":62,"lyric":"い"},
                  {"posMs":1100,"durMs":500,"tone":64,"lyric":"う"},{"posMs":1600,"durMs":800,"tone":65,"lyric":"え"}],
         "controllers":{"PitchBendSens":[[0,12]],"PitchBend":[[0,0],[1600,0],[2000,4096],[2400,0]]}}
        """.Replace("%ID%", compId).Replace("%OUT%", wav.Replace("\\", "\\\\")))!.AsObject();
        var res = engine.Render(req);
        Say(res.ToJsonString(new System.Text.Json.JsonSerializerOptions { WriteIndented = true }));
        Say(res["path"] != null ? $"OK: {wav}  (requested 3000 ms; engine returned {res["wavMs"]} ms)" : "FAILED: no audio");
        return res["path"] != null ? 0 : 2;
    } catch (Exception e) { Say(e.ToString()); return 3; }
}

void Reply(JsonObject o) => protocolOut.WriteLine(o.ToJsonString());

string? line;
while ((line = protocolIn.ReadLine()) != null) {
    if (string.IsNullOrWhiteSpace(line)) continue;
    JsonObject reply;
    try {
        var req = JsonNode.Parse(line)!.AsObject();
        string cmd = req["cmd"]!.GetValue<string>();
        if (cmd == "quit") { Reply(new JsonObject { ["ok"] = true }); break; }
        reply = cmd switch {
            "init" => Init(req),
            "list" => new JsonObject { ["ok"] = true, ["banks"] = RequireReady().ListBanks(req["includeAi"]?.GetValue<bool>() ?? false) },
            "g2p" => new JsonObject { ["ok"] = true, ["results"] = RequireReady().G2p(
                req["compId"]!.GetValue<string>(), req["langId"]?.GetValue<int>() ?? 0,
                req["lyrics"]!.AsArray().Select(x => x!.GetValue<string>()).ToList()) },
            "render" => Merge(new JsonObject { ["ok"] = true }, RequireReady().Render(req)),
            _ => throw new Exception($"unknown command '{cmd}'"),
        };
    } catch (Exception e) {
        Console.Error.WriteLine(e);
        reply = new JsonObject { ["ok"] = false, ["error"] = (e.InnerException ?? e).Message };
    }
    Reply(reply);
}
return 0;

VocaloidEngine RequireReady() => engine.Ready ? engine : throw new Exception("engine not initialized; send 'init' first");

JsonObject Init(JsonObject req) {
    engine.Initialize(req["installDir"]!.GetValue<string>(), req["appId"]?.GetValue<string>() ?? "OpenUtauBridge", req["explibDir"]?.GetValue<string>());
    return new JsonObject { ["ok"] = true, ["engine"] = engine.EngineVersion, ["explib"] = engine.ExplibDir, ["g2pa"] = engine.G2paStatus };
}

static JsonObject Merge(JsonObject a, JsonObject b) {
    foreach (var kv in b.ToList()) { b.Remove(kv.Key); a[kv.Key] = kv.Value; }
    return a;
}

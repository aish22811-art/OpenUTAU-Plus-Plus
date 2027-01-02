using System;
using System.Collections.Concurrent;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using Serilog;

namespace OpenUtau.Core.SynthV {
    /// <summary>Mirrors the C ABI of the RynthVX bridge DLLs (bridge_core::OupOutput).</summary>
    [StructLayout(LayoutKind.Sequential)]
    struct OupOutput {
        public IntPtr samples;
        public nuint sampleCount;
        public int channels;
        public int sampleRate;
        public IntPtr pitch;
        public nuint pitchLen;
        public float pitchFrameSeconds;
        public float pitchStartSeconds;
        public IntPtr voiced;
        public IntPtr infoJson;
    }

    public class SynthVResult {
        public float[] Samples = Array.Empty<float>();
        public int SampleRate = 44100;
        public float[] Pitch = Array.Empty<float>();
        public bool[] Voiced = Array.Empty<bool>();
        public float PitchFrameSeconds;
        public float PitchStartSeconds;
        public string InfoJson = "{}";
    }

    /// <summary>JSON-over-C-ABI bridge to opensv_v1.dll and opensv_v2.dll (bundled RynthVX engine).</summary>
    public static class SynthVNative {
        public const string Sv1Dll = "opensv_v1";
        public const string Sv2Dll = "opensv_v2";

        static SynthVNative() {
            SyncResourceEnv();
            string resourceDir = AppDomain.CurrentDomain.BaseDirectory.TrimEnd('\\', '/');
            TrySetResources(Sv1Dll, resourceDir);
            TrySetResources(Sv2Dll, resourceDir);
        }

        /// <summary>
        /// Publishes OpenUTAU++'s user-configured Resources tab folders (clf-data, clf-data2, SynthV Flat)
        /// via environment variables so RynthVX picks them up live with no hardcoded personal paths.
        /// </summary>
        public static void SyncResourceEnv() {
            try {
                SetDirListEnv("OUPP_SYNTHV_CLF_DATA", Util.Preferences.ResourceCategories.SynthVClfData);
                SetDirListEnv("OUPP_SYNTHV_CLF_DATA2", Util.Preferences.ResourceCategories.SynthVClfData2);
                SetDirListEnv("OUPP_SYNTHV_FLAT_ROOTS", Util.Preferences.ResourceCategories.SynthVFlat);
                // Check dedicated Flat models folder first, plus Duration (SynthV) as fallback
                // so users who already placed the OPSV models folder there work automatically.
                SetCombinedDirListEnv("OUPP_SYNTHV_FLAT_MODELS",
                    Util.Preferences.ResourceCategories.SynthVFlatModels,
                    Util.Preferences.ResourceCategories.SynthVDurationModels);
            } catch (Exception e) {
                Log.Warning(e, "Failed to sync SynthV resource paths");
            }
        }

        static void SetCombinedDirListEnv(string envName, params string[] categories) {
            var existing = new System.Collections.Generic.List<string>();
            var seen = new System.Collections.Generic.HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (var category in categories) {
                foreach (var dir in PathManager.Inst.GetAllResourcePaths(category)) {
                    if (!string.IsNullOrWhiteSpace(dir) && Directory.Exists(dir) && seen.Add(dir)) {
                        existing.Add(dir);
                    }
                }
            }
            Environment.SetEnvironmentVariable(envName,
                existing.Count > 0 ? string.Join(Path.PathSeparator, existing) : null);
        }

        static void SetDirListEnv(string envName, string category) {
            var dirs = PathManager.Inst.GetAllResourcePaths(category);
            var existing = new System.Collections.Generic.List<string>();
            foreach (var dir in dirs) {
                if (!string.IsNullOrWhiteSpace(dir) && Directory.Exists(dir)) {
                    existing.Add(dir);
                }
            }
            Environment.SetEnvironmentVariable(envName,
                existing.Count > 0 ? string.Join(Path.PathSeparator, existing) : null);
        }

        [DllImport(Sv1Dll, EntryPoint = "oup_set_resources", CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]
        static extern void oup_set_resources_sv1([MarshalAs(UnmanagedType.LPUTF8Str)] string path);
        [DllImport(Sv2Dll, EntryPoint = "oup_set_resources", CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]
        static extern void oup_set_resources_sv2([MarshalAs(UnmanagedType.LPUTF8Str)] string path);

        static void TrySetResources(string dll, string path) {
            if (!IsAvailable(dll)) {
                return;
            }
            try {
                switch (dll) {
                    case Sv1Dll: oup_set_resources_sv1(path); break;
                    case Sv2Dll: oup_set_resources_sv2(path); break;
                }
            } catch (Exception e) when (e is DllNotFoundException or EntryPointNotFoundException) {
                // Older bridge binaries fall back to the executable's std-resources folder.
            }
        }

        [DllImport(Sv1Dll, CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]
        static extern int oup_call([MarshalAs(UnmanagedType.LPUTF8Str)] string request, ref OupOutput output, out IntPtr err);
        [DllImport(Sv1Dll, CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]
        static extern void oup_free_output(ref OupOutput output);
        [DllImport(Sv1Dll, CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]
        static extern void oup_free_string(IntPtr ptr);

        [DllImport(Sv2Dll, EntryPoint = "oup_call", CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]
        static extern int oup_call_sv2([MarshalAs(UnmanagedType.LPUTF8Str)] string request, ref OupOutput output, out IntPtr err);
        [DllImport(Sv2Dll, EntryPoint = "oup_free_output", CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]
        static extern void oup_free_output_sv2(ref OupOutput output);
        [DllImport(Sv2Dll, EntryPoint = "oup_free_string", CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]
        static extern void oup_free_string_sv2(IntPtr ptr);

        public static SynthVResult Call(string dll, string requestJson) {
            SyncResourceEnv();
            var output = new OupOutput();
            IntPtr err = IntPtr.Zero;
            int status;
            try {
                status = dll switch {
                    Sv1Dll => oup_call(requestJson, ref output, out err),
                    Sv2Dll => oup_call_sv2(requestJson, ref output, out err),
                    _ => throw new ArgumentException($"Unknown RynthVX bridge DLL: {dll}"),
                };
                if (status != 0) {
                    string message = ReadUtf8(err) ?? "Unknown RynthVX bridge error";
                    try {
                        using var doc = JsonDocument.Parse(message);
                        if (doc.RootElement.TryGetProperty("error", out var errorProp)) {
                            message = errorProp.GetString() ?? message;
                        }
                    } catch (JsonException) {
                        // Keep the raw message.
                    }
                    throw new InvalidDataException(message);
                }
                var result = new SynthVResult {
                    SampleRate = output.sampleRate > 0 ? output.sampleRate : 44100,
                    PitchFrameSeconds = output.pitchFrameSeconds,
                    PitchStartSeconds = output.pitchStartSeconds,
                    InfoJson = ReadUtf8(output.infoJson) ?? "{}",
                };
                int sampleCount = checked((int)output.sampleCount);
                if (sampleCount > 0 && output.samples != IntPtr.Zero) {
                    result.Samples = new float[sampleCount];
                    Marshal.Copy(output.samples, result.Samples, 0, sampleCount);
                }
                int pitchCount = checked((int)output.pitchLen);
                if (pitchCount > 0 && output.pitch != IntPtr.Zero) {
                    result.Pitch = new float[pitchCount];
                    Marshal.Copy(output.pitch, result.Pitch, 0, pitchCount);
                }
                if (pitchCount > 0 && output.voiced != IntPtr.Zero) {
                    var flags = new byte[pitchCount];
                    Marshal.Copy(output.voiced, flags, 0, pitchCount);
                    result.Voiced = new bool[pitchCount];
                    for (int i = 0; i < pitchCount; i++) {
                        result.Voiced[i] = flags[i] != 0;
                    }
                }
                return result;
            } finally {
                if (err != IntPtr.Zero) {
                    switch (dll) {
                        case Sv1Dll: oup_free_string(err); break;
                        case Sv2Dll: oup_free_string_sv2(err); break;
                    }
                }
                switch (dll) {
                    case Sv1Dll: oup_free_output(ref output); break;
                    case Sv2Dll: oup_free_output_sv2(ref output); break;
                }
            }
        }

        static string? ReadUtf8(IntPtr ptr) {
            if (ptr == IntPtr.Zero) {
                return null;
            }
            int len = 0;
            while (Marshal.ReadByte(ptr, len) != 0) {
                len++;
            }
            if (len == 0) {
                return string.Empty;
            }
            var bytes = new byte[len];
            Marshal.Copy(ptr, bytes, 0, len);
            return Encoding.UTF8.GetString(bytes);
        }

        static readonly ConcurrentDictionary<string, bool> availabilityCache =
            new ConcurrentDictionary<string, bool>(StringComparer.OrdinalIgnoreCase);

        public static bool IsAvailable(string dll) {
            return availabilityCache.GetOrAdd(dll, name => {
                try {
                    NativeLibrary.Load(name);
                    return true;
                } catch (Exception e) when (e is DllNotFoundException or BadImageFormatException) {
                    Log.Warning($"RynthVX bridge {name} is unavailable: {e.Message}");
                    return false;
                }
            });
        }
    }
}

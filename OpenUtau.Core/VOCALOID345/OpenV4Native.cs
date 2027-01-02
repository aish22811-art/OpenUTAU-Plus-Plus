using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;

namespace OpenUtau.Core.VOCALOID345 {
    [StructLayout(LayoutKind.Sequential)]
    struct OpenV4Output {
        public IntPtr samples;
        public nuint sampleCount;
        public int sampleRate;
        public IntPtr infoJson;
    }

    /// <summary>P/Invoke wrapper for the bundled clean-room Rust VOCALOID3/4/5 (DSE4) engine.</summary>
    static class OpenV4Native {
        const string DllName = "openv4_native";

        [DllImport(DllName, CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]
        static extern int openv4_list_phonemes(
            [MarshalAs(UnmanagedType.LPUTF8Str)] string ddiPath,
            out IntPtr outJson,
            out IntPtr err);

        [DllImport(DllName, CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]
        static extern int openv4_render(
            [MarshalAs(UnmanagedType.LPUTF8Str)] string requestJson,
            ref OpenV4Output output,
            out IntPtr err);

        [DllImport(DllName, CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]
        static extern void openv4_free_output(ref OpenV4Output output);

        [DllImport(DllName, CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]
        static extern void openv4_free_string(IntPtr ptr);

        public static HashSet<string> ListPhonemes(string ddiPath) {
            IntPtr jsonPtr = IntPtr.Zero;
            IntPtr errPtr = IntPtr.Zero;
            try {
                int rc = openv4_list_phonemes(ddiPath, out jsonPtr, out errPtr);
                if (rc != 0) {
                    throw new InvalidDataException(ReadUtf8(errPtr) ?? "Failed to read DDI phonemes.");
                }
                string json = ReadUtf8(jsonPtr) ?? "[]";
                var list = JsonSerializer.Deserialize<List<string>>(json) ?? new List<string>();
                return new HashSet<string>(list, StringComparer.Ordinal);
            } finally {
                if (jsonPtr != IntPtr.Zero) openv4_free_string(jsonPtr);
                if (errPtr != IntPtr.Zero) openv4_free_string(errPtr);
            }
        }

        public static float[] Render(string requestJson) {
            var output = new OpenV4Output();
            IntPtr errPtr = IntPtr.Zero;
            try {
                int rc = openv4_render(requestJson, ref output, out errPtr);
                if (rc != 0) {
                    throw new InvalidDataException(ReadUtf8(errPtr) ?? "OpenV4 rendering failed.");
                }
                int count = checked((int)output.sampleCount);
                if (count <= 0 || output.samples == IntPtr.Zero) {
                    return Array.Empty<float>();
                }
                var samples = new float[count];
                Marshal.Copy(output.samples, samples, 0, count);
                return samples;
            } finally {
                if (errPtr != IntPtr.Zero) openv4_free_string(errPtr);
                openv4_free_output(ref output);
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
    }
}

using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

namespace OpenUtau.Core.Vocaloid7 {
    static class OpenV7Native {
        [DllImport("openv7_native", CallingConvention = CallingConvention.Cdecl)]
        static extern int ov7_render(
            [MarshalAs(UnmanagedType.LPUTF8Str)] string voiceDir,
            [MarshalAs(UnmanagedType.LPUTF8Str)] string voiceType,
            int nativeLanguage,
            [MarshalAs(UnmanagedType.LPUTF8Str)] string englishDir,
            [MarshalAs(UnmanagedType.LPUTF8Str)] string scoreJson,
            out IntPtr samples, out int count, byte[] error, int errorSize);

        [DllImport("openv7_native", CallingConvention = CallingConvention.Cdecl)]
        static extern void ov7_free(IntPtr samples);

        public static float[] Render(string voiceDir, string voiceType, string englishDir, string scoreJson) {
            var error = new byte[1024];
            // Native language 0 (Japanese) selects the timing takes.
            int status = ov7_render(voiceDir, voiceType, 0, englishDir, scoreJson, out var ptr, out int count, error, error.Length);
            if (status != 0) {
                throw new InvalidDataException(Encoding.UTF8.GetString(error).TrimEnd('\0'));
            }
            var samples = new float[count];
            if (ptr != IntPtr.Zero) {
                Marshal.Copy(ptr, samples, 0, count);
                ov7_free(ptr);
            }
            return samples;
        }
    }
}

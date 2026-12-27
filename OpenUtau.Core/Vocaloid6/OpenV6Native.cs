using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

namespace OpenUtau.Core.Vocaloid6 {
    static class OpenV6Native {
        [DllImport("openv6_native", CallingConvention = CallingConvention.Cdecl)]
        static extern int ov6_render(
            [MarshalAs(UnmanagedType.LPUTF8Str)] string voiceDir,
            [MarshalAs(UnmanagedType.LPUTF8Str)] string timbreModel,
            [MarshalAs(UnmanagedType.LPUTF8Str)] string pitchModel,
            int row, int pitchRow, int paramExp,
            [MarshalAs(UnmanagedType.LPUTF8Str)] string sharedTiming,
            [MarshalAs(UnmanagedType.LPUTF8Str)] string sharedPitch,
            [MarshalAs(UnmanagedType.LPUTF8Str)] string nativeDir,
            [MarshalAs(UnmanagedType.LPUTF8Str)] string scoreJson,
            out IntPtr samples, out int count, byte[] error, int errorSize);

        [DllImport("openv6_native", CallingConvention = CallingConvention.Cdecl)]
        static extern void ov6_free(IntPtr samples);

        public static float[] Render(Vocaloid6Singer singer, string englishDir, string scoreJson) {
            string Shared(string file, string scanned) {
                var path = Path.Combine(singer.Root, "Model", file);
                return File.Exists(path) ? path : scanned;
            }
            var error = new byte[1024];
            int status = ov6_render(singer.BankDir, singer.TimbreModel, singer.PitchModel,
                singer.Row, singer.PitchRow, singer.ParamExp,
                Shared("VOCALOID6.vtmg", Vocaloid6SingerLoader.SharedTiming),
                Shared("VOCALOID6.vpit", Vocaloid6SingerLoader.SharedPitch), englishDir, scoreJson,
                out var ptr, out int count, error, error.Length);
            if (status != 0) {
                throw new InvalidDataException(Encoding.UTF8.GetString(error).TrimEnd('\0'));
            }
            var samples = new float[count];
            if (ptr != IntPtr.Zero) {
                Marshal.Copy(ptr, samples, 0, count);
                ov6_free(ptr);
            }
            return samples;
        }
    }
}

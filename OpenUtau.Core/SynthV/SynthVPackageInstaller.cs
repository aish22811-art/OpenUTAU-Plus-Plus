using System;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Text.Json;
using OpenUtau.Core.Util;
using Serilog;

namespace OpenUtau.Core.SynthV {
    /// <summary>Result of installing a Synthesizer V voice package (.svpk or .sfpk).</summary>
    public sealed class SynthVInstallResult {
        public string Name { get; }
        public string Destination { get; }
        public bool IsFlat { get; }

        public SynthVInstallResult(string name, string destination, bool isFlat) {
            Name = name;
            Destination = destination;
            IsFlat = isFlat;
        }
    }

    /// <summary>
    /// Installs native Synthesizer V voice packages (.svpk) and SynthV Flat packages (.sfpk)
    /// into OpenUTAU++'s default SynthV folders without any hardcoded personal paths.
    /// </summary>
    public static class SynthVPackageInstaller {
        public const string SvpkExt = ".svpk";
        public const string SfpkExt = ".sfpk";
        const uint EndOfCentralDirSignature = 0x06054B50;

        public static bool Handles(string path) {
            string ext = Path.GetExtension(path);
            return ext.Equals(SvpkExt, StringComparison.OrdinalIgnoreCase)
                || ext.Equals(SfpkExt, StringComparison.OrdinalIgnoreCase);
        }

        public static SynthVInstallResult Install(string packagePath, string? targetLibraryDir = null) {
            if (string.IsNullOrWhiteSpace(packagePath) || !File.Exists(packagePath)) {
                throw new FileNotFoundException($"Voice package not found: {packagePath}", packagePath);
            }
            string ext = Path.GetExtension(packagePath).ToLowerInvariant();
            if (ext != SvpkExt && ext != SfpkExt) {
                throw new InvalidDataException($"Unsupported SynthV package format: {ext}");
            }

            using var file = File.OpenRead(packagePath);
            long zipOffset = FindZipPrefixOffset(file, packagePath);
            using var zipStream = zipOffset > 0 ? (Stream)new OffsetReadStream(file, zipOffset) : file;
            using var archive = new ZipArchive(zipStream, ZipArchiveMode.Read, leaveOpen: true);

            bool hasVoiceNofs = archive.Entries.Any(e => e.FullName.Equals("voice.nofs", StringComparison.OrdinalIgnoreCase));
            bool hasInfoNofs = archive.Entries.Any(e => e.FullName.Equals("info.nofs", StringComparison.OrdinalIgnoreCase));
            if (!hasVoiceNofs && !hasInfoNofs) {
                throw new InvalidDataException($"{Path.GetFileName(packagePath)} is not a valid SynthV voice package (missing voice.nofs/info.nofs).");
            }

            var configEntry = archive.Entries.FirstOrDefault(e => e.FullName.Equals("package-config", StringComparison.OrdinalIgnoreCase))
                ?? archive.Entries.FirstOrDefault(e => e.FullName.Equals("config.json", StringComparison.OrdinalIgnoreCase));
            string rawName = configEntry != null
                ? ReadVoiceName(configEntry)
                : Path.GetFileNameWithoutExtension(packagePath);
            string safeName = SanitizeFolderName(rawName);
            if (string.IsNullOrEmpty(safeName)) {
                safeName = SanitizeFolderName(Path.GetFileNameWithoutExtension(packagePath));
            }
            if (string.IsNullOrEmpty(safeName)) {
                throw new InvalidDataException("The voice package has no usable name.");
            }

            bool isFlat = ext == SfpkExt || (hasInfoNofs && !hasVoiceNofs);
            string libraryDir = !string.IsNullOrWhiteSpace(targetLibraryDir)
                ? targetLibraryDir!
                : (isFlat ? PathManager.Inst.SynthVFlatDefaultPath : PathManager.Inst.SynthV1DefaultPath);
            Directory.CreateDirectory(libraryDir);

            string destination = Path.Combine(libraryDir, safeName);
            string staging = Path.Combine(libraryDir, $".install-{Guid.NewGuid():N}");
            string? backup = null;
            try {
                Directory.CreateDirectory(staging);
                string stagingFull = Path.GetFullPath(staging) + Path.DirectorySeparatorChar;
                foreach (var entry in archive.Entries) {
                    if (string.IsNullOrEmpty(entry.Name)) {
                        // Directory entry
                        string dirPath = Path.GetFullPath(Path.Combine(staging, entry.FullName));
                        if (!dirPath.StartsWith(stagingFull, StringComparison.OrdinalIgnoreCase)) {
                            throw new InvalidDataException($"Unsafe directory entry in package: {entry.FullName}");
                        }
                        Directory.CreateDirectory(dirPath);
                        continue;
                    }
                    string destPath = Path.GetFullPath(Path.Combine(staging, entry.FullName));
                    if (!destPath.StartsWith(stagingFull, StringComparison.OrdinalIgnoreCase)) {
                        throw new InvalidDataException($"Unsafe file entry in package: {entry.FullName}");
                    }
                    string? parent = Path.GetDirectoryName(destPath);
                    if (!string.IsNullOrEmpty(parent)) {
                        Directory.CreateDirectory(parent);
                    }
                    entry.ExtractToFile(destPath, overwrite: true);
                }

                // Atomic replace with backup rollback if target already exists.
                if (Directory.Exists(destination)) {
                    backup = Path.Combine(libraryDir, $".backup-{Guid.NewGuid():N}");
                    Directory.Move(destination, backup);
                }
                Directory.Move(staging, destination);
                if (backup != null && Directory.Exists(backup)) {
                    try { Directory.Delete(backup, recursive: true); } catch (Exception ex) { Log.Warning(ex, $"Could not clean up backup {backup}"); }
                }
                Log.Information($"Installed SynthV {(isFlat ? "Flat" : "voice")} package \"{safeName}\" to {destination}");
                return new SynthVInstallResult(safeName, destination, isFlat);
            } catch {
                if (backup != null && Directory.Exists(backup) && !Directory.Exists(destination)) {
                    try { Directory.Move(backup, destination); } catch { /* best-effort rollback */ }
                }
                if (Directory.Exists(staging)) {
                    try { Directory.Delete(staging, recursive: true); } catch { /* best-effort cleanup */ }
                }
                throw;
            }
        }

        /// <summary>
        /// Computes the byte offset where the embedded ZIP begins.
        /// `.svpk` prepends an envelope header whose length is omitted from ZIP directory offsets.
        /// </summary>
        public static long FindZipPrefixOffset(Stream file, string packagePath) {
            long length = file.Length;
            if (length < 22) {
                throw new InvalidDataException($"{Path.GetFileName(packagePath)} is not a valid package archive.");
            }
            // Standard ZIP files (including .sfpk) begin directly with PK\x03\x04 at offset 0.
            file.Seek(0, SeekOrigin.Begin);
            var head = new byte[4];
            if (file.Read(head, 0, 4) == 4 && BitConverter.ToUInt32(head, 0) == 0x04034B50) {
                file.Seek(0, SeekOrigin.Begin);
                return 0;
            }
            int tailLength = (int)Math.Min(length, 22 + 65_535);
            var tail = new byte[tailLength];
            file.Seek(length - tailLength, SeekOrigin.Begin);
            int read = 0;
            while (read < tailLength) {
                int n = file.Read(tail, read, tailLength - read);
                if (n <= 0) break;
                read += n;
            }
            int end = -1;
            for (int i = read - 22; i >= 0; i--) {
                if (BitConverter.ToUInt32(tail, i) == EndOfCentralDirSignature) {
                    end = i;
                    break;
                }
            }
            if (end < 0) {
                throw new InvalidDataException($"{Path.GetFileName(packagePath)} is not a valid package archive (missing ZIP directory).");
            }
            uint cdSize = BitConverter.ToUInt32(tail, end + 12);
            uint cdOffset = BitConverter.ToUInt32(tail, end + 16);
            long endOffset = length - tailLength + end;
            long prefix = endOffset - cdSize - cdOffset;
            if (prefix < 0) {
                throw new InvalidDataException($"{Path.GetFileName(packagePath)} has an invalid ZIP offset.");
            }
            file.Seek(0, SeekOrigin.Begin);
            return prefix;
        }

        static string ReadVoiceName(ZipArchiveEntry entry) {
            using var s = entry.Open();
            using var doc = JsonDocument.Parse(s);
            var root = doc.RootElement;
            if (root.TryGetProperty("name", out var n) && n.ValueKind == JsonValueKind.String) {
                return n.GetString() ?? string.Empty;
            }
            if (root.TryGetProperty("productName", out var p) && p.ValueKind == JsonValueKind.String) {
                return p.GetString() ?? string.Empty;
            }
            return string.Empty;
        }

        static string SanitizeFolderName(string name) {
            if (string.IsNullOrWhiteSpace(name)) return string.Empty;
            var invalid = Path.GetInvalidFileNameChars();
            var cleaned = new string(name.Select(c => char.IsControl(c) || invalid.Contains(c) ? '_' : c).ToArray());
            cleaned = cleaned.Trim().TrimEnd('.').TrimEnd();
            return cleaned.StartsWith('.') ? string.Empty : cleaned;
        }

        /// <summary>Zero-copy read-only view starting at a fixed prefix offset inside an underlying seekable stream.</summary>
        private sealed class OffsetReadStream : Stream {
            readonly Stream inner;
            readonly long prefix;

            public OffsetReadStream(Stream inner, long prefix) {
                this.inner = inner;
                this.prefix = prefix;
                inner.Seek(prefix, SeekOrigin.Begin);
            }

            public override bool CanRead => true;
            public override bool CanSeek => true;
            public override bool CanWrite => false;
            public override long Length => Math.Max(0, inner.Length - prefix);
            public override long Position {
                get => Math.Max(0, inner.Position - prefix);
                set => inner.Position = prefix + Math.Max(0, value);
            }
            public override void Flush() { }
            public override int Read(byte[] buffer, int offset, int count) => inner.Read(buffer, offset, count);
            public override long Seek(long offset, SeekOrigin origin) {
                long target = origin switch {
                    SeekOrigin.Begin => prefix + offset,
                    SeekOrigin.Current => inner.Position + offset,
                    SeekOrigin.End => inner.Length + offset,
                    _ => throw new ArgumentOutOfRangeException(nameof(origin)),
                };
                if (target < prefix) target = prefix;
                return inner.Seek(target, SeekOrigin.Begin) - prefix;
            }
            public override void SetLength(long value) => throw new NotSupportedException();
            public override void Write(byte[] buffer, int offset, int count) => throw new NotSupportedException();
        }
    }
}

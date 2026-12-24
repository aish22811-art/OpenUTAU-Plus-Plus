using System;
using System.Collections.Generic;
using System.Linq;
using OpenUtau.Core.Ustx;
using Serilog;

namespace OpenUtau.Core.CeVIO {
    public static class CevioSingerLoader {
        public static IEnumerable<USinger> FindAllSingers() {
            var client = CevioHostClient.Inst;
            client.Redetect();
            if (!client.IsAvailable) {
                if (OperatingSystem.IsWindows()) {
                    Log.Information($"CeVIO backend disabled: {client.UnavailableReason}");
                }
                return Array.Empty<USinger>();
            }
            try {
                return client.ListVoices()
                    .Select(v => (USinger)new CevioSinger(v))
                    .ToList();
            } catch (Exception e) {
                Log.Error(e, "Failed to list CeVIO voices.");
                return Array.Empty<USinger>();
            }
        }
    }
}

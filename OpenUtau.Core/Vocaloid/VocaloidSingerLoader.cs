using System;
using System.Collections.Generic;
using System.Linq;
using OpenUtau.Core.Ustx;
using Serilog;

namespace OpenUtau.Core.Vocaloid {
    public static class VocaloidSingerLoader {
        public static IEnumerable<USinger> FindAllSingers() {
            var client = VocaloidHostClient.Inst;
            if (!client.IsAvailable) {
                if (OperatingSystem.IsWindows()) {
                    Log.Information($"VOCALOID backend disabled: {client.UnavailableReason}");
                }
                return Array.Empty<USinger>();
            }
            try {
                return client.ListBanks(includeAi: false)
                    // STN banks (VOCALOID3/4/5) only; AI banks are not supported yet.
                    .Where(b => !b.Ai && b.AvailableInSequence && b.Synthesizable)
                    .Select(b => (USinger)new VocaloidSinger(b))
                    .ToList();
            } catch (Exception e) {
                Log.Error(e, "Failed to list VOCALOID voicebanks.");
                return Array.Empty<USinger>();
            }
        }
    }
}

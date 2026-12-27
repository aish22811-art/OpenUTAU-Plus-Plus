using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.RegularExpressions;

namespace OpenUtau.Core.Breaths {
    /// <summary>Decides where breaths go. Plain logic, no project types.</summary>
    public static class BreathPlanner {
        // Silence kept between a breath and the singing on either side.
        const double PaddingMs = 20;

        // A bare "br" is a consonant cluster in some English banks, so "br" needs a number.
        static readonly Regex breathAlias = new Regex(
            @"^(breath|inhale|br\s?\d+|息|吸|ブレス)[\s_\-]*\d*(\s*_?[A-G]#?\d)?$",
            RegexOptions.IgnoreCase);

        public static bool IsBreathAlias(string alias) => breathAlias.IsMatch((alias ?? string.Empty).Trim());

        /// <param name="sung">Start and end of every sung note, in ms.</param>
        /// <param name="lengths">Length of each available breath, in ms.</param>
        /// <returns>Where to put which breath. Each one ends just before the next phrase.</returns>
        public static List<(double startMs, int breath)> Plan(
                IEnumerable<(double start, double end)> sung, IReadOnlyList<double> lengths,
                double minGapMs, Random random) {
            var result = new List<(double, int)>();
            var recent = new Queue<int>();
            double previousEnd = 0;
            bool first = true;
            foreach (var (start, end) in sung.OrderBy(n => n.start)) {
                double gap = start - previousEnd;
                // Before the first note there is no gap to measure, only room.
                if (first || gap >= minGapMs) {
                    double room = gap - 2 * PaddingMs;
                    var fitting = Enumerable.Range(0, lengths.Count)
                        .Where(i => lengths[i] <= room).ToList();
                    var fresh = fitting.Where(i => !recent.Contains(i)).ToList();
                    var pool = fresh.Count > 0 ? fresh : fitting;
                    if (pool.Count > 0) {
                        int pick = pool[random.Next(pool.Count)];
                        result.Add((start - PaddingMs - lengths[pick], pick));
                        recent.Enqueue(pick);
                        if (recent.Count > 5) {
                            recent.Dequeue();
                        }
                    }
                }
                first = false;
                previousEnd = Math.Max(previousEnd, end);
            }
            return result;
        }
    }
}

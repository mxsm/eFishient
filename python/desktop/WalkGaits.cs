using System;

namespace EFishientDesktop
{
    // The list card and roaming window share one bag for the lifetime of a session.
    internal sealed class WalkGaits
    {
        private readonly Random random = new Random(Guid.NewGuid().GetHashCode());
        private readonly string[] bag = { "working", "walk_patrol", "walk_brisk", "walk_scout" };
        private int remaining;
        private string current;
        private bool walking;

        internal string Current {
            get {
                if (walking) return current;
                if (remaining == 0) {
                    for (int i = bag.Length - 1; i > 0; --i) Swap(i, random.Next(i + 1));
                    remaining = bag.Length;
                    if (bag[remaining - 1] == current) Swap(remaining - 1, random.Next(remaining - 1));
                }
                current = bag[--remaining];
                walking = true;
                return current;
            }
        }

        private void Swap(int a, int b)
        {
            string previous = bag[a];
            bag[a] = bag[b];
            bag[b] = previous;
        }

        internal void EndWalk() { walking = false; }
    }
}

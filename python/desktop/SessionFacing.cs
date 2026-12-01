namespace EFishientDesktop
{
    // Shared by the list card and any desktop window for the same session.
    internal sealed class SessionFacing
    {
        internal readonly uint Seed;
        internal int Direction { get; private set; }

        internal SessionFacing(string sessionId)
        {
            Seed = Hash(sessionId);
            Direction = string.IsNullOrEmpty(sessionId) || (Seed & 1) == 0 ? 1 : -1;
        }

        internal static uint Hash(string id)
        {
            uint hash = 2166136261;
            foreach (char ch in id ?? "") hash = unchecked((hash ^ ch) * 16777619);
            return hash;
        }

        internal void Remember(int direction) { Direction = direction < 0 ? -1 : 1; }
    }
}

using System;

namespace ChickenRun
{
    /// <summary>
    /// Static catalog of maps for the Chicken Gun port.
    /// The original game spawns on maps (no procedural generation), so this
    /// catalog replaces the same flow: MainMenu -> Map -> (companion spawns on the map).
    /// Scene names must match the scenes in the project's Build pipeline.
    /// </summary>
    public static class MapCatalog
    {
        public readonly struct MapEntry
        {
            public readonly string Id;
            public readonly string DisplayName;

            public MapEntry(string id, string displayName)
            {
                Id = id;
                DisplayName = displayName;
            }

            public override string ToString() => DisplayName;
        }

        /// <summary>Maps in the original game (Chicken Gun 1.2.6 source).</summary>
        public static readonly MapEntry[] Maps = new[]
        {
            new MapEntry("MainMenu",   "Main Menu"),
            new MapEntry("ChaloHouse", "Chalo House"),
            new MapEntry("Dungeons",   "Dungeons"),
            new MapEntry("Dust2",      "Dust 2"),
            new MapEntry("House",      "House"),
            new MapEntry("Lava",       "Lava"),
            new MapEntry("RaceTrack1", "Race Track 1"),
            new MapEntry("SmallTown",  "Small Town"),
            new MapEntry("Proto07",    "Proto 07"),
        };

        public static int Count => Maps.Length;

        public static MapEntry ByIndex(int index) => Maps[IndexClamp(index)];

        public static MapEntry ById(string id)
        {
            for (int i = 0; i < Maps.Length; i++)
                if (string.Equals(Maps[i].Id, id, StringComparison.OrdinalIgnoreCase))
                    return Maps[i];
            return default;
        }

        public static bool TryFindById(string id, out MapEntry entry)
        {
            entry = ById(id);
            return !string.IsNullOrEmpty(entry.Id);
        }

        static int IndexClamp(int index)
        {
            if (index < 0) return 0;
            if (index >= Maps.Length) return Maps.Length - 1;
            return index;
        }
    }
}

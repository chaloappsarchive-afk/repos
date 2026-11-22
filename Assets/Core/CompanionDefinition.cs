using System;

namespace ChickenRun
{
    /// <summary>
    /// Data for a neutral companion character (chick).
    /// Friendly, all-ages content only — dialogue and gifts are friendly.
    /// </summary>
    public sealed class CompanionDefinition
    {
        public string Id;
        public string DisplayName;
        public string Role;
        public string Description;
        public string[] Dialogues;
        public string GiftName;
        public string GiftDescription;

        public CompanionDefinition(
            string id,
            string displayName,
            string role,
            string description,
            string[] dialogues,
            string giftName,
            string giftDescription)
        {
            Id = id;
            DisplayName = displayName;
            Role = role;
            Description = description;
            Dialogues = dialogues ?? new string[0];
            GiftName = giftName;
            GiftDescription = giftDescription;
        }
    }

    public static class CompanionPresets
    {
        /// <summary>Helpful chick NPC.</summary>
        public static readonly CompanionDefinition Robin = new CompanionDefinition(
            id: "robin",
            displayName: "Robin",
            role: "helper chick",
            description: "Small helpful chick buddy.",
            dialogues: new[]
            {
                "Hey! I'm Robin. Nice to meet you!",
                "Want to find a quiet spot or just hang out?",
                "I can follow you on the maps and give you tips.",
            },
            giftName: "Cracker",
            giftDescription: "A little chick cracker — tasty snack bonus."),

        /// <summary>Wandering chick NPC.</summary>
        public static readonly CompanionDefinition Aster = new CompanionDefinition(
            id: "aster",
            displayName: "Aster",
            role: "wandering chick",
            description: "Friendly chick roaming the map.",
            dialogues: new[]
            {
                "Yo. I'm Aster. Been walking the map a long time.",
                "The tracks here are pretty interesting.",
                "Want to wander together?",
            },
            giftName: "Glow Berry",
            giftDescription: "A glowing berry — warm light and a small boost.");

        static readonly System.Collections.Generic.Dictionary<string, CompanionDefinition> ById =
            new System.Collections.Generic.Dictionary<string, CompanionDefinition>(
                System.StringComparer.OrdinalIgnoreCase)
        {
            { "robin", Robin },
            { "aster", Aster },
        };

        public static bool TryGet(string id, out CompanionDefinition definition)
        {
            if (!string.IsNullOrEmpty(id) && ById.TryGetValue(id, out definition))
                return true;
            definition = null;
            return false;
        }

        public static CompanionDefinition[] All => new[] { Robin, Aster };
    }
}

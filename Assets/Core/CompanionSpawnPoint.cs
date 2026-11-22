using UnityEngine;

namespace ChickenRun
{
    /// <summary>
    /// Anchor on a map where a companion will spawn.
    /// Place a GameObject with this component into a map scene;
    /// the spawner will read all of them on scene start.
    /// </summary>
    public class CompanionSpawnPoint : MonoBehaviour
    {
        [Header("Companion")]
        [Tooltip("Companion id (e.g. robin or aster).")]
        public string CompanionId = "robin";

        [Tooltip("Allow the spawner to spawn a companion at this point.")]
        public bool Enabled = true;

        // Position is read from this object's transform — no procedural spawn.
        public Vector3 SpawnPosition => transform.position;
        public Quaternion SpawnRotation => transform.rotation;

        public void Reset()
        {
            CompanionId = "robin";
            Enabled = true;
        }

        private void OnValidate()
        {
            // Keep edits simple; no procedural defaults at runtime.
        }
    }
}

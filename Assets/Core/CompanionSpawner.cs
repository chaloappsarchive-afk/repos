using System.Collections.Generic;
using UnityEngine;
using UnityEngine.SceneManagement;

namespace ChickenRun
{
    /// <summary>
    /// Companion spawner. Scene-scoped singleton:
    ///  - survives across map transitions (DontDestroyOnLoad),
    ///  - scans the active scene for CompanionSpawnPoint anchors when a scene loads,
    ///  - creates companions at those anchors (no world generation, no procedural placement).
    /// </summary>
    public class CompanionSpawner : MonoBehaviour
    {
        static CompanionSpawner active;
        static readonly List<GameObject> spawned = new List<GameObject>();

        void Awake()
        {
            if (active != null)
            {
                Destroy(gameObject);
                return;
            }

            active = this;
            DontDestroyOnLoad(gameObject);
        }

        void OnEnable()
        {
            SceneManager.sceneLoaded += OnSceneLoaded;
        }

        void OnDisable()
        {
            SceneManager.sceneLoaded -= OnSceneLoaded;
        }

        void OnDestroy()
        {
            if (active == this) active = null;
            DestroySpawned();
        }

        void DestroySpawned()
        {
            for (int i = spawned.Count - 1; i >= 0; i--)
            {
                var go = spawned[i];
                if (go != null) Destroy(go);
            }
            spawned.Clear();
        }

        /// <summary>Auto-ensure the spawner exists once the first scene is loaded.</summary>
        [RuntimeInitializeOnLoadMethod(RuntimeInitializeLoadType.AfterSceneLoad)]
        static void AutoBootstrap()
        {
            EnsureActiveInstance();
        }

        public static CompanionSpawner EnsureActiveInstance()
        {
            if (active != null) return active;

            var go = new GameObject("CompanionSpawner");
            var spawner = go.AddComponent<CompanionSpawner>();
            return spawner;
        }

        void OnSceneLoaded(Scene scene, LoadSceneMode mode)
        {
            // spawn synchronously for stability
            SpawnAll(scene);
        }

        /// <summary>Spawns companions from every enabled anchor in the given scene.</summary>
        public void SpawnAll(Scene scene)
        {
            DestroySpawned();

            var roots = scene.GetRootGameObjects();
            for (int i = 0; i < roots.Length; i++)
            {
                var anchors = roots[i].GetComponentsInChildren<CompanionSpawnPoint>(true);
                for (int j = 0; j < anchors.Length; j++)
                {
                    var anchor = anchors[j];
                    if (anchor == null) continue;
                    if (!anchor.Enabled) continue;
                    if (!CompanionPresets.TryGet(anchor.CompanionId, out var def))
                    {
                        Debug.LogWarning("CompanionSpawner: unknown companion id \"" + anchor.CompanionId + "\" at " + anchor.name);
                        continue;
                    }

                    var go = CreateCompanion(def, anchor.SpawnPosition, anchor.SpawnRotation);
                    spawned.Add(go);
                }
            }
        }

        GameObject CreateCompanion(CompanionDefinition def, Vector3 position, Quaternion rotation)
        {
            var go = new GameObject("Companion_" + def.Id);
            go.transform.position = position;
            go.transform.rotation = rotation;

            var companion = go.AddComponent<Companion>();
            companion.Initialize(def);

            // small visual: neutral cube body + name label
            Color bodyColor = def.Id == "robin"
                ? new Color(0.92f, 0.55f, 0.25f)   // warm chick
                : new Color(0.45f, 0.72f, 0.92f);  // cool chick
            companion.BuildVisual(bodyColor);

            return go;
        }
    }
}

using UnityEngine;
using UnityEngine.UI;

namespace ChickenRun
{
    /// <summary>
    /// A neutral companion chick placed on a map.
    /// Interactions: proximity → talk (dialogue) → give a gift.
    /// All-ages friendly content — dialogue and gifts are friendly and neutral.
    /// </summary>
    public class Companion : MonoBehaviour
    {
        public CompanionDefinition Definition;
        public bool GiftGiven;

        float baseY;
        float bobPhase;
        float nextPlayerCheckTime;
        Transform player;
        const float InteractRadius = 3.5f;

        public void Initialize(CompanionDefinition definition)
        {
            Definition = definition;
            baseY = transform.position.y;
            bobPhase = Random.value * Mathf.PI * 2f;
        }

        void Start()
{
            if (Definition == null)
            {
                Debug.LogWarning("Companion: missing definition in " + name);
                return;
            }
            baseY = transform.position.y;
        }

        void Update()
        {
            if (Definition == null) return;

            // gentle idle bobbing (no world generation)
            var pos = transform.position;
            pos.y = baseY + Mathf.Sin(Time.time * 2.2f + bobPhase) * 0.12f;
            transform.position = pos;

            if (Time.time >= nextPlayerCheckTime)
            {
                player = TryFindLocalPlayer();
                nextPlayerCheckTime = Time.time + 0.4f;
            }

            if (player == null) return;
            if (Vector3.Distance(transform.position, player.position) > InteractRadius) return;

            if (Input.GetKeyDown(KeyCode.E))
                TalkToCompanion();

            if (Input.GetKeyDown(KeyCode.F))
                GiftToCompanion();
        }

        Transform TryFindLocalPlayer()
        {
            var tagged = GameObject.FindWithTag("Player");
            if (tagged != null) return tagged.transform;
            if (Camera.main != null) return Camera.main.transform;
            return null;
        }

        void TalkToCompanion()
        {
            if (Definition.Dialogues == null || Definition.Dialogues.Length == 0)
            {
                DialogueUI.Show(Definition.DisplayName, new[] { "…" });
                return;
            }

            var shown = new System.Collections.Generic.List<string>(Definition.Dialogues);
            DialogueUI.Show(Definition.DisplayName, shown);
        }

        void GiftToCompanion()
        {
            if (GiftGiven)
            {
                DialogueUI.Show(Definition.DisplayName, new[]
                {
                    "You already gave " + Definition.DisplayName + " " + Definition.GiftName + ".",
                    "Try talking to me instead!"
                });
                return;
            }

            GiftGiven = true;

            var lines = new[]
            {
                "You gave " + Definition.DisplayName + " the " + Definition.GiftName + "!",
                Definition.GiftDescription,
                "A small boost for you — thanks!"
            };
            DialogueUI.Show(Definition.DisplayName, lines);
        }

        // ---- visuals ----

        /// <summary>
        /// Creates a simple runtime cube body + name label. No assets required.
        /// </summary>
        public void BuildVisual(Color bodyColor)
        {
            // body
            var body = GameObject.CreatePrimitive(PrimitiveType.Cube);
            body.name = Definition.Id + "_body";
            body.transform.SetParent(transform, false);
            body.transform.localPosition = new Vector3(0, 0.55f, 0);
            body.transform.localScale = new Vector3(0.45f, 0.55f, 0.45f);
            var collider = body.GetComponent<Collider>();
            if (collider != null) collider.isTrigger = true;

            var renderer = body.GetComponent<Renderer>();
            if (renderer != null && renderer.material != null)
            {
                var mat = new Material(renderer.material);
                mat.color = bodyColor;
                renderer.material = mat;
            }

            // floating name label (world-space canvas)
            var label = new GameObject("NameLabel", typeof(RectTransform), typeof(Canvas), typeof(CanvasScaler), typeof(Text));
            label.transform.SetParent(transform, false);
            label.transform.localPosition = new Vector3(0, 1.45f, 0);
            label.transform.localScale = new Vector3(0.0065f, 0.0065f, 1f);

            var canvas = label.GetComponent<Canvas>();
            canvas.renderMode = RenderMode.WorldSpace;
            canvas.sortingOrder = 100;
            canvas.planeDistance = 1.5f;

            var scaler = label.GetComponent<CanvasScaler>();
            scaler.uiScaleMode = CanvasScaler.ScaleMode.ConstantPixelSize;
            scaler.referenceResolution = new Vector2(200, 60);

            var rect = label.GetComponent<RectTransform>();
            rect.sizeDelta = new Vector2(200, 60);

            var text = label.GetComponent<Text>();
            text.font = Resources.GetBuiltinResource<Font>("Arial.ttf");
            text.text = Definition.DisplayName;
            text.fontSize = 32;
            text.alignment = TextAnchor.MiddleCenter;
            text.color = Color.white;

            // label background
            var bg = new GameObject("Background", typeof(RectTransform), typeof(Image));
            bg.transform.SetParent(label.transform, false);
            var bgRT = bg.GetComponent<RectTransform>();
            bgRT.anchorMin = Vector2.zero; bgRT.anchorMax = Vector2.one;
            bgRT.offsetMin = Vector2.zero; bgRT.offsetMax = Vector2.zero;
            bg.GetComponent<Image>().color = new Color(0, 0, 0, 0.45f);
            bg.transform.SetAsFirstSibling();
        }
    }
}

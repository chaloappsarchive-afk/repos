using System;
using System.Collections.Generic;
using UnityEngine;
using UnityEngine.UI;

namespace ChickenRun
{
    /// <summary>
    /// Runtime dialogue window. Creates itself on first use — no scene wiring required.
    /// Uses the built-in font and uGUI — purely text UI, no external assets needed.
    /// </summary>
    public static class DialogueUI
    {
        static bool built;

        static Font builtinFont;
        static Canvas canvas;
        static Text titleText;
        static Text bodyText;
        static Button nextButton;
        static Button closeButton;
        static GameObject root;

        static readonly List<string> lines = new List<string>();
        static int lineIndex = 0;
        static Action onClose;

        public static void Show(string title, IEnumerable<string> dialogueLines, Action onClose = null)
        {
            EnsureBuilt();
            lines.Clear();
            foreach (var line in dialogueLines) lines.Add(line);
            lineIndex = 0;
            onClose = onClose;
            if (titleText != null) titleText.text = title ?? string.Empty;
            root.SetActive(true);
            Refresh();
        }

        public static void Close()
        {
            if (root == null) return;
            root.SetActive(false);
            lines.Clear();
            var cb = onClose;
            onClose = null;
            if (cb != null) cb();
        }

        static void EnsureBuilt()
        {
            if (built) return;
            built = true;

            builtinFont = Resources.GetBuiltinResource<Font>("Arial.ttf");

            root = new GameObject("RuntimeDialogue");
            UnityEngine.Object.DontDestroyOnLoad(root);

            canvas = root.AddComponent<Canvas>();
            canvas.renderMode = RenderMode.ScreenSpaceOverlay;
            canvas.sortingOrder = 1000;

            var scaler = root.AddComponent<CanvasScaler>();
            scaler.uiScaleMode = CanvasScaler.ScaleMode.ScaleWithScreenSize;
            scaler.referenceResolution = new Vector2(1920, 1080);

            // full-screen dim
            var dimGo = new GameObject("Dim", typeof(RectTransform), typeof(Image));
            dimGo.transform.SetParent(root.transform, false);
            var dimRT = dimGo.GetComponent<RectTransform>();
            dimRT.anchorMin = Vector2.zero; dimRT.anchorMax = Vector2.one;
            dimRT.offsetMin = Vector2.zero; dimRT.offsetMax = Vector2.zero;
            var dimImg = dimGo.GetComponent<Image>();
            dimImg.color = new Color(0f, 0f, 0f, 0.45f);

            // panel
            var panel = new GameObject("Panel", typeof(RectTransform), typeof(Image));
            panel.transform.SetParent(root.transform, false);
            var panelRT = panel.GetComponent<RectTransform>();
            panelRT.anchorMin = new Vector2(0.5f, 0.5f);
            panelRT.anchorMax = new Vector2(0.5f, 0.5f);
            panelRT.pivot = new Vector2(0.5f, 0.5f);
            panelRT.anchoredPosition = Vector2.zero;
            panelRT.sizeDelta = new Vector2(860, 400);
            var panelImg = panel.GetComponent<Image>();
            panelImg.color = new Color(0.11f, 0.11f, 0.13f, 0.97f);

            // title
            var titleGo = new GameObject("Title", typeof(RectTransform), typeof(Text));
            titleGo.transform.SetParent(panel.transform, false);
            var titleRT = titleGo.GetComponent<RectTransform>();
            titleRT.anchorMin = new Vector2(0.04f, 0.72f);
            titleRT.anchorMax = new Vector2(0.96f, 0.92f);
            titleRT.offsetMin = Vector2.zero; titleRT.offsetMax = Vector2.zero;
            titleText = titleGo.GetComponent<Text>();
            Configure(titleText, 30, FontStyle.Bold, new Color(1f, 0.9f, 0.45f), TextAnchor.UpperCenter);

            // body
            var bodyGo = new GameObject("Body", typeof(RectTransform), typeof(Text));
            bodyGo.transform.SetParent(panel.transform, false);
            var bodyRT = bodyGo.GetComponent<RectTransform>();
            bodyRT.anchorMin = new Vector2(0.04f, 0.22f);
            bodyRT.anchorMax = new Vector2(0.96f, 0.68f);
            bodyRT.offsetMin = Vector2.zero; bodyRT.offsetMax = Vector2.zero;
            bodyText = bodyGo.GetComponent<Text>();
            Configure(bodyText, 26, FontStyle.Normal, Color.white, TextAnchor.UpperLeft);
            bodyText.alignment = TextAnchor.UpperLeft;

            // buttons
            nextButton = CreateButton(panel.transform, "Next", new Vector2(0.36f, 0.08f), new Vector2(0.62f, 0.08f), new Vector2(310, 56));
            nextButton.onClick.AddListener(OnNext);

            closeButton = CreateButton(panel.transform, "Close", new Vector2(0.64f, 0.08f), new Vector2(0.92f, 0.08f), new Vector2(190, 56));
            closeButton.onClick.AddListener(Close);

            root.SetActive(false);
        }

        static void Configure(Text text, int size, FontStyle style, Color color, TextAnchor anchor)
        {
            text.font = builtinFont;
            text.fontSize = size;
            text.fontStyle = style;
            text.color = color;
            text.alignment = anchor;
            text.supportRichText = false;
        }

        static Button CreateButton(Transform parent, string label, Vector2 anchorMin, Vector2 anchorMax, Vector2 size)
        {
            var go = new GameObject(label + "Button", typeof(RectTransform), typeof(Image), typeof(Button));
            go.transform.SetParent(parent, false);
            var rt = go.GetComponent<RectTransform>();
            rt.anchorMin = anchorMin;
            rt.anchorMax = anchorMax;
            rt.offsetMin = Vector2.zero;
            rt.offsetMax = Vector2.zero;
            rt.sizeDelta = size;

            var image = go.GetComponent<Image>();
            image.color = new Color(0.20f, 0.70f, 0.42f, 1f);

            var text = new GameObject("Label", typeof(RectTransform), typeof(Text)).GetComponent<Text>();
            text.transform.SetParent(go.transform, false);
            var textRT = text.GetComponent<RectTransform>();
            textRT.anchorMin = Vector2.zero; textRT.anchorMax = Vector2.one;
            textRT.offsetMin = new Vector2(8, 0); textRT.offsetMax = new Vector2(-8, 0);
            Configure(text, 22, FontStyle.Bold, Color.white, TextAnchor.MiddleCenter);

            return go.GetComponent<Button>();
        }

        static void OnNext()
        {
            lineIndex++;
            if (lineIndex >= lines.Count) { Close(); return; }
            Refresh();
        }

        static void Refresh()
        {
            if (bodyText == null) return;
            bodyText.text = lineIndex < lines.Count ? lines[lineIndex] : string.Empty;
            // last line hides "Next" — Close does the final action.
            nextButton.gameObject.SetActive(lineIndex < lines.Count - 1);
        }
    }
}

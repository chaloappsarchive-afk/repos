using UnityEditor;
using UnityEngine;
using UnityEngine.Rendering;

namespace ChickenGun.EditorTools
{
    /// <summary>
    /// One-click URP setup for the vendored built-in-pipeline project.
    /// Menu: Tools/Chicken Gun/Setup URP Pipeline Asset
    /// Creates a UniversalRendererData + UniversalRenderPipelineAsset under
    /// Assets/Rendering and assigns them to Graphics & every Quality level.
    /// </summary>
    public static class URPSetup
    {
        const string Folder = "Assets/Rendering";
        const string RendererPath = Folder + "/URP-UniversalRenderer.asset";
        const string PipelinePath = Folder + "/URP-PipelineAsset.asset";

        [MenuItem("Tools/Chicken Gun/Setup URP Pipeline Asset")]
        public static void Setup()
        {
            try
            {
                if (!AssetDatabase.IsValidFolder(Folder))
                    AssetDatabase.CreateFolder("Assets", "Rendering");

                var rendererData = AssetDatabase.LoadAssetAtPath<UniversalRendererData>(RendererPath);
                if (rendererData == null)
                {
                    rendererData = ScriptableObject.CreateInstance<UniversalRendererData>();
                    AssetDatabase.CreateAsset(rendererData, RendererPath);
                }

                var pipelineAsset = AssetDatabase.LoadAssetAtPath<UniversalRenderPipelineAsset>(PipelinePath);
                if (pipelineAsset == null)
                {
                    pipelineAsset = UniversalRenderPipelineAsset.Create(rendererData);
                    if (pipelineAsset == null)
                    {
                        Debug.LogError("[URPSetup] UniversalRenderPipelineAsset.Create returned null — create the asset via Assets > Create > Rendering > URP Asset (with Universal Renderer).");
                        return;
                    }
                    AssetDatabase.CreateAsset(pipelineAsset, PipelinePath);
                }

                GraphicsSettings.defaultRenderPipeline = pipelineAsset;

                int previous = QualitySettings.GetQualityLevel();
                for (int i = 0; i < QualitySettings.count; i++)
                {
                    QualitySettings.SetQualityLevel(i, false);
                    QualitySettings.renderPipeline = pipelineAsset;
                }
                QualitySettings.SetQualityLevel(previous, false);

                AssetDatabase.SaveAssets();
                Debug.Log("[URPSetup] Done. URP assets: " + RendererPath + " / " + PipelinePath +
                          ". Next: Tools > Chicken Gun > Upgrade built-in materials to URP (optional).");
            }
            catch (System.Exception e)
            {
                Debug.LogError("[URPSetup] Failed: " + e + "\n" +
                               "Fallback: create the URP asset via Assets > Create > Rendering > URP Asset (with Universal Renderer), then set Project Settings > Graphics and Quality > Render Pipeline Asset.");
            }
        }

        [MenuItem("Tools/Chicken Gun/Upgrade built-in materials to URP (optional)")]
        public static void UpgradeMaterials()
        {
            // Built-in URP upgrader entry point (valid in URP 14 / Unity 2022).
            bool ok = EditorApplication.ExecuteMenuItem("Edit/Render Pipeline/Universal Render Pipeline/Upgrade Project Materials to URP Materials");
            if (!ok)
                Debug.LogWarning("[URPSetup] Upgrade menu item not found — use the Render Pipeline Converter window: Window > Rendering > Render Pipeline Converter.");
        }
    }
}

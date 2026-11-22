using System;
using System.Collections;
using UnityEngine;

public class NetworkManager : MonoBehaviour
{
	[SerializeField]
	private string configsUrl;

	public static Action<string> ConfigsLoaded;

	private IEnumerator Start()
	{
		using (UnityEngine.Networking.UnityWebRequest request = UnityEngine.Networking.UnityWebRequest.Get(configsUrl))
		yield return request.SendWebRequest();
		
		if (request.result == UnityEngine.Networking.UnityWebRequest.Result.Success && ConfigsLoaded != null)
		{
			ConfigsLoaded(request.downloadHandler.text);
		}
	}
}

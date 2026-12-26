export const chooserBridge = "http://127.0.0.1:8795";

// A missing/starting chooser must not hide Exit on a configured local host.
// Keep the legacy bridge probe for installations without /api/app metadata.
export async function probeExitAvailability(
  signal: AbortSignal,
  onAvailable: () => void,
  fetcher: typeof fetch = fetch,
): Promise<boolean> {
  const check = async (url: string, key: string) => {
    const response = await fetcher(url, { signal });
    if (!response.ok) return false;
    const supported = (await response.json())[key] === true;
    if (supported) onAvailable();
    return supported;
  };
  const results = await Promise.allSettled([
    check(`${chooserBridge}/status`, "exitAvailable"),
    check("/api/app", "hostControls"),
  ]);
  return results.some(
    (result) => result.status === "fulfilled" && result.value,
  );
}

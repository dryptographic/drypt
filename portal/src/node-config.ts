/**
 * Which node and which token the portal boots with.
 *
 * The desktop shell spawns its node with a per-launch bearer token and may
 * move it to a free port, so the shell's answers win over anything saved:
 * a stored token belongs to an earlier launch or to an operator's node, and
 * a saved endpoint may name a port the shell no longer uses. In a browser
 * there is no shell and the saved preferences apply.
 */

export type NodePreferences = { nodeEndpoint: string };

/** The shell, keychain and storage calls the decision needs. */
export type NodeConfigDeps = {
  /** The token the shell gave the node this launch, or null. */
  launchToken: () => Promise<string | null>;
  /** The shell's settings for this launch, or null outside the desktop app. */
  shellSettings: () => Promise<{ node_endpoint: string } | null>;
  /** Whether the app runs inside the desktop shell. */
  isDesktop: () => boolean;
  /** A token saved in the keychain by an earlier launch or by Settings. */
  storedToken: () => Promise<string | null>;
  /** Saves a migrated legacy token in the keychain; false if it refused. */
  storeToken: (token: string) => Promise<boolean>;
  /** A token left in localStorage by an older build, removed as it is read. */
  legacyToken: () => string;
  setAuthToken: (token: string) => void;
  setEndpoint: (endpoint: string) => void;
};

/** What was applied, for callers that report or test the result. */
export type NodeConfig = {
  /** The endpoint set from the shell or preferences; null keeps the build default. */
  endpoint: string | null;
  /** The token set for this session; null when none applied. */
  token: string | null;
};

/** Applies the node endpoint and bearer token for this launch. */
export async function configureNode(
  deps: NodeConfigDeps,
  preferences: NodePreferences,
): Promise<NodeConfig> {
  let launchToken: string | null = null;
  try {
    launchToken = await deps.launchToken();
    if (launchToken !== null) deps.setAuthToken(launchToken);
  } catch (error) {
    console.error("drypt: node token", error);
  }

  let endpoint: string | null = null;
  const settings = await deps.shellSettings();
  if (settings) {
    deps.setEndpoint(settings.node_endpoint);
    endpoint = settings.node_endpoint;
  } else if (preferences.nodeEndpoint) {
    deps.setEndpoint(preferences.nodeEndpoint);
    endpoint = preferences.nodeEndpoint;
  }

  // A token saved by an older build leaves localStorage here: the desktop
  // moves it to the keychain, the browser keeps it for this session only.
  const legacyToken = deps.legacyToken();
  let token: string | null = launchToken;
  if (deps.isDesktop()) {
    // The stored token is the answer only when the shell did not start the
    // node (a reused or remote node needs whatever the user configured).
    if (launchToken === null) {
      const stored = await deps.storedToken();
      if (stored) {
        deps.setAuthToken(stored);
        token = stored;
      } else if (legacyToken && (await deps.storeToken(legacyToken))) {
        deps.setAuthToken(legacyToken);
        token = legacyToken;
      }
    }
  } else if (legacyToken) {
    deps.setAuthToken(legacyToken);
    token = legacyToken;
  }
  return { endpoint, token };
}

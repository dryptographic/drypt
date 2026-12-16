/**
 * A resolve hook for the screen tests.
 *
 * The portal's sources import each other without extensions ("../format"),
 * which Vite resolves and Node's ESM loader does not. This hook retries a
 * failed relative import with `.ts` appended, so a test can mount a screen
 * unchanged. Test-only: nothing here ships in the portal.
 */

import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";

export async function resolve(specifier, context, nextResolve) {
  try {
    return await nextResolve(specifier, context);
  } catch (error) {
    const extensionless = specifier.startsWith(".") && !/\.[a-z]+$/i.test(specifier);
    if (!extensionless || !context.parentURL) throw error;
    const candidate = new URL(`${specifier}.ts`, context.parentURL);
    if (!existsSync(fileURLToPath(candidate))) throw error;
    return nextResolve(candidate.href, context);
  }
}

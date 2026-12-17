const WAD = 10n ** 18n;
const MAX_WAD = (1n << 128n) - 1n;

export function formatWad(value: string | bigint): string {
  const wad = typeof value === "bigint" ? value : BigInt(value);
  const whole = wad / WAD;
  const fraction = wad % WAD;
  return fraction === 0n
    ? whole.toString()
    : `${whole}.${fraction.toString().padStart(18, "0").replace(/0+$/, "")}`;
}

export function parseWad(text: string): string | null {
  const trimmed = text.trim();
  if (!/^\d+(\.\d{1,18})?$/.test(trimmed)) return null;
  const [whole, fraction = ""] = trimmed.split(".");
  const wad = BigInt(whole) * WAD + BigInt(fraction.padEnd(18, "0"));
  return wad <= MAX_WAD ? wad.toString() : null;
}

/**
 * An integer base-unit amount in an asset's own decimals: `1234567` at six
 * decimals is `1.234567`. Trailing zeros are dropped, never the leading ones.
 */
export function formatUnits(value: string | bigint, decimals: number): string {
  const units = typeof value === "bigint" ? value : BigInt(value);
  if (decimals <= 0) return units.toString();
  const base = 10n ** BigInt(decimals);
  const whole = units / base;
  const fraction = units % base;
  return fraction === 0n
    ? whole.toString()
    : `${whole}.${fraction.toString().padStart(decimals, "0").replace(/0+$/, "")}`;
}

export function formatPercent(value: string | null): string {
  if (value === null) return "n/a";
  const basisPoints = BigInt(value) / (WAD / 10_000n);
  return `${basisPoints / 100n}.${(basisPoints % 100n).toString().padStart(2, "0")}%`;
}

export function shortHex(value: string, head = 10, tail = 6): string {
  return value.length <= head + tail + 1
    ? value
    : `${value.slice(0, head)}…${value.slice(-tail)}`;
}

/** One line for an issuance policy: none, one short key, or a count and its bar. */
export function policyLabel(policy: readonly string[], threshold: number): string {
  if (policy.length === 0) return "none";
  if (policy.length === 1) return shortHex(policy[0]);
  return `${policy.length} keys · ${threshold} needed`;
}

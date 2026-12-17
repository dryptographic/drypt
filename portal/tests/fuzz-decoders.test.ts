/**
 * Seeded mutation fuzzing for the portal's strict decoders.
 *
 * `wire.ts` and `sandbox.ts` are the untrusted boundary: a node the portal
 * does not control can answer any JSON at all, and the trust model says it
 * may answer wrongly. The fixture and shape tests pin what is accepted; this
 * suite pins what must never happen: a decoder crashing with anything but
 * its own `Malformed` error, or accepting a shape that is not canonical.
 *
 * Mutations are deterministic (splitmix64, the same PRNG as the Rust fuzz
 * suites), so a failing case is reproduced by its seed alone.
 *
 * Run with `pnpm -C portal test`.
 */

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

import {
  decodeAmmState,
  decodeAssetState,
  decodeStakingState,
  decodeVaultState,
} from "../src/sandbox.ts";
import { decodeResponse } from "../src/wire.ts";

const MASK64 = (1n << 64n) - 1n;

/** splitmix64, exact in 64 bits: the seed names the sequence. */
class Rng {
  private state: bigint;

  constructor(seed: number) {
    this.state = BigInt(seed);
  }

  next(): bigint {
    this.state = (this.state + 0x9e3779b97f4a7c15n) & MASK64;
    let z = this.state;
    z = ((z ^ (z >> 30n)) * 0xbf58476d1ce4e5b9n) & MASK64;
    z = ((z ^ (z >> 27n)) * 0x94d049bb133111ebn) & MASK64;
    return z ^ (z >> 31n);
  }

  below(n: number): number {
    return Number(this.next() % BigInt(n));
  }

  pick<T>(items: readonly T[]): T {
    return items[this.below(items.length)];
  }
}

type Decoder = (value: unknown) => unknown;
type Corpus = { name: string; decode: Decoder; value: unknown };

const fixture = JSON.parse(
  readFileSync(new URL("../../crates/drypt-rpc/tests/fixtures/wire.json", import.meta.url), "utf8"),
) as { responses: Record<string, unknown> };

const assetId = "00".repeat(32);

/** Canonical sandbox shapes: the exact JSON the handlers emit. */
const vaultState = {
  vault: { collateral: "200000000000000000000", debt: "100000000000000000000" },
  ratio: "2000000000000000000",
  pool: { stable: "50000000000000000000", collateral: "0" },
  pool_share: null,
  total_debt: "100000000000000000000",
  total_collateral: "200000000000000000000",
  price: "1000000000000000000",
  price_source: { kind: "caller" },
  event: "opened vault 1",
  error: null,
};

const ammState = {
  pools: [
    {
      pair: { a: assetId, b: "01".repeat(32) },
      venue: "00".repeat(32),
      pool: { a: "101000000000000000000", b: "99012841965602938702", shares: "100000000000000000000" },
      virtual: { a: "0", b: "0" },
      price: "980324000000000000",
    },
  ],
  quote: {
    amount_in: "1000000000000000000",
    amount_out: "980324000000000000",
    fee: "3000000000000000",
    lp_fee: "2500000000000000",
    reward_fee: "500000000000000",
    price_impact: "9970000000000000",
  },
  event: "swapped 1 A for 0.98 B",
  error: null,
};

const stakingState = {
  asset: "00".repeat(32),
  height: "720",
  account: {
    staked: "50000000000000000000",
    index: "20000000000000000",
    deposited: "1000000000000000000",
    claimed: "1000000000000000000",
  },
  stakes: [
    {
      id: "ab".repeat(32),
      amount: "50000000000000000000",
      stake_height: "0",
      earning_since: "32",
      unlock_height: "720",
      active: true,
      accrued: "0",
    },
  ],
  lanes: [
    {
      asset: "00".repeat(32),
      staked: "50000000000000000000",
      deposited: "1000000000000000000",
      claimed: "1000000000000000000",
      stakes: 1,
    },
  ],
  event: "claimed 1 · stake ababab…abab",
  error: null,
};

const assetState = {
  assets: [
    {
      id: assetId,
      name: "Drypt",
      symbol: "DRY",
      decimals: 9,
      minted: "1000000000000000000",
      policy: [assetId, "ab".repeat(32)],
      threshold: 2,
      cap: "2000000000000000000",
      remaining: "1000000000000000000",
      mint_limit: "500000000000000000",
      mark: null,
      renounced: true,
    },
  ],
  minted: {
    asset: assetId,
    amount: "1000000000000000000",
    commitment: "ab".repeat(32),
    envelope: { view_ct: "cd".repeat(32), spend_ct: "ef".repeat(32), counter: 1 },
    payload: "aa",
  },
  event: "minted 1 DRY",
  error: null,
};

function corpus(): Corpus[] {
  const entries: Corpus[] = Object.entries(fixture.responses).map(([name, value]) => ({
    name: `wire:${name}`,
    decode: decodeResponse,
    value,
  }));
  entries.push(
    { name: "vault", decode: decodeVaultState, value: vaultState },
    { name: "pool", decode: decodeAmmState, value: ammState },
    { name: "asset", decode: decodeAssetState, value: assetState },
    { name: "staking", decode: decodeStakingState, value: stakingState },
  );
  return entries;
}

/** JSON-representable junk a hostile node could put in any slot. */
function hostile(rng: Rng): unknown {
  return rng.pick<unknown>([
    null,
    true,
    false,
    0,
    -1,
    1.5,
    Number.MAX_SAFE_INTEGER + 2,
    "",
    "x",
    "00",
    "-1",
    "007",
    [],
    [null],
    [{}],
    {},
    { x: 1 },
    { status: null },
  ]);
}

/** Every object and array in the tree, so a mutation can target any depth. */
function nodes(value: unknown, found: (object | unknown[])[] = []): (object | unknown[])[] {
  if (Array.isArray(value)) {
    found.push(value);
    for (const entry of value) nodes(entry, found);
  } else if (typeof value === "object" && value !== null) {
    found.push(value);
    for (const entry of Object.values(value)) nodes(entry, found);
  }
  return found;
}

type Mutation = { kind: "removed-field" | "unknown-field" | "replaced" | "array" };

/**
 * Applies one structural mutation to a deep copy. `removed-field` and
 * `unknown-field` always break a strictly decoded shape, so the caller can
 * require rejection for them; the others may land on a still-valid value.
 */
function mutate(rng: Rng, source: unknown): { mutated: unknown; mutation: Mutation } {
  const clone = structuredClone(source) as unknown;
  const targets = nodes(clone);
  const target = rng.pick(targets);
  if (Array.isArray(target)) {
    switch (rng.below(3)) {
      case 0:
        target.push(hostile(rng));
        break;
      case 1:
        target.length = rng.below(target.length + 1);
        break;
      default:
        if (target.length > 0) target[rng.below(target.length)] = hostile(rng);
    }
    return { mutated: clone, mutation: { kind: "array" } };
  }
  const keys = Object.keys(target);
  if (keys.length === 0) {
    (target as Record<string, unknown>).zz = hostile(rng);
    return { mutated: clone, mutation: { kind: "unknown-field" } };
  }
  const key = rng.pick(keys);
  switch (rng.below(3)) {
    case 0:
      delete (target as Record<string, unknown>)[key];
      return { mutated: clone, mutation: { kind: "removed-field" } };
    case 1:
      (target as Record<string, unknown>)[`zz${key}`] = hostile(rng);
      return { mutated: clone, mutation: { kind: "unknown-field" } };
    default:
      (target as Record<string, unknown>)[key] = hostile(rng);
      return { mutated: clone, mutation: { kind: "replaced" } };
  }
}

/** The decoder's own error type, or a crash. */
function rejection(error: unknown, context: string): void {
  assert.ok(error instanceof Error, `${context}: threw a non-Error: ${String(error)}`);
  assert.ok(
    error.message.startsWith("Malformed "),
    `${context}: a decoder crashed instead of failing closed: ${error.message}`,
  );
}

test("mutated answers are either rejected cleanly or decoded canonically", () => {
  let accepted = 0;
  let rejected = 0;
  for (const entry of corpus()) {
    assert.doesNotThrow(() => entry.decode(structuredClone(entry.value)), `${entry.name} corpus entry`);
    for (let seed = 0; seed < 48; seed++) {
      const rng = new Rng(seed);
      for (let round = 0; round < 6; round++) {
        const { mutated, mutation } = mutate(rng, entry.value);
        const context = `${entry.name} seed ${seed} round ${round} (${mutation.kind})`;
        let decoded: unknown;
        try {
          decoded = entry.decode(structuredClone(mutated));
        } catch (error) {
          rejection(error, context);
          rejected++;
          continue;
        }
        accepted++;
        assert.notEqual(mutation.kind, "removed-field", `${context}: a shape missing a field was accepted`);
        assert.notEqual(mutation.kind, "unknown-field", `${context}: a shape with an unknown field was accepted`);
        // Acceptance is canonical: the decoded value is itself a valid input
        // and decodes to exactly itself (the decoder normalizes, never guesses).
        assert.deepEqual(entry.decode(structuredClone(decoded)), decoded, `${context}: not idempotent`);
      }
    }
  }
  assert.ok(rejected > 0 && accepted > 0, `vacuous fuzz: accepted ${accepted}, rejected ${rejected}`);
  assert.ok(rejected > accepted, `fuzz is too weak: accepted ${accepted}, rejected ${rejected}`);
});

test("a polluted prototype cannot change the meaning of a valid answer", () => {
  // A page can share Object.prototype with a dependency that pollutes it. The
  // decoders must read own properties only, so `{note: null}` stays a note.
  const pollution = { status: { protocol: "drypt/0" } };
  Object.assign(Object.prototype, pollution);
  try {
    assert.deepEqual(decodeResponse({ note: null }), { note: null });
    assert.deepEqual(decodeResponse({ assets: [] }), { assets: [] });
  } finally {
    for (const key of Object.keys(pollution)) delete (Object.prototype as Record<string, unknown>)[key];
  }
});

test("hostile containers are rejected, not crashed", () => {
  const cases: [string, unknown][] = [
    ["a null-prototype object", Object.create(null)],
    ["a Map", new Map()],
    ["a Date", new Date(0)],
    ["a function", () => null],
    ["a symbol", Symbol("x")],
    ["a bigint", 10n],
    ["a null-prototype status", { status: Object.create(null) }],
  ];
  for (const [name, value] of cases) {
    try {
      decodeResponse(value);
    } catch (error) {
      rejection(error, `hostile container: ${name}`);
    }
  }
});

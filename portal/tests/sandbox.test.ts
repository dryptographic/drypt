/**
 * Strict decoders for the sandbox routes.
 *
 * These shapes are served by `drypt serve` (crates/drypt-cli), not by
 * `drypt-rpc`. The golden shapes come from the Rust-rendered fixture
 * (`crates/drypt-cli/tests/fixtures/sandbox.json`); the hand-written cases
 * below stay as the rejection corpus. Regenerate the fixture after an
 * intentional shape change with
 * `DRYPT_UPDATE_SANDBOX_FIXTURE=1 cargo test -p drypt-cli --test sandbox_fixture`.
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
  decodeDirectoryState,
  decodeVaultState,
} from "../src/sandbox.ts";

/** The shapes the Rust handlers actually emitted, keyed by route and case. */
const fixture: Record<string, Record<string, unknown>> = JSON.parse(
  readFileSync(
    new URL("../../crates/drypt-cli/tests/fixtures/sandbox.json", import.meta.url),
    "utf8",
  ),
);

test("every shape the Rust handlers emit decodes unchanged", () => {
  const decoders: Record<string, (value: unknown) => unknown> = {
    vault: decodeVaultState,
    amm: decodeAmmState,
    staking: decodeStakingState,
    asset: decodeAssetState,
    directory: decodeDirectoryState,
  };
  for (const [route, cases] of Object.entries(fixture)) {
    if (route === "comment") continue;
    const decode = decoders[route];
    assert.ok(decode, `no decoder for the fixture's ${route} route`);
    for (const [name, value] of Object.entries(cases)) {
      assert.deepEqual(decode(value), value, `${route}.${name}`);
    }
  }
});

const vaultState = {
  vault: { collateral: "200000000000000000000", debt: "100000000000000000000" },
  ratio: "2000000000000000000",
  pool: { stable: "50000000000000000000", collateral: "0" },
  pool_share: { stable: "50000000000000000000", collateral: "0" },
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
      pair: {
        a: "0000000000000000000000000000000000000000000000000000000000000000",
        b: "0101010101010101010101010101010101010101010101010101010101010101",
      },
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
  event: "swapped 1 A for 0.98 B (fee 0.003: 0.0025 to the pool, 0.0005 to stakers of A)",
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

test("vault state decodes exactly the handler's shape", () => {
  assert.deepEqual(decodeVaultState(vaultState), vaultState);
});

test("vault state accepts every nullable field as null", () => {
  const empty = {
    vault: null,
    ratio: null,
    pool: { stable: "0", collateral: "0" },
    pool_share: null,
    total_debt: "0",
    total_collateral: "0",
    price: "1000000000000000000",
    price_source: { kind: "quorum", feeders: 3, at: 1766000000000 },
    event: null,
    error: null,
  };
  assert.deepEqual(decodeVaultState(empty), empty);
});

test("vault state decodes an error answer", () => {
  const refused = { ...vaultState, event: null, error: "undercollateralized" };
  assert.deepEqual(decodeVaultState(refused), refused);
});

test("pool state decodes exactly the handler's shape", () => {
  assert.deepEqual(decodeAmmState(ammState), ammState);
});

test("pool state accepts an empty exchange", () => {
  const empty = { pools: [], quote: null, event: null, error: null };
  assert.deepEqual(decodeAmmState(empty), empty);
});

test("pool state accepts a pool with no price and no quote", () => {
  const fresh = {
    ...ammState,
    pools: [{ ...ammState.pools[0], pool: { a: "0", b: "0", shares: "0" }, price: null }],
    quote: null,
    event: null,
  };
  assert.deepEqual(decodeAmmState(fresh), fresh);
});

test("staking state decodes exactly the handler's shape", () => {
  assert.deepEqual(decodeStakingState(stakingState), stakingState);
});

test("staking state accepts an empty account", () => {
  const empty = {
    asset: "00".repeat(32),
    height: "0",
    account: { staked: "0", index: "0", deposited: "0", claimed: "0" },
    stakes: [],
    lanes: [],
    event: null,
    error: null,
  };
  assert.deepEqual(decodeStakingState(empty), empty);
});

test("staking decoder rejects anything off-shape", () => {
  const stake = stakingState.stakes[0];
  const cases: [string, unknown][] = [
    ["null", null],
    ["a missing field", { ...stakingState, account: undefined }],
    ["an extra field", { ...stakingState, surprise: 1 }],
    ["stakes that are not an array", { ...stakingState, stakes: stake }],
    ["a stake with an extra field", { ...stakingState, stakes: [{ ...stake, owner: "1" }] }],
    ["a stake with a non-boolean active", { ...stakingState, stakes: [{ ...stake, active: "true" }] }],
    ["a height that is not canonical", { ...stakingState, height: "007" }],
    [
      "an account missing claimed",
      { ...stakingState, account: { staked: "0", index: "0", deposited: "0" } },
    ],
    ["lanes that are not an array", { ...stakingState, lanes: stakingState.lanes[0] }],
    [
      "a lane with an extra field",
      { ...stakingState, lanes: [{ ...stakingState.lanes[0], owner: "1" }] },
    ],
    [
      "a lane with a fractional stake count",
      { ...stakingState, lanes: [{ ...stakingState.lanes[0], stakes: "1.5" }] },
    ],
    ["an asset that is not a string", { ...stakingState, asset: 1 }],
    ["an error that is not a string", { ...stakingState, error: { message: "x" } }],
  ];
  for (const [name, value] of cases) {
    assert.throws(() => decodeStakingState(value), Error, name);
  }
});

test("vault decoder rejects anything off-shape", () => {
  const cases: [string, unknown][] = [
    ["null", null],
    ["an array", []],
    ["an empty object", {}],
    ["a missing field", { ...vaultState, price: undefined }],
    ["an extra field", { ...vaultState, surprise: 1 }],
    ["a vault without debt", { ...vaultState, vault: { collateral: "1" } }],
    ["a vault with an extra field", { ...vaultState, vault: { ...vaultState.vault, owner: "1" } }],
    ["a negative amount", { ...vaultState, total_debt: "-1" }],
    ["a fractional amount", { ...vaultState, price: "1.5" }],
    ["an amount with leading zeros", { ...vaultState, price: "01" }],
    ["a numeric amount", { ...vaultState, price: 1 }],
    ["a pool share that is a string", { ...vaultState, pool_share: "1" }],
    ["an event that is a number", { ...vaultState, event: 1 }],
  ];
  for (const [name, value] of cases) {
    assert.throws(() => decodeVaultState(value), Error, name);
  }
});

const assetState = {
  assets: [
    {
      id: "00".repeat(32),
      name: "Drypt",
      symbol: "DRYPT",
      decimals: 0,
      minted: "0",
      policy: [],
      threshold: 0,
      cap: null,
      remaining: null,
      mint_limit: null,
      mark: null,
      renounced: false,
    },
    {
      id: "ab".repeat(32),
      name: "Solar",
      symbol: "SOLR",
      decimals: 6,
      minted: "1000",
      policy: ["cd".repeat(32), "ef".repeat(32)],
      threshold: 2,
      cap: "5000",
      remaining: "4000",
      mint_limit: "250",
      mark: { sealed: "00ff", issuer_key: "cd".repeat(32) },
      renounced: true,
    },
  ],
  minted: {
    asset: "ab".repeat(32),
    amount: "100",
    commitment: "cd".repeat(32),
    envelope: { view_ct: "00", spend_ct: "11", counter: 7 },
    payload: "22",
  },
  event: "minted 100 SOLR",
  error: null,
};

test("asset state decodes exactly the handler's shape", () => {
  assert.deepEqual(decodeAssetState(assetState), assetState);
});

test("asset state accepts a status answer with no mint", () => {
  const empty = { assets: assetState.assets, minted: null, event: null, error: null };
  assert.deepEqual(decodeAssetState(empty), empty);
});

test("asset decoder rejects anything off-shape", () => {
  const note = assetState.minted;
  const cases: [string, unknown][] = [
    ["null", null],
    ["an empty object", {}],
    ["a missing field", { ...assetState, minted: undefined }],
    ["an extra field", { ...assetState, surprise: 1 }],
    ["assets that are not an array", { ...assetState, assets: assetState.assets[0] }],
    ["an asset without a symbol", { ...assetState, assets: [{ ...assetState.assets[0], symbol: undefined }] }],
    ["an asset with an extra field", { ...assetState, assets: [{ ...assetState.assets[0], supply: "1" }] }],
    ["a mark that is not an object", { ...assetState, assets: [{ ...assetState.assets[0], mark: "00" }] }],
    ["a mark with a missing field", { ...assetState, assets: [{ ...assetState.assets[0], mark: { sealed: "00" } }] }],
    ["a mark with an extra field", { ...assetState, assets: [{ ...assetState.assets[0], mark: { sealed: "00", issuer_key: "11", signature: "22" } }] }],
    ["fractional decimals", { ...assetState, assets: [{ ...assetState.assets[0], decimals: 1.5 }] }],
    ["negative decimals", { ...assetState, assets: [{ ...assetState.assets[0], decimals: -1 }] }],
    ["a minted amount that is not canonical", { ...assetState, minted: { ...note, amount: "01" } }],
    ["a minted note with an extra field", { ...assetState, minted: { ...note, owner: "1" } }],
    ["an envelope without a counter", { ...assetState, minted: { ...note, envelope: { view_ct: "00", spend_ct: "11" } } }],
    ["a fractional counter", { ...assetState, minted: { ...note, envelope: { ...note.envelope, counter: 0.5 } } }],
    ["an error that is not a string", { ...assetState, error: { message: "x" } }],
  ];
  for (const [name, value] of cases) {
    assert.throws(() => decodeAssetState(value), Error, name);
  }
});

test("pool decoder rejects anything off-shape", () => {
  const pool = ammState.pools[0];
  const cases: [string, unknown][] = [
    ["null", null],
    ["an empty object", {}],
    ["a missing field", { ...ammState, quote: undefined }],
    ["an extra field", { ...ammState, surprise: 1 }],
    ["pools that are not an array", { ...ammState, pools: pool }],
    ["a pool without shares", { ...ammState, pools: [{ ...pool, pool: { a: "1", b: "1" } }] }],
    ["a pool without virtual depth", { ...ammState, pools: [{ ...pool, virtual: undefined }] }],
    ["virtual depth that is not canonical", { ...ammState, pools: [{ ...pool, virtual: { a: "1e18", b: "0" } }] }],
    ["a pool without a price field", { ...ammState, pools: [{ ...pool, price: undefined }] }],
    ["a pool with an extra field", { ...ammState, pools: [{ ...pool, owner: "1" }] }],
    ["a pair with one asset", { ...ammState, pools: [{ ...pool, pair: { a: "00" } }] }],
    ["a price that is not canonical", { ...ammState, pools: [{ ...pool, price: "1e18" }] }],
    ["a quote with an extra field", { ...ammState, quote: { ...ammState.quote, min_out: "1" } }],
    ["a quote with a fractional amount", { ...ammState, quote: { ...ammState.quote, amount_out: "1.5" } }],
    ["an error that is not a string", { ...ammState, error: { message: "x" } }],
  ];
  for (const [name, value] of cases) {
    assert.throws(() => decodeAmmState(value), Error, name);
  }
});

const handleEntry = {
  handle: "alice",
  address: { view_pk: "aa".repeat(32), spend_pk: "bb".repeat(32) },
  verifying_key: "cc".repeat(32),
};

const directoryState = {
  handles: [handleEntry],
  entry: handleEntry,
  event: "@alice found",
  error: null,
};

test("directory state decodes exactly the handler's shape", () => {
  assert.deepEqual(decodeDirectoryState(directoryState), directoryState);
  assert.deepEqual(
    decodeDirectoryState({ handles: [], entry: null, event: null, error: null }),
    { handles: [], entry: null, event: null, error: null },
  );
});

test("directory decoder rejects anything off-shape", () => {
  const cases: [string, unknown][] = [
    ["null", null],
    ["an empty object", {}],
    ["a missing field", { ...directoryState, entry: undefined }],
    ["an extra field", { ...directoryState, surprise: 1 }],
    ["handles that are not an array", { ...directoryState, handles: handleEntry }],
    ["an entry without an address", { ...directoryState, entry: { ...handleEntry, address: undefined } }],
    ["an address with one key", { ...directoryState, entry: { ...handleEntry, address: { view_pk: "aa" } } }],
    ["an address key that is not a string", { ...directoryState, entry: { ...handleEntry, address: { view_pk: 1, spend_pk: "bb" } } }],
    ["a handle with an extra field", { ...directoryState, entry: { ...handleEntry, owner: "x" } }],
    ["an error that is not a string", { ...directoryState, error: { message: "x" } }],
  ];
  for (const [name, value] of cases) {
    assert.throws(() => decodeDirectoryState(value), Error, name);
  }
});

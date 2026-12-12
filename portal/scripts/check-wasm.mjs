// Smoke test for the generated wasm node and wallet: loads
// portal/public/wasm/ and exercises the drypt-rpc contract plus one full
// wallet spend in Node, no browser needed.
//
//   pnpm wasm && pnpm wasm:check
import { readFile } from "node:fs/promises";

const glueUrl = new URL("../public/wasm/drypt_wasm.js", import.meta.url);
const wasmUrl = new URL("../public/wasm/drypt_wasm_bg.wasm", import.meta.url);

let glue;
try {
  glue = await import(glueUrl);
} catch {
  console.error("wasm bundle missing - run `pnpm wasm` first.");
  process.exit(1);
}

function fail(message, detail) {
  console.error(message, detail ?? "");
  process.exit(1);
}

await glue.default({ module_or_path: await readFile(wasmUrl) });
const node = new glue.WasmNode();

const status = JSON.parse(node.handle(JSON.stringify({ method: "status" })));
if (status.status?.protocol !== "drypt/0") {
  fail("unexpected status response:", status);
}

const broken = JSON.parse(node.handle("{not json"));
if (typeof broken.error?.code !== "number") {
  fail("malformed request did not produce a parse error:", broken);
}

// A wallet seals a non-native note to itself, opens it, then spends it
// through the node. The asset id must survive the round trip.
const asset = "ab".repeat(32);
const wallet = new glue.WasmWallet("wasm check");
const address = JSON.parse(wallet.address());
if (!address.view_pk || !address.spend_pk) {
  fail("wallet did not return an address:", address);
}

const sealed = JSON.parse(
  wallet.seal_note(
    JSON.stringify({
      address,
      counter: 1,
      amount: "1000",
      rho: "04".repeat(32),
      asset,
    }),
  ),
);
if (sealed.error) {
  fail("wallet could not seal:", sealed);
}

const opened = JSON.parse(
  wallet.open_note(
    JSON.stringify({ envelope: sealed.output.envelope, payload: sealed.output.payload }),
  ),
);
if (opened.error || opened.note?.commitment !== sealed.output.commitment) {
  fail("wallet could not reopen its own note:", opened);
}
if (opened.note?.asset !== asset) {
  fail("the wallet lost the note's asset:", opened);
}

const drafted = JSON.parse(
  node.handle(
    JSON.stringify({
      method: "draft",
      params: {
        notes: [sealed.output.commitment],
        nullifiers: [opened.note.nullifier],
        mints: [],
      },
    }),
  ),
);
if (drafted.error) {
  fail("node could not draft the spend:", drafted);
}

const submitted = JSON.parse(
  node.handle(JSON.stringify({ method: "submit", params: { block: drafted.drafted.block } })),
);
if (!submitted.submitted?.block_id) {
  fail("node rejected the drafted block:", submitted);
}

const after = JSON.parse(node.handle(JSON.stringify({ method: "status" })));
if (after.status?.height !== 1 || after.status?.notes !== 1) {
  fail("the spend did not advance the chain:", after);
}

// The issuer helper derives the public commitment in the page: a seed is
// never sent to the node, only the 32-byte commitment it produces.
const issuer = JSON.parse(glue.issuer_commitment("03".repeat(32)));
if (!/^[0-9a-f]{64}$/.test(issuer.issuer ?? "") || !/^[0-9a-f]+$/.test(issuer.verifying_key ?? "")) {
  fail("issuer commitment is not a 32-byte hash and a verifying key:", issuer);
}
const badIssuer = JSON.parse(glue.issuer_commitment("zz"));
if (typeof badIssuer.error !== "string") {
  fail("a malformed issuer seed was not refused:", badIssuer);
}

// The mint helper signs in the page: the record it returns is the one a node
// verifies, and the seed never crosses the wasm boundary.
const descriptor = { name: "Solar", symbol: "SOLR", decimals: 0, issuer: issuer.issuer };
const mint = JSON.parse(
  glue.sign_mint(
    JSON.stringify({
      seed: "03".repeat(32),
      descriptor,
      amount: "40",
      commitment: sealed.output.commitment,
    }),
  ),
);
if (!/^[0-9a-f]+$/.test(mint.mint ?? "") || mint.issuer_key !== issuer.verifying_key) {
  fail("the mint was not signed for the issuer:", mint);
}
const wrongMint = JSON.parse(
  glue.sign_mint(
    JSON.stringify({
      seed: "04".repeat(32),
      descriptor,
      amount: "40",
      commitment: sealed.output.commitment,
    }),
  ),
);
if (typeof wrongMint.error !== "string") {
  fail("a mint signed by another key was not refused:", wrongMint);
}

// A handle claim is signed for this wallet's receiving address, in the page.
const claim = JSON.parse(wallet.handle_claim(JSON.stringify({ handle: "@Wasm_Check" })));
if (
  claim.handle !== "wasm_check" ||
  claim.address?.view_pk !== address.view_pk ||
  !/^[0-9a-f]+$/.test(claim.signature ?? "")
) {
  fail("the handle claim was not signed for the wallet:", claim);
}
const badClaim = JSON.parse(wallet.handle_claim(JSON.stringify({ handle: "a" })));
if (typeof badClaim.error !== "string") {
  fail("a malformed handle was not refused:", badClaim);
}

// A mint mark is signed over the asset id and the sealed image.
const mark = JSON.parse(
  glue.sign_mark(
    JSON.stringify({ seed: "03".repeat(32), asset, sealed: "00ff" }),
  ),
);
if (mark.asset !== asset || mark.issuer_key !== issuer.verifying_key || !/^[0-9a-f]+$/.test(mark.signature ?? "")) {
  fail("the mark was not signed for the issuer:", mark);
}

console.log(
  `wasm ok: ${status.status.protocol}, spent 1 note into height ${after.status.height}, ${after.status.notes} note, issuer ${issuer.issuer.slice(0, 12)}, signed a mint, claimed @${claim.handle}, signed a mark`,
);

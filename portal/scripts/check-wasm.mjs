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
  console.error("wasm bundle missing: run `pnpm wasm` first.");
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
        renounces: [],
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
if (!/^[0-9a-f]+$/.test(mint.mint ?? "") || mint.approvals?.[0]?.key !== issuer.verifying_key) {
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

// The multi-key form the Create flow uses: an array of seeds signs the same
// record, and the renunciation that ends the mint is signed in the page too.
const multiMint = JSON.parse(
  glue.sign_mint(
    JSON.stringify({
      seeds: ["03".repeat(32)],
      descriptor,
      amount: "40",
      commitment: sealed.output.commitment,
    }),
  ),
);
if (multiMint.mint !== mint.mint) {
  fail("one seed in the multi-seed form signs the same record:", { multiMint, mint });
}
const renounce = JSON.parse(
  glue.sign_renounce(JSON.stringify({ seeds: ["03".repeat(32)], descriptor })),
);
if (!/^[0-9a-f]+$/.test(renounce.renounce ?? "") || renounce.asset !== mint.asset) {
  fail("the renounce was not signed for the minted asset:", renounce);
}
const badRenounce = JSON.parse(
  glue.sign_renounce(JSON.stringify({ seeds: ["zz"], descriptor })),
);
if (typeof badRenounce.error !== "string") {
  fail("a malformed seed in the multi-seed form was not refused:", badRenounce);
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

// A receive card names this address and is signed for it; an edited card is
// refused by the verifier, because the message is rebuilt from its fields.
const card = JSON.parse(
  wallet.sign_receive(JSON.stringify({ handle: "wasm_check", issued: 1_700_000_000 })),
);
if (card.card?.address?.view_pk !== address.view_pk || !/^[0-9a-f]+$/.test(card.signature ?? "")) {
  fail("the receive card was not signed for the wallet:", card);
}
const cardText = JSON.stringify({
  address: card.card.address,
  handle: card.card.handle,
  issued: card.card.issued,
  verifying_key: card.verifying_key,
  signature: card.signature,
});
const verified = JSON.parse(glue.verify_receive(cardText));
if (
  verified.error ||
  verified.address?.view_pk !== address.view_pk ||
  verified.handle !== "wasm_check"
) {
  fail("the receive card did not verify:", verified);
}
for (const tampered of [
  cardText.replace(address.view_pk, "09".repeat(32)),
  cardText.replace(card.signature, "00".repeat(32)),
  cardText.replace("1700000000", "1700000001"),
]) {
  const refused = JSON.parse(glue.verify_receive(tampered));
  if (typeof refused.error !== "string") fail("a tampered card was not refused:", refused);
}

// The watch reads this wallet's note with the view key alone, learns nothing
// about another wallet's, and refuses once locked.
const viewKey = JSON.parse(wallet.view_key()).view_key;
const watch = new glue.WasmWatch(viewKey, JSON.stringify(address));
const watched = JSON.parse(
  watch.open_note(JSON.stringify({ envelope: sealed.output.envelope, payload: sealed.output.payload })),
);
if (watched.note?.amount !== "1000" || watched.note?.asset !== asset) {
  fail("the watch did not read the note:", watched);
}
const strangerKey = JSON.parse(new glue.WasmWallet("stranger").view_key()).view_key;
const strangerWatch = new glue.WasmWatch(strangerKey, JSON.stringify(address));
const strangerView = JSON.parse(
  strangerWatch.open_note(
    JSON.stringify({ envelope: sealed.output.envelope, payload: sealed.output.payload }),
  ),
);
if (strangerView.note !== null) fail("a foreign watch read the note:", strangerView);
watch.lock();
if (!watch.is_locked()) fail("the watch did not lock");
const lockedWatch = JSON.parse(
  watch.open_note(JSON.stringify({ envelope: sealed.output.envelope, payload: sealed.output.payload })),
);
if (typeof lockedWatch.error !== "string") fail("a locked watch answered:", lockedWatch);
let refusedWatch = false;
try {
  new glue.WasmWatch("zz", JSON.stringify(address));
} catch {
  refusedWatch = true;
}
if (!refusedWatch) fail("a malformed view key was accepted");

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
  `wasm ok: ${status.status.protocol}, spent 1 note into height ${after.status.height}, ${after.status.notes} note, issuer ${issuer.issuer.slice(0, 12)}, signed a mint, claimed @${claim.handle}, signed a mark, signed and verified a receive card, watched with a view key`,
);

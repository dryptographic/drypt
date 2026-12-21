/**
 * One coin, in full: its mark, who can still mint it, its supply, its markets.
 *
 * Reached at `#/asset/<id>` from a Market row or the Create success state.
 * The registry and the series come from the node contract; the mark and the
 * pools are the sandbox, so each section reports its own failure instead of
 * blanking the page.
 */

import { formatUnits, formatWad, policyLabel, shortHex } from "../format";
import { dropletMark } from "../mark";
import { assetLink, openMark } from "../mint-mark";
import { amm, asset, fetchAssets, fetchPools, fetchSeries } from "../rpc";
import { copyControl, el, message, nodeProblem, problem, screenHead, spinner } from "../ui";
import { supplySeries } from "../wave-data";
import { waveElement } from "../wave";

/** PNG bytes to a data URL for an <img>. */
function imageUrl(bytes: Uint8Array): string {
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return `data:image/png;base64,${btoa(binary)}`;
}

export function mountCoin(root: HTMLElement, id: string): () => void {
  let disposed = false;
  const head = el("div", { class: "slot" });
  const body = el("div", { class: "slot" });
  root.append(
    screenHead(
      "Coin",
      "One coin, in full",
      "Its mark, who can still mint it, the supply it has issued, and where it trades.",
    ),
    head,
    body,
  );

  void load();

  async function load(): Promise<void> {
    head.replaceChildren(spinner("Reading the coin…"));
    body.replaceChildren();
    const [assetsResult, poolsResult, seriesResult, marksResult, chainPoolsResult] =
      await Promise.allSettled([
        fetchAssets(),
        amm({ action: "status" }),
        fetchSeries(),
        asset({ action: "status" }),
        fetchPools(),
      ]);
    if (disposed) return;

    if (assetsResult.status === "rejected") {
      head.replaceChildren(
        problem("The node did not answer", nodeProblem(assetsResult.reason), () => void load()),
      );
      return;
    }
    const assets = assetsResult.value;
    const view = assets.find((entry) => entry.id === id);
    if (!view) {
      head.replaceChildren(
        problem(
          "No such coin",
          `This node's registry has no asset ${shortHex(id)}. It may belong to another network, or not be minted yet.`,
          () => void load(),
        ),
      );
      return;
    }

    const symbols = new Map(assets.map((entry) => [entry.id, entry.symbol]));
    const symbolOf = (assetId: string): string =>
      symbols.get(assetId) ?? shortHex(assetId);
    const decimalsOf = (assetId: string): number =>
      assets.find((entry) => entry.id === assetId)?.decimals ?? 0;
    const pools =
      poolsResult.status === "fulfilled"
        ? poolsResult.value.pools.filter(
            (pool) => pool.pair.a === id || pool.pair.b === id,
          )
        : [];
    const series =
      seriesResult.status === "fulfilled"
        ? seriesResult.value.find((entry) => entry.id === id)
        : undefined;
    const mark =
      marksResult.status === "fulfilled"
        ? (marksResult.value.assets.find((entry) => entry.id === id)?.mark ?? null)
        : null;
    const markBytes = mark ? await openMark(id, mark.sealed) : null;
    if (disposed) return;

    const minted = formatUnits(view.minted, view.decimals);
    const facts = el("dl", { class: "stats" });
    const rows: Array<[string, string]> = [
      ["minted", `${minted} ${view.symbol}`],
      ["decimals", String(view.decimals)],
      ["policy", policyLabel(view.policy, view.threshold)],
      ...(view.cap === null
        ? []
        : [["cap", `${view.cap} (${view.remaining ?? "0"} left)`] as [string, string]]),
      ...(view.mint_limit === null
        ? []
        : [["per mint", view.mint_limit] as [string, string]]),
      [
        "mint authority",
        view.renounced ? "renounced: supply is final" : view.policy.length > 0 ? "open" : "none",
      ],
      ["markets", String(pools.length)],
    ];
    for (const [label, value] of rows) {
      facts.append(el("div", { class: "pair" }, el("dt", {}, label), el("dd", {}, value)));
    }

    head.replaceChildren(
      el(
        "article",
        { class: "card portfolio-card" },
        el(
          "header",
          { class: "vault-head" },
          markBytes
            ? el("img", {
                class: "coin-mark",
                src: imageUrl(markBytes),
                alt: `The mark ${view.name} published`,
                width: "72",
                height: "72",
              })
            : el("span", { class: "coin-mark", "aria-hidden": "true" }, dropletMark()),
          el(
            "div",
            {},
            el("p", { class: "eyebrow" }, view.symbol),
            el("p", { class: "hero-number" }, view.name),
            el(
              "p",
              { class: "card-note" },
              mark ? "Mark published by its issuer." : "No mark published.",
            ),
          ),
        ),
        el(
          "div",
          { class: "actions" },
          copyControl(assetLink(id), "Copy the asset link"),
          copyControl(`#/asset/${id}`, "Copy this page's link"),
          el("a", { class: "button ghost", href: `#/market?asset=${id}` }, "Open in Market"),
        ),
        facts,
      ),
    );

    const waveCard = el("section", { class: "card" }, el("h2", {}, "Minted supply"));
    if (series) {
      waveCard.append(
        waveElement(supplySeries(series), {
          label: `${view.symbol} minted over time`,
          tone: "mint",
          summary: "Each mark is one observation of the minted total.",
          format: (value) =>
            formatUnits(BigInt(Math.max(0, Math.round(value))), view.decimals),
        }),
      );
    } else if (seriesResult.status === "rejected") {
      waveCard.append(
        el(
          "p",
          { class: "card-note" },
          `The supply history did not answer: ${message(seriesResult.reason)}`,
        ),
      );
    } else {
      waveCard.append(el("p", { class: "card-note" }, "No supply history for this coin yet."));
    }

    const poolsCard = el("section", { class: "card" }, el("h2", {}, "Markets"));
    if (poolsResult.status === "rejected") {
      poolsCard.append(
        problem("Markets unreachable", nodeProblem(poolsResult.reason), () => void load()),
      );
    } else if (pools.length === 0) {
      poolsCard.append(
        el(
          "p",
          { class: "card-note" },
          "No pool trades this coin yet. Open one on the Market screen.",
        ),
        el("div", { class: "actions" }, el("a", { class: "button ghost", href: "#/market" }, "Go to Market")),
      );
    } else {
      for (const pool of pools) {
        const other = pool.pair.a === id ? pool.pair.b : pool.pair.a;
        const mine = pool.pair.a === id ? pool.pool.a : pool.pool.b;
        const theirs = pool.pair.a === id ? pool.pool.b : pool.pool.a;
        poolsCard.append(
          el(
            "div",
            { class: "pair" },
            el("dt", {}, `against ${symbolOf(other)}`),
            el(
              "dd",
              {},
              `${formatWad(mine)} ${view.symbol} · ${formatWad(theirs)} ${symbolOf(other)} · price ${
                pool.price === null ? "n/a" : formatWad(pool.price)
              }`,
            ),
          ),
        );
      }
    }

    const chainPools =
      chainPoolsResult.status === "fulfilled"
        ? chainPoolsResult.value.filter((pool) => pool.pair.includes(id))
        : [];
    const chainCard = el("section", { class: "card" }, el("h2", {}, "Chain pools"));
    if (chainPoolsResult.status === "rejected") {
      chainCard.append(
        el(
          "p",
          { class: "card-note" },
          `The chain's pools did not answer: ${message(chainPoolsResult.reason)}`,
        ),
      );
    } else if (chainPools.length === 0) {
      chainCard.append(
        el(
          "p",
          { class: "card-note" },
          "No pool in a block holds this coin yet. The markets above are the local node's sandbox.",
        ),
      );
    } else {
      for (const pool of chainPools) {
        const other = pool.pair.find((side) => side !== id) ?? pool.pair[0];
        const mine = pool.pair[0] === id ? pool.reserve_a : pool.reserve_b;
        const theirs = pool.pair[0] === id ? pool.reserve_b : pool.reserve_a;
        chainCard.append(
          el(
            "div",
            { class: "pair" },
            el("dt", {}, `against ${symbolOf(other)}`),
            el(
              "dd",
              {},
              `${formatUnits(BigInt(mine), view.decimals)} ${view.symbol} · ${formatUnits(BigInt(theirs), decimalsOf(other))} ${symbolOf(other)}`,
            ),
          ),
        );
      }
    }

    body.replaceChildren(waveCard, poolsCard, chainCard);
  }

  return () => {
    disposed = true;
  };
}

# drypt, screen by screen

Every image here is the real portal, the Vite app in `portal/`, captured in
headless Chromium (Brave) over the DevTools protocol against a local
`drypt serve` node. The chain was seeded through
the same public sandbox APIs the UI uses (asset registry, AMM pools, stable
engine, signed @handle directory), and the wallet was unlocked through the
actual vault and identity gates with a known demo phrase. Nothing is a mockup.

The viewport is 1440×900 at 2× and the images are stored at 1440 px wide.

Welcome and Stable were retaken on a fresh devnet after the header became an
account switcher and Stable became the pool alone; the rest of the gallery is
the seeded demo state.

## The front door

![The vault gate](00-vault-gate.png)

One sealed document holds notes, issuer seeds and identity; the passphrase
(or, on the desktop, the keychain master key) opens it. Nothing renders behind
this gate.

## The eight screens

### 01 · Welcome

![Welcome](01-welcome.png)

The landing: money flows like water, you hold the spring. Six stops map the
whole cycle, phrase, wallet, note, mint, pool, market, each linking to the
screen that does the thing. Further down, the staking section breaks the
payout pool down: where the fee comes from, the reward index, the age gate
and the unbond.

### 02 · Home

![Home](02-home.png)

The account at a glance: `@alice`, session state, and recent activity. Each
row is a real custody event, not a placeholder.

### 03 · Wallet

![Wallet](03-wallet.png)

Holdings grouped by asset from the notes this browser can open, plus the
address, note and asset counts, and the active handle.

### 04 · Create

![Create](04-create.png)

The four-step mint wizard, name it, control it, review, mark, with the
issuer key staying in this browser.

### 05 · Market

![Market](05-market.png)

The minted registry with the pools that trade each coin, the dryp wave
observatory below, and an ownerless AMM behind it.

### 06 · Stable

![Stable](06-stable.png)

The stability pool against the real `drypt-stable` engine, with 100 deposited:
the collateral seized at liquidation divides pro rata by deposit, and a
depositor claims or withdraws at any time. There is no borrowing surface:
drypt is not a loan product.

### 07 · Network

![Network](07-network.png)

The chain itself: height, notes and nullifier roots, the tip, and every block
newest first.

### 08 · Settings

![Settings](08-settings.png)

Vault and privacy controls, the node this build dials, custody profiles,
watch-only state and recovery.

## Detail

### The node chip

![The node panel](09-node-panel.png)

The header chip's disclosure: the endpoint this launch resolved, the protocol,
the network id, and, in the desktop shell, Start/Stop for the sidecar and its
log tail.

### The people directory

![The people directory](10-people.png)

Every `@handle` this node knows, filtered as you type. Each name is a signed
claim over its receiving address, so picking a row fills the Send form with
keys the directory verified: one owner per handle, never a silent rebind.

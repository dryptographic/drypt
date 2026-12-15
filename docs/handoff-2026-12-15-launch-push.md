# Handoff 2026-12-15: launch prep done, the push remains

## State

- `main` at `8e1c365` (local), one commit ahead of `origin/main`. The launch
  commit renames the organisation to `dryptographi`, ships the README media and
  the Savant section, and re-pins the audit snapshot.
- Every gate is green: `cargo test --workspace` EXIT=0 (40 targets, 326 passed,
  0 failed), workspace and desktop clippy `-D warnings`, desktop 25 tests,
  portal 128 tests + typecheck + build, `scripts/repro-check.sh` reproducible,
  audit snapshot 11/11.
- The animation masters (`assets/assets designed by savant/`) stay local and
  gitignored; the shipped loop and poster are in `docs/media/`.

## Blocked

- **Push.** This sandbox has no GitHub credential: the keychain helper, the gh
  config and `~/.ssh` are unreadable, and no `GH_TOKEN`/`GITHUB_TOKEN` is set.
  `git push origin main` fails with `could not read Username for
  'https://github.com'`.

## Copy/paste (on a machine with a GitHub login)

```sh
cd /Volumes/stalphXO/2026/thaypley-workspaces/drypt
git push origin main
```

If the organisation was renamed on GitHub and the old URL stops resolving,
point the remote at the new name first:

```sh
git remote set-url origin https://github.com/dryptographi/drypt.git
git push origin main
```

## The org link (for the SubQ entry)

- An organisation rename changes the repository URL from
  `github.com/dryptographic/drypt` to `github.com/dryptographi/drypt`. GitHub
  redirects the old URL to the new one after the rename, so the link you already
  submitted keeps working either way.
- Every tracked reference in the repo now reads `dryptographi`. The git remote
  still points at `dryptographic` because that is the URL that resolved from
  this environment; update it once the rename is confirmed.

## Still open in the ledger (long term, not launch blockers)

- The proof system (G0): spend authorisation, range and conservation proofs.
- Attestation finality, node half; the open validator set.
- The external audit of the whole money path.
- Two UI polish items: floating dash prose and the welcome page's "the well"
  text boxes.

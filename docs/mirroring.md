# Mirroring the repository

**Status: on hold** (decided 2026-12-15). The twigpine mirror is deliberately
not created until the repository is ready for public release. GitHub
`dryptographic/drypt` remains the first remote. The procedure below is kept so
the mirror can be added in one pass when that decision changes.

## The rule: one authority, one backup

A mirror is a copy, not a second write head. Two repositories that both accept
pushes drift the moment someone pushes to the wrong one, and reconciling a
diverged mirror is exactly the kind of history surgery that loses work.

- **GitHub is authoritative.** Every commit lands there first.
- **twigpine is a backup.** It is fast-forwarded from GitHub, never committed
  to directly.
- Tags are pushed explicitly; a backup without the release tags cannot rebuild
  a release.

## Adding the mirror

1. Create the repository on twigpine (once it is ready):

   ```sh
   gitlawb repo-create drypt
   ```

2. Add it as a remote beside `origin`:

   ```sh
   git remote add twigpine <the twigpine remote url>
   git remote -v
   ```

3. Push the current branch and tags:

   ```sh
   git push twigpine main
   git push twigpine --tags
   ```

4. Verify the two heads are the same commit:

   ```sh
   git fetch twigpine
   test "$(git rev-parse main)" = "$(git rev-parse twigpine/main)" && echo mirrored
   ```

## Keeping them mirrored

After each release (or each push worth backing up), fast-forward the backup:

```sh
git push origin main
git push twigpine main
git push twigpine --tags
git fetch twigpine
test "$(git rev-parse main)" = "$(git rev-parse twigpine/main)" || echo "DRIFT"
```

If the check prints `DRIFT`, stop: fetch both, compare
`git log --oneline --left-right main...twigpine/main`, and reconcile on GitHub
first. Never force-push twigpine from a guess.

## What is never mirrored

- A working data directory (`node-data/`, `target/`, `.pnpm-home/`) - the
  `.gitignore` already covers build output.
- Secrets: `node.env`, producer seeds, vault keys. Neither remote is a place
  for them, private or not.

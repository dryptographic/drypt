# The plan loop

One prompt, repeated in a fresh session until every item in
[`plan-state.md`](plan-state.md) is `done` or `dropped`. The state file is the
memory; the session is disposable.

## Paste this at the start of each session

> You are continuing the drypt product-audit plan in this repository. The
> plan's only source of truth is `docs/plan-state.md`: read it first, then the
> last entry of `docs/plan-log.md` for what the previous session learned.
> Never trust a `done` mark on its own: if an item's check is cheap, run it
> once before building on it.
>
> Work the first item that is `open` or `blocked`, top to bottom:
>
> 1. Re-read the item and every file it names, at source, before editing.
> 2. Implement the whole item. No stubs, no TODOs, no placeholder copy.
> 3. Run the item's check. If it fails, fix it. If it cannot be fixed in this
>    session, set the item to `blocked` with the exact error and move on.
> 4. On success set the item to `done`, record the check and its result, and
>    append one line to `docs/plan-log.md`.
> 5. Commit nothing. Leave the tree for the human.
> 6. Repeat while the session is healthy: take as many items as it can carry
>    well, not as many as it can touch.
>
> Before closing, run the repo's own gates:
>
> ```sh
> cargo test --workspace
> pnpm -C portal typecheck
> pnpm -C portal test
> pnpm -C portal build
> ```
>
> Close every session, even a failed one, by appending to `docs/plan-log.md`:
>
> ```markdown
> ## <ISO date> · <branch> · session <n>
> Done: <item ids · what changed · the check that proved it>
> Blocked: <item id · exact error · what was tried>
> Next: <first open item · first concrete step>
> ```
>
> Then stop. The next session starts with this same prompt and picks up from
> the state file. Do not ask whether to continue.

## The rules

- **State is written, not remembered.** Anything a fresh session needs goes in
  `plan-state.md` or `plan-log.md` before the session ends.
- **One check per item, named.** An item is `done` only with the command that
  proved it and its result.
- **Evidence beats the plan.** If an item's premise is wrong at source, mark it
  `dropped` with the evidence rather than implementing it badly.
- **Never leave an item half-done silently.** `blocked` carries the error.

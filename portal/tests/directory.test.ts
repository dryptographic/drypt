import assert from "node:assert/strict";
import { test } from "node:test";

import { DIRECTORY_SHOWN, filterHandles } from "../src/directory-filter.ts";
import type { HandleEntry } from "../src/sandbox.ts";

function entry(handle: string): HandleEntry {
  return {
    handle,
    address: { view_pk: "aa".repeat(32), spend_pk: "bb".repeat(32) },
    verifying_key: "cc".repeat(32),
  };
}

const people = [entry("bob"), entry("alice"), entry("alicia"), entry("carol")];

test("an empty query lists everyone, alphabetically", () => {
  assert.deepEqual(
    filterHandles(people, "").map((person) => person.handle),
    ["alice", "alicia", "bob", "carol"],
  );
});

test("the @ prefix and case are ignored", () => {
  assert.deepEqual(
    filterHandles(people, "  @ALI ").map((person) => person.handle),
    ["alice", "alicia"],
  );
});

test("prefix matches rank before substring matches", () => {
  assert.deepEqual(
    filterHandles([entry("malice"), entry("alice")], "ali").map((person) => person.handle),
    ["alice", "malice"],
  );
});

test("no match is an empty list, not an error", () => {
  assert.deepEqual(filterHandles(people, "zoe"), []);
});

test("the rendered list is capped while the directory is not", () => {
  const many = Array.from({ length: DIRECTORY_SHOWN + 20 }, (_, index) =>
    entry(`person${index}`),
  );
  assert.equal(filterHandles(many, "").length, DIRECTORY_SHOWN);
  assert.equal(filterHandles(many, "", 3).length, 3);
});

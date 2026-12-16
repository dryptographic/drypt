/** Registers the test-only resolver hook (see loader.mjs). */

import { register } from "node:module";

register("./loader.mjs", import.meta.url);

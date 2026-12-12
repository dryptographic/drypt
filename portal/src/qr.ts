/**
 * A small QR encoder: byte mode, error correction M or H, versions 1-10.
 *
 * The mint mark needs a code a phone camera can read, and the portal has no
 * runtime dependencies, so the encoder lives here. It follows ISO/IEC 18004:
 * data codewords, Reed-Solomon blocks, function patterns, zigzag placement,
 * the eight masks and their penalty score. Versions 1-10 hold up to 213 bytes
 * at M and 119 at H - far more than a `drypt://asset/<id>` link.
 *
 * `portal/tests/qr.test.ts` pins structure and capacity; a real camera
 * decoder is the external check.
 */

export type QrEcc = "M" | "H";

export type QrCode = {
  /** 1-10. */
  version: number;
  /** Modules per side, without a quiet zone. */
  size: number;
  /** `modules[y][x]`, true when dark. */
  modules: boolean[][];
};

/** Total codewords (data + error correction) for versions 1-10. */
const TOTAL_CODEWORDS = [26, 44, 70, 100, 134, 172, 196, 242, 292, 346];

type EccSpec = {
  /** The 2-bit format value (M is 0, H is 2). */
  formatBits: number;
  /** Error-correction codewords per block, by version. */
  eccPerBlock: number[];
  /** Number of blocks, by version. */
  blocks: number[];
};

const ECC: Record<QrEcc, EccSpec> = {
  M: {
    formatBits: 0,
    eccPerBlock: [10, 16, 26, 18, 24, 16, 18, 22, 22, 26],
    blocks: [1, 1, 1, 2, 2, 4, 4, 4, 5, 5],
  },
  H: {
    formatBits: 2,
    eccPerBlock: [17, 28, 22, 16, 22, 28, 26, 26, 24, 28],
    blocks: [1, 1, 2, 4, 4, 4, 5, 6, 8, 8],
  },
};

/** Alignment-pattern center coordinates for versions 1-10. */
const ALIGNMENT: number[][] = [
  [],
  [6, 18],
  [6, 22],
  [6, 26],
  [6, 30],
  [6, 34],
  [6, 22, 38],
  [6, 24, 42],
  [6, 26, 46],
  [6, 28, 50],
];

/** Data codewords for one version and level. */
function dataCodewords(version: number, ecc: EccSpec): number {
  const index = version - 1;
  return TOTAL_CODEWORDS[index] - ecc.eccPerBlock[index] * ecc.blocks[index];
}

/** How many bits the byte-mode character count takes in this version. */
function countBits(version: number): number {
  return version <= 9 ? 8 : 16;
}

/**
 * Encodes `text` as a QR matrix. Throws when the text does not fit version 10
 * at the requested level (the mint mark never does).
 */
export function encodeQr(text: string, level: QrEcc = "M"): QrCode {
  const ecc = ECC[level];
  const payload = new TextEncoder().encode(text);
  let version = 0;
  for (let candidate = 1; candidate <= 10; candidate += 1) {
    const needed = 4 + countBits(candidate) + payload.length * 8;
    if (needed <= dataCodewords(candidate, ecc) * 8) {
      version = candidate;
      break;
    }
  }
  if (version === 0) {
    throw new Error(`QR payload is too long for version 10 at level ${level}: ${payload.length} bytes`);
  }

  const data = encodeData(payload, version, dataCodewords(version, ecc));
  const codewords = interleave(data, version, ecc);
  return buildMatrix(codewords, version, level);
}

/** Mode, count, bytes, terminator and padding, as data codewords. */
function encodeData(payload: Uint8Array, version: number, capacity: number): number[] {
  const bits: number[] = [];
  const push = (value: number, width: number): void => {
    for (let i = width - 1; i >= 0; i -= 1) bits.push((value >>> i) & 1);
  };
  push(0b0100, 4);
  push(payload.length, countBits(version));
  for (const byte of payload) push(byte, 8);
  const capacityBits = capacity * 8;
  push(0, Math.min(4, capacityBits - bits.length));
  while (bits.length % 8 !== 0) bits.push(0);
  const out: number[] = [];
  for (let i = 0; i < bits.length; i += 8) {
    let byte = 0;
    for (let j = 0; j < 8; j += 1) byte = (byte << 1) | bits[i + j];
    out.push(byte);
  }
  for (let pad = 0xec; out.length < capacity; pad ^= 0xec ^ 0x11) out.push(pad);
  return out;
}

const GF_EXP = new Uint8Array(512);
const GF_LOG = new Uint8Array(256);
{
  let value = 1;
  for (let i = 0; i < 255; i += 1) {
    GF_EXP[i] = value;
    GF_LOG[value] = i;
    value <<= 1;
    if (value & 0x100) value ^= 0x11d;
  }
  for (let i = 255; i < 512; i += 1) GF_EXP[i] = GF_EXP[i - 255];
}

function gfMul(a: number, b: number): number {
  if (a === 0 || b === 0) return 0;
  return GF_EXP[GF_LOG[a] + GF_LOG[b]];
}

/** The Reed-Solomon generator polynomial of `degree`, leading 1 dropped. */
function generator(degree: number): number[] {
  let result = [1];
  for (let i = 0; i < degree; i += 1) {
    const next = new Array<number>(result.length + 1).fill(0);
    for (let j = 0; j < result.length; j += 1) {
      next[j] ^= result[j];
      next[j + 1] ^= gfMul(result[j], GF_EXP[i]);
    }
    result = next;
  }
  return result.slice(1);
}

/** The error-correction codewords for one block. */
function remainder(data: number[], divisor: number[]): number[] {
  const result = new Array<number>(divisor.length).fill(0);
  for (const byte of data) {
    const factor = byte ^ (result.shift() as number);
    result.push(0);
    for (let i = 0; i < divisor.length; i += 1) result[i] ^= gfMul(divisor[i], factor);
  }
  return result;
}

/** Splits data into blocks, appends each block's ECC, then interleaves. */
function interleave(data: number[], version: number, ecc: EccSpec): number[] {
  const index = version - 1;
  const numBlocks = ecc.blocks[index];
  const blockEcc = ecc.eccPerBlock[index];
  const raw = TOTAL_CODEWORDS[index];
  const shortBlocks = numBlocks - (raw % numBlocks);
  const shortBlockLen = Math.floor(raw / numBlocks);
  const divisor = generator(blockEcc);
  const blocks: number[][] = [];
  let offset = 0;
  for (let i = 0; i < numBlocks; i += 1) {
    const dataLen = shortBlockLen - blockEcc + (i < shortBlocks ? 0 : 1);
    const chunk = data.slice(offset, offset + dataLen);
    offset += dataLen;
    const check = remainder(chunk, divisor);
    // Short blocks get one placeholder so every block has the same length;
    // interleaving skips that position for them.
    if (i < shortBlocks) chunk.push(0);
    blocks.push([...chunk, ...check]);
  }
  const out: number[] = [];
  for (let i = 0; i < blocks[0].length; i += 1) {
    for (let j = 0; j < blocks.length; j += 1) {
      if (i !== shortBlockLen - blockEcc || j >= shortBlocks) out.push(blocks[j][i]);
    }
  }
  return out;
}

const MASKS: Array<(x: number, y: number) => boolean> = [
  (x, y) => (x + y) % 2 === 0,
  (_x, y) => y % 2 === 0,
  (x) => x % 3 === 0,
  (x, y) => (x + y) % 3 === 0,
  (x, y) => (Math.floor(x / 3) + Math.floor(y / 2)) % 2 === 0,
  (x, y) => ((x * y) % 2) + ((x * y) % 3) === 0,
  (x, y) => (((x * y) % 2) + ((x * y) % 3)) % 2 === 0,
  (x, y) => (((x + y) % 2) + ((x * y) % 3)) % 2 === 0,
];

function buildMatrix(codewords: number[], version: number, level: QrEcc): QrCode {
  const size = version * 4 + 17;
  const modules: boolean[][] = Array.from({ length: size }, () =>
    new Array<boolean>(size).fill(false),
  );
  const isFunction: boolean[][] = Array.from({ length: size }, () =>
    new Array<boolean>(size).fill(false),
  );

  const set = (x: number, y: number, dark: boolean): void => {
    modules[y][x] = dark;
    isFunction[y][x] = true;
  };

  // Timing patterns first: finder patterns overwrite their ends.
  for (let i = 0; i < size; i += 1) {
    set(6, i, i % 2 === 0);
    set(i, 6, i % 2 === 0);
  }

  const finder = (cx: number, cy: number): void => {
    for (let dy = -4; dy <= 4; dy += 1) {
      for (let dx = -4; dx <= 4; dx += 1) {
        const x = cx + dx;
        const y = cy + dy;
        if (x < 0 || y < 0 || x >= size || y >= size) continue;
        const distance = Math.max(Math.abs(dx), Math.abs(dy));
        set(x, y, distance !== 2 && distance !== 4);
      }
    }
  };
  finder(3, 3);
  finder(size - 4, 3);
  finder(3, size - 4);

  const centers = ALIGNMENT[version - 1];
  for (let i = 0; i < centers.length; i += 1) {
    for (let j = 0; j < centers.length; j += 1) {
      const last = centers.length - 1;
      if ((i === 0 && j === 0) || (i === 0 && j === last) || (i === last && j === 0)) {
        continue;
      }
      const cx = centers[i];
      const cy = centers[j];
      for (let dy = -2; dy <= 2; dy += 1) {
        for (let dx = -2; dx <= 2; dx += 1) {
          set(cx + dx, cy + dy, Math.max(Math.abs(dx), Math.abs(dy)) !== 1);
        }
      }
    }
  }

  // Reserve the format areas with mask 0; the real bits are drawn after the
  // mask is chosen. The dark module is always dark.
  drawFormat(set, size, ECC[level].formatBits, 0);
  set(8, size - 8, true);

  if (version >= 7) {
    let rem = version;
    for (let i = 0; i < 12; i += 1) rem = (rem << 1) ^ ((rem >>> 11) * 0x1f25);
    const bits = (version << 12) | rem;
    for (let i = 0; i < 18; i += 1) {
      const bit = ((bits >>> i) & 1) !== 0;
      const a = size - 11 + (i % 3);
      const b = Math.floor(i / 3);
      set(a, b, bit);
      set(b, a, bit);
    }
  }

  // Zigzag placement: two columns at a time, right to left, skipping column 6.
  let bitIndex = 0;
  const totalBits = codewords.length * 8;
  for (let right = size - 1; right >= 1; right -= 2) {
    if (right === 6) right = 5;
    for (let vert = 0; vert < size; vert += 1) {
      for (let j = 0; j < 2; j += 1) {
        const x = right - j;
        const upward = ((right + 1) & 2) === 0;
        const y = upward ? size - 1 - vert : vert;
        if (isFunction[y][x] || bitIndex >= totalBits) continue;
        modules[y][x] = ((codewords[bitIndex >>> 3] >>> (7 - (bitIndex & 7))) & 1) !== 0;
        bitIndex += 1;
      }
    }
  }

  let bestMask = 0;
  let bestPenalty = Infinity;
  for (let mask = 0; mask < 8; mask += 1) {
    const candidate = modules.map((row) => [...row]);
    applyMask(candidate, isFunction, mask);
    drawFormat(
      (x, y, dark) => {
        candidate[y][x] = dark;
      },
      size,
      ECC[level].formatBits,
      mask,
    );
    const penalty = score(candidate);
    if (penalty < bestPenalty) {
      bestPenalty = penalty;
      bestMask = mask;
    }
  }
  applyMask(modules, isFunction, bestMask);
  drawFormat(set, size, ECC[level].formatBits, bestMask);
  return { version, size, modules };
}

function applyMask(
  modules: boolean[][],
  isFunction: boolean[][],
  mask: number,
): void {
  const rule = MASKS[mask];
  for (let y = 0; y < modules.length; y += 1) {
    for (let x = 0; x < modules.length; x += 1) {
      if (!isFunction[y][x] && rule(x, y)) modules[y][x] = !modules[y][x];
    }
  }
}

/** The 15 format bits, placed twice as the spec lays them out. */
function drawFormat(
  set: (x: number, y: number, dark: boolean) => void,
  size: number,
  eccBits: number,
  mask: number,
): void {
  const data = (eccBits << 3) | mask;
  let rem = data;
  for (let i = 0; i < 10; i += 1) rem = (rem << 1) ^ ((rem >>> 9) * 0x537);
  const bits = ((data << 10) | rem) ^ 0x5412;
  for (let i = 0; i < 15; i += 1) {
    const bit = ((bits >>> i) & 1) !== 0;
    if (i < 6) set(8, i, bit);
    else if (i < 8) set(8, i + 1, bit);
    else set(8, size - 15 + i, bit);
    if (i < 8) set(size - i - 1, 8, bit);
    else if (i < 9) set(15 - i, 8, bit);
    else set(15 - i - 1, 8, bit);
  }
}

/** The four penalty rules of the spec, summed. */
function score(modules: boolean[][]): number {
  const size = modules.length;
  let result = 0;

  // N1: runs of five or more, and N3: finder-like patterns.
  for (let y = 0; y < size; y += 1) {
    for (const horizontal of [true, false]) {
      let run = 0;
      let previous = false;
      const line: boolean[] = [];
      for (let x = 0; x < size; x += 1) {
        const dark = horizontal ? modules[y][x] : modules[x][y];
        line.push(dark);
        if (dark === previous) {
          run += 1;
          if (run === 5) result += 3;
          else if (run > 5) result += 1;
        } else {
          previous = dark;
          run = 1;
        }
      }
      const pattern = [true, false, true, true, true, false, true];
      const lightRun = (from: number, to: number): boolean => {
        for (let i = from; i < to; i += 1) if (line[i]) return false;
        return true;
      };
      for (let start = 0; start + 7 <= line.length; start += 1) {
        if (!pattern.every((want, offset) => line[start + offset] === want)) continue;
        if (start >= 4 && lightRun(start - 4, start)) result += 40;
        if (start + 11 <= line.length && lightRun(start + 7, start + 11)) result += 40;
      }
    }
  }

  // N2: 2x2 blocks of one color.
  for (let y = 0; y < size - 1; y += 1) {
    for (let x = 0; x < size - 1; x += 1) {
      const color = modules[y][x];
      if (
        modules[y][x + 1] === color &&
        modules[y + 1][x] === color &&
        modules[y + 1][x + 1] === color
      ) {
        result += 3;
      }
    }
  }

  // N4: every 5% away from half dark.
  let dark = 0;
  for (const row of modules) for (const module of row) if (module) dark += 1;
  const percent = (dark * 100) / (size * size);
  result += Math.floor(Math.abs(percent - 50) / 5) * 10;
  return result;
}

/** The modules drawn as an SVG path (one `d` string), for crisp rendering. */
export function qrPath(code: QrCode): string {
  let path = "";
  for (let y = 0; y < code.size; y += 1) {
    for (let x = 0; x < code.size; x += 1) {
      if (code.modules[y][x]) path += `M${x} ${y}h1v1h-1z`;
    }
  }
  return path;
}

import type { Hunk } from "../../protocol/model";
import { addedHunk, BOUND, boundedPatch, PATCH_CUT, splitLines } from "../shared/bounds";

/** Lines of unchanged context kept around edits in synthesized unified hunks. */
const CONTEXT = 3;
/** Maximum DP cells (`rows * cols`) for exact LCS before falling back to one bounded hunk. */
const MAX_LCS_CELLS = 400_000;

/** Builds Koyo unified diff hunks from ACP's `oldText` and `newText`, bounded to `maxBytes`. */
export function diffHunks(
  oldText: string | null | undefined,
  newText: string,
  maxBytes: number = BOUND,
): Hunk[] {
  if (maxBytes <= 0) {
    return [];
  }
  const oldLines = splitLines(oldText ?? "");
  const newLines = splitLines(newText);
  if (oldLines.length === 0 && newLines.length === 0) {
    return [];
  }
  if (oldLines.length === 0) {
    return [addedHunk(newLines, maxBytes)];
  }
  if (newLines.length === 0) {
    return [deletedHunk(oldLines, maxBytes)];
  }
  const bounds = trimCommon(oldLines, newLines);
  const { prefix, suffix } = bounds;
  const midOld = oldLines.slice(prefix, oldLines.length - suffix);
  const midNew = newLines.slice(prefix, newLines.length - suffix);
  if (midOld.length === 0 && midNew.length === 0) {
    return [];
  }
  if (midOld.length * midNew.length > MAX_LCS_CELLS) {
    return [replacementHunk(oldLines, newLines, bounds, maxBytes)];
  }
  const keptPrefix = Math.min(prefix, CONTEXT);
  const keptSuffix = Math.min(suffix, CONTEXT);
  const ops: EditOp[] = [];
  for (let i = prefix - keptPrefix; i < prefix; i += 1) {
    ops.push({ kind: "same", line: oldLines[i] ?? "" });
  }
  ops.push(...middleOps(midOld, midNew));
  for (let i = oldLines.length - suffix; i < oldLines.length - suffix + keptSuffix; i += 1) {
    ops.push({ kind: "same", line: oldLines[i] ?? "" });
  }
  const baseLine = prefix - keptPrefix + 1;
  return boundedPatch(groupHunks(ops, baseLine), maxBytes);
}

/** Builds `-`/`+` preview lines for an approval drawer from the actual changed lines. */
export function previewChange(oldText: string | null | undefined, newText: string): string[] {
  return diffHunks(oldText, newText)
    .flatMap((hunk) => hunk.lines)
    .filter((line) => line.startsWith("-") || line.startsWith("+"));
}

interface EditOp {
  readonly kind: "same" | "del" | "add";
  readonly line: string;
}

interface CommonBounds {
  readonly prefix: number;
  readonly suffix: number;
}

function trimCommon(oldLines: readonly string[], newLines: readonly string[]): CommonBounds {
  let prefix = 0;
  const maxPrefix = Math.min(oldLines.length, newLines.length);
  while (prefix < maxPrefix && oldLines[prefix] === newLines[prefix]) {
    prefix += 1;
  }
  let suffix = 0;
  const maxSuffix = Math.min(oldLines.length - prefix, newLines.length - prefix);
  while (
    suffix < maxSuffix
    && oldLines[oldLines.length - 1 - suffix] === newLines[newLines.length - 1 - suffix]
  ) {
    suffix += 1;
  }
  return { prefix, suffix };
}

function deletedHunk(lines: readonly string[], maxBytes: number): Hunk {
  const kept: string[] = [];
  let room = maxBytes;
  for (const line of lines) {
    const marked = `-${line}`;
    room -= marked.length + 1;
    if (room < 0) {
      kept.push(PATCH_CUT);
      break;
    }
    kept.push(marked);
  }
  return { oldStart: 1, oldLines: lines.length, newStart: 0, newLines: 0, lines: kept };
}

function replacementHunk(
  oldLines: readonly string[],
  newLines: readonly string[],
  bounds: CommonBounds,
  maxBytes: number,
): Hunk {
  const { prefix, suffix } = bounds;
  const keptPrefix = Math.min(prefix, CONTEXT);
  const keptSuffix = Math.min(suffix, CONTEXT);
  const start = prefix - keptPrefix;
  const oldEnd = oldLines.length - suffix + keptSuffix;
  const newEnd = newLines.length - suffix + keptSuffix;
  const kept: string[] = [];
  let room = maxBytes;
  const push = (marked: string): boolean => {
    room -= marked.length + 1;
    if (room < 0) {
      kept.push(PATCH_CUT);
      return false;
    }
    kept.push(marked);
    return true;
  };
  for (let i = start; i < prefix; i += 1) {
    if (!push(` ${oldLines[i] ?? ""}`)) {
      return {
        oldStart: start + 1,
        oldLines: oldEnd - start,
        newStart: start + 1,
        newLines: newEnd - start,
        lines: kept,
      };
    }
  }
  for (let i = prefix; i < oldLines.length - suffix; i += 1) {
    if (!push(`-${oldLines[i] ?? ""}`)) {
      return {
        oldStart: start + 1,
        oldLines: oldEnd - start,
        newStart: start + 1,
        newLines: newEnd - start,
        lines: kept,
      };
    }
  }
  for (let i = prefix; i < newLines.length - suffix; i += 1) {
    if (!push(`+${newLines[i] ?? ""}`)) {
      return {
        oldStart: start + 1,
        oldLines: oldEnd - start,
        newStart: start + 1,
        newLines: newEnd - start,
        lines: kept,
      };
    }
  }
  for (let i = oldLines.length - suffix; i < oldEnd; i += 1) {
    if (!push(` ${oldLines[i] ?? ""}`)) {
      break;
    }
  }
  return {
    oldStart: start + 1,
    oldLines: oldEnd - start,
    newStart: start + 1,
    newLines: newEnd - start,
    lines: kept,
  };
}

function middleOps(oldLines: readonly string[], newLines: readonly string[]): EditOp[] {
  if (oldLines.length === 0) {
    return newLines.map((line): EditOp => ({ kind: "add", line }));
  }
  if (newLines.length === 0) {
    return oldLines.map((line): EditOp => ({ kind: "del", line }));
  }
  return lcsOps(oldLines, newLines);
}

function lcsOps(oldLines: readonly string[], newLines: readonly string[]): EditOp[] {
  const rows = oldLines.length;
  const cols = newLines.length;
  const stride = cols + 1;
  const table = new Uint16Array((rows + 1) * stride);
  for (let i = rows - 1; i >= 0; i -= 1) {
    for (let j = cols - 1; j >= 0; j -= 1) {
      const idx = i * stride + j;
      if (oldLines[i] === newLines[j]) {
        table[idx] = (table[(i + 1) * stride + (j + 1)] ?? 0) + 1;
      } else {
        const down = table[(i + 1) * stride + j] ?? 0;
        const right = table[i * stride + (j + 1)] ?? 0;
        table[idx] = down >= right ? down : right;
      }
    }
  }
  const ops: EditOp[] = [];
  let i = 0;
  let j = 0;
  while (i < rows && j < cols) {
    if (oldLines[i] === newLines[j]) {
      ops.push({ kind: "same", line: oldLines[i] ?? "" });
      i += 1;
      j += 1;
    } else if ((table[(i + 1) * stride + j] ?? 0) >= (table[i * stride + (j + 1)] ?? 0)) {
      ops.push({ kind: "del", line: oldLines[i] ?? "" });
      i += 1;
    } else {
      ops.push({ kind: "add", line: newLines[j] ?? "" });
      j += 1;
    }
  }
  while (i < rows) {
    ops.push({ kind: "del", line: oldLines[i] ?? "" });
    i += 1;
  }
  while (j < cols) {
    ops.push({ kind: "add", line: newLines[j] ?? "" });
    j += 1;
  }
  return ops;
}

function groupHunks(ops: readonly EditOp[], baseLine: number): Hunk[] {
  const ranges = changedRanges(ops);
  const hunks: Hunk[] = [];
  let cursor = 0;
  let oldLine = baseLine;
  let newLine = baseLine;
  for (const [start, end] of ranges) {
    while (cursor < start) {
      const kind = ops[cursor]?.kind;
      if (kind !== "add") {
        oldLine += 1;
      }
      if (kind !== "del") {
        newLine += 1;
      }
      cursor += 1;
    }
    const oldStart = oldLine;
    const newStart = newLine;
    let oldCount = 0;
    let newCount = 0;
    const lines: string[] = [];
    while (cursor < end) {
      const op = ops[cursor];
      cursor += 1;
      if (op === undefined) {
        continue;
      }
      if (op.kind === "same") {
        oldCount += 1;
        newCount += 1;
        oldLine += 1;
        newLine += 1;
        lines.push(` ${op.line}`);
      } else if (op.kind === "del") {
        oldCount += 1;
        oldLine += 1;
        lines.push(`-${op.line}`);
      } else {
        newCount += 1;
        newLine += 1;
        lines.push(`+${op.line}`);
      }
    }
    hunks.push({ oldStart, oldLines: oldCount, newStart, newLines: newCount, lines });
  }
  return hunks;
}

function changedRanges(ops: readonly EditOp[]): [number, number][] {
  const ranges: [number, number][] = [];
  for (let index = 0; index < ops.length; index += 1) {
    if (ops[index]?.kind === "same") {
      continue;
    }
    const start = Math.max(0, index - CONTEXT);
    const end = Math.min(ops.length, index + CONTEXT + 1);
    const prev = ranges.at(-1);
    if (prev !== undefined && start <= prev[1]) {
      prev[1] = Math.max(prev[1], end);
    } else {
      ranges.push([start, end]);
    }
  }
  return ranges;
}

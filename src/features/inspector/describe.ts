/**
 * Unix permission bits as `ls -l` shows them, with the octal value:
 * 0o755 → "rwxr-xr-x (755)", 0o4755 → "rwsr-xr-x (4755)".
 */
export function permissions(mode: number): string {
  const bits = mode & 0o7777;
  const triplet = (shift: number, special: number, mark: string) => {
    const r = bits & (0o4 << shift) ? "r" : "-";
    const w = bits & (0o2 << shift) ? "w" : "-";
    const executable = (bits & (0o1 << shift)) !== 0;
    let x = executable ? "x" : "-";
    if (bits & special) x = executable ? mark : mark.toUpperCase();
    return r + w + x;
  };
  const text = triplet(6, 0o4000, "s") + triplet(3, 0o2000, "s") + triplet(0, 0o1000, "t");
  return `${text} (${bits.toString(8).padStart(3, "0")})`;
}

/**
 * Compressed size as a share of the original, or `null` when it means
 * nothing. Over 100 %, it does not: a solid 7z counts the whole block's
 * packed size on its first file.
 */
export function ratio(size: number | null, packed: number | null): number | null {
  if (size === null || packed === null || size === 0 || packed > size) return null;
  return packed / size;
}

/** Text files hold no NUL byte; a NUL near the start means binary data. */
export function looksBinary(bytes: Uint8Array): boolean {
  return bytes.subarray(0, 4096).includes(0);
}

/** UTF-8, as 7zz gives the bytes; invalid sequences show as � rather than failing. */
export function decodeText(bytes: Uint8Array): string {
  return new TextDecoder("utf-8", { fatal: false }).decode(bytes);
}

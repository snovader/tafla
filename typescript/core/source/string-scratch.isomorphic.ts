// For runs above the loop limit, set() won even on small targets in Firefox.
export const MIN_COPY_TARGET_BYTES = 0;

export function copyRange(
    source: Uint8Array,
    start: number,
    end: number,
    target: Uint8Array,
    position: number
): void {
    target.set(source.subarray(start, end), position);
}

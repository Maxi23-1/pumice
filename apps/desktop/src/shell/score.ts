/** Subsequence match with bonuses for word starts and runs. Higher is better, 0 is no match. */
export function score(needle: string, text: string): number {
  if (!needle) return 1;
  const n = needle.toLowerCase();
  const h = text.toLowerCase();
  const at = h.indexOf(n);
  if (at >= 0) return 1000 - at * 2 - h.length * 0.2 + (at === 0 || h[at - 1] === " " ? 300 : 0);
  let i = 0;
  let total = 0;
  let run = 0;
  for (let j = 0; j < h.length && i < n.length; j++) {
    if (h[j] === n[i]) {
      run++;
      total += 6 + run * 4 + (j === 0 || h[j - 1] === " " ? 14 : 0);
      i++;
    } else run = 0;
  }
  return i === n.length ? total - h.length * 0.2 : 0;
}

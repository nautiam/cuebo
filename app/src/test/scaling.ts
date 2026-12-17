/**
 * How much slower `build(large)` runs than `build(small)`, relative to the size: about 1 for
 * work that grows in step with its input, about large/small for work that grows with its
 * square. Both sizes are timed on the same machine one after the other, so a busy machine
 * does not change the answer the way a fixed time limit would. `build` does the setup and
 * returns the work to time; the best of five runs is kept, to shed the odd pause.
 */
export function growth(build: (size: number) => () => void, small: number, large: number): number {
  const best = (size: number) => {
    const work = build(size);
    let fastest = Number.POSITIVE_INFINITY;
    for (let run = 0; run < 5; run += 1) {
      const started = performance.now();
      work();
      fastest = Math.min(fastest, performance.now() - started);
    }
    // A clock that cannot see the small run would make any ratio meaningless.
    return Math.max(fastest, 0.05);
  };
  return best(large) / best(small) / (large / small);
}

// What every page test finds in place of a browser window (bunfig.toml): nit's store reads its
// first values from it as it loads. A test that is about one of these gives its own.
Object.assign(globalThis, {
  location: { pathname: "/" },
  matchMedia: () => ({ matches: false, addEventListener() {}, removeEventListener() {} }),
  requestAnimationFrame: (run: () => void) => setTimeout(run, 0),
  cancelAnimationFrame: (handle: number) => clearTimeout(handle),
});

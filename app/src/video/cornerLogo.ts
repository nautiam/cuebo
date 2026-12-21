// The brand's placement guide, drawn for a 1080p frame.
const SAFE_SHARE = 0.05;
const HEIGHT_SHARE = 44 / 1080;
const ASPECT = 573.3 / 176;

/** Where the logo goes in a window of that size, in CSS pixels from its top-right corner. */
export function cornerLogoBox(width: number, height: number) {
  const logoHeight = height * HEIGHT_SHARE;
  return {
    top: height * SAFE_SHARE,
    right: width * SAFE_SHARE,
    height: logoHeight,
    width: logoHeight * ASPECT,
  };
}

import { describe, expect, it } from "vitest";
import { paletteFromPixels } from "./creator";

describe("creator palette extraction", () => {
  it("ignores a dominant white edge and keeps separated subject colors", () => {
    const width = 20;
    const height = 20;
    const data = new Uint8ClampedArray(width * height * 4);
    for (let y = 0; y < height; y += 1) for (let x = 0; x < width; x += 1) {
      const index = (y * width + x) * 4;
      const color = x < 5 || x >= 15 || y < 5 || y >= 15
        ? [255, 255, 255]
        : x < 10 ? [22, 112, 108] : y < 10 ? [244, 207, 98] : [48, 42, 70];
      data.set([...color, 255], index);
    }
    const palette = paletteFromPixels(data, width, height, 3);
    expect(palette).toHaveLength(3);
    expect(palette).toContain("#16706c");
    expect(palette).toContain("#f4cf62");
    expect(palette).toContain("#302a46");
  });
});

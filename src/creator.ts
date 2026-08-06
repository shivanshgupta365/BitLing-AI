type ColorBucket = {
  count: number;
  edgeCount: number;
  red: number;
  green: number;
  blue: number;
};

function hex(value: number) {
  return Math.round(value).toString(16).padStart(2, "0");
}

function distance(left: [number, number, number], right: [number, number, number]) {
  return Math.hypot(left[0] - right[0], left[1] - right[1], left[2] - right[2]);
}

export function paletteFromPixels(data: Uint8ClampedArray, width: number, height: number, limit = 4) {
  if (width < 1 || height < 1 || data.length < width * height * 4) return [];
  const buckets = new Map<number, ColorBucket>();
  const stride = Math.max(1, Math.floor(Math.sqrt((width * height) / 18_000)));
  for (let y = 0; y < height; y += stride) {
    for (let x = 0; x < width; x += stride) {
      const index = (y * width + x) * 4;
      const alpha = data[index + 3];
      if (alpha < 96) continue;
      const red = data[index];
      const green = data[index + 1];
      const blue = data[index + 2];
      if (red > 248 && green > 248 && blue > 248) continue;
      const key = (red >> 4) << 8 | (green >> 4) << 4 | (blue >> 4);
      const current = buckets.get(key) ?? { count: 0, edgeCount: 0, red: 0, green: 0, blue: 0 };
      current.count += 1;
      current.red += red;
      current.green += green;
      current.blue += blue;
      if (x < width * 0.07 || x > width * 0.93 || y < height * 0.07 || y > height * 0.93) current.edgeCount += 1;
      buckets.set(key, current);
    }
  }

  const ranked = [...buckets.values()].map((bucket) => {
    const color: [number, number, number] = [bucket.red / bucket.count, bucket.green / bucket.count, bucket.blue / bucket.count];
    const saturation = Math.max(...color) - Math.min(...color);
    const edgeRatio = bucket.edgeCount / bucket.count;
    return { color, score: bucket.count * (1 + saturation / 180) * (edgeRatio > 0.72 ? 0.18 : 1) };
  }).sort((left, right) => right.score - left.score);

  const selected: Array<[number, number, number]> = [];
  for (const candidate of ranked) {
    if (selected.every((color) => distance(color, candidate.color) >= 46)) selected.push(candidate.color);
    if (selected.length >= Math.min(6, Math.max(3, limit))) break;
  }
  for (const candidate of ranked) {
    if (selected.length >= Math.min(3, ranked.length)) break;
    if (!selected.includes(candidate.color)) selected.push(candidate.color);
  }
  return selected.map(([red, green, blue]) => `#${hex(red)}${hex(green)}${hex(blue)}`);
}

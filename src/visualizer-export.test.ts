import {expect, it, vi} from "vitest";
import {canEncodeVideo} from "mediabunny";
import {offlineVideoCodec} from "./visualizer-export";

vi.mock("mediabunny", () => ({
  Quality: class { constructor(public options: unknown) {} },
  canEncodeAudio: async () => true,
  canEncodeVideo: vi.fn(async () => true),
}));

it("keeps high-bitrate 4K movies offline while bounding the uncompressed audio buffer", async () => {
  const config = {fps: 60, bitrate: 40_000_000, hardware: "prefer-hardware"} as const;
  expect(await offlineVideoCodec(2160, 3840, 300, 48000, "mp4", config)).toBe("avc");
  expect(canEncodeVideo).toHaveBeenCalledWith("avc", expect.objectContaining({
    width: 2160, height: 3840, frameRate: 60, hardwareAcceleration: "prefer-hardware",
    quality: {options: {bitrate: 40_000_000, bitrateMode: "variable"}},
  }));
  expect(await offlineVideoCodec(2160, 3840, 1200, 48000, "mp4", config)).toBeNull();
  expect(await offlineVideoCodec(3840, 3840, 30, 48000)).toBeNull();
  expect(await offlineVideoCodec(1921, 1080, 30, 48000)).toBeNull();
  expect(canEncodeVideo).toHaveBeenCalledOnce();
});

it("falls back to WebM when the requested MP4 resolution is unsupported", async () => {
  vi.mocked(canEncodeVideo).mockResolvedValueOnce(false);
  expect(await offlineVideoCodec(3840, 2160, 1, 48000)).toBe("vp9");
});

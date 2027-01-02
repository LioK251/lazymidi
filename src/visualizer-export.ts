import {
  AudioSample, AudioSampleSource, StreamTarget, VideoSample, VideoSampleSource,
  Output, Quality, Mp4OutputFormat, WebMOutputFormat, canEncodeAudio, canEncodeVideo,
} from "mediabunny";

const audioBitrate = 160_000;
const audioSampleRate = 48_000;
const audioQuality = new Quality({bitrate: audioBitrate});
const audioBudget = 384 * 1024 ** 2;
type OfflineCodec = "avc" | "vp9" | "vp8";
type Encoding = {fps: number; bitrate: number; hardware: HardwareAcceleration};
const high: Encoding = {fps: 60, bitrate: 12_000_000, hardware: "no-preference"};

function videoOptions({bitrate, hardware}: Encoding) {
  return {contentHint: "detail", latencyMode: "quality", hardwareAcceleration: hardware,
    quality: new Quality({bitrate, bitrateMode: "variable"})} as const;
}

export async function offlineVideoCodec(width: number, height: number, duration: number, sampleRate: number, format = "mp4", config = high): Promise<OfflineCodec | null> {
  if (!(duration > 0 && sampleRate > 0 && duration * sampleRate * 8 <= audioBudget) ||
      ![width, height].every(n => Number.isInteger(n) && n >= 2 && n <= 3840 && n % 2 === 0) || width * height > 3840 * 2160 ||
      !(config.fps >= 1 && config.fps <= 120 && config.bitrate >= 1e6 && config.bitrate <= 150e6)) return null;
  const audio = {numberOfChannels: 2, sampleRate: audioSampleRate, quality: audioQuality};
  const video = (codec: OfflineCodec) => canEncodeVideo(codec, {width, height, frameRate: config.fps, ...videoOptions(config)});
  if (format === "mp4" && await canEncodeAudio("aac", audio) && await video("avc")) return "avc";
  if (!await canEncodeAudio("opus", audio)) return null;
  for (const codec of ["vp9", "vp8"] as const) {
    if (await video(codec)) return codec;
  }
  return null;
}

export async function renderOfflineVideo({canvas, codec, audio, duration, signal, draw, progress, config = high}: {
  canvas: HTMLCanvasElement; codec: OfflineCodec; audio: AudioBuffer; duration: number; signal: AbortSignal;
  draw: (time: number) => void; progress: (percent: number) => void; config?: Encoding;
}) {
  const frameRate = config.fps;
  const mp4 = codec === "avc";
  const type = mp4 ? "video/mp4" : "video/webm";
  // The muxer seeks back to patch headers. Blob slices avoid holding the entire movie in a JS buffer.
  let file = new Blob();
  const target = new StreamTarget(new WritableStream({
    write({data, position}) {
      if (position > file.size) throw new Error("Video output is missing a segment.");
      file = new Blob([file.slice(0, position), data, file.slice(position + data.byteLength)], {type});
    },
  }), {chunked: true, chunkSize: 4 * 1024 ** 2});
  const output = new Output({format: mp4 ? new Mp4OutputFormat({fastStart: false}) : new WebMOutputFormat(), target});
  const video = new VideoSampleSource({codec, ...videoOptions(config), keyFrameInterval: 3});
  const sound = new AudioSampleSource({codec: mp4 ? "aac" : "opus", quality: audioQuality, transform: {sampleRate: audioSampleRate}});
  output.addVideoTrack(video, {frameRate});
  output.addAudioTrack(sound);
  const abort = () => { void output.cancel().catch(() => {}); };
  signal.addEventListener("abort", abort, {once: true});
  try {
    signal.throwIfAborted();
    await output.start();
    await Promise.all([
      (async () => {
        const frames = Math.ceil(duration * frameRate);
        let lastProgress = -1, lastYield = performance.now();
        for (let index = 0; index < frames; index++) {
          signal.throwIfAborted();
          const time = index / frameRate;
          draw(time);
          // VideoFrame can read the child iframe's canvas directly. CanvasSource requires a same-realm copy.
          const timestamp = Math.round(time * 1e6);
          const sample = new VideoSample(new VideoFrame(canvas, {timestamp, alpha: "discard",
            duration: Math.max(1, Math.round(Math.min((index + 1) / frameRate, duration) * 1e6) - timestamp)}));
          try { await video.add(sample); } finally { sample.close(); }
          const percent = Math.floor(index / frames * 100);
          if (percent !== lastProgress) { progress(percent); lastProgress = percent; }
          if (performance.now() - lastYield >= 100) {
            await new Promise(resolve => setTimeout(resolve, 0));
            lastYield = performance.now();
          }
        }
        video.close();
      })(),
      (async () => {
        const channels = [audio.getChannelData(0), audio.getChannelData(1)];
        const sampleRate = audio.sampleRate;
        for (let start = 0; start < audio.length; start += sampleRate) {
          signal.throwIfAborted();
          const end = Math.min(start + sampleRate, audio.length);
          const data = new Float32Array(2 * (end - start));
          data.set(channels[0].subarray(start, end));
          data.set(channels[1].subarray(start, end), end - start);
          const sample = new AudioSample({data, format: "f32-planar", numberOfChannels: 2, sampleRate, timestamp: start / sampleRate});
          try { await sound.add(sample); } finally { sample.close(); }
        }
        sound.close();
      })(),
    ]);
    signal.throwIfAborted();
    await output.finalize();
    signal.throwIfAborted();
    if (!file.size) throw new Error("No video was produced.");
    return file;
  } finally {
    signal.removeEventListener("abort", abort);
    if (output.state !== "finalized") await output.cancel().catch(() => {});
  }
}

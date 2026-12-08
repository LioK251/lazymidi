"""Export a Transkun 2.0-compatible checkpoint for LazyMIDI. Run in a developer environment."""

import argparse
import json
import math
import tempfile
from pathlib import Path
from unittest.mock import patch

import numpy as np
import onnx
import onnxruntime
import torch
from transkun.ModelTransformer import Config, TransKun


class ScoreGraph(torch.nn.Module):
    def __init__(self, model):
        super().__init__()
        self.backbone = model.backbone
        self.scorer = model.scorer
        self.register_buffer("pitches", torch.tensor(model.targetMIDIPitch))

    def forward(self, features):
        context = self.backbone(features, outputIndices=self.pitches)
        scores, _ = self.scorer(context)
        return scores[:, :, 0, :], context[0]


class AttributeGraph(torch.nn.Module):
    def __init__(self, model):
        super().__init__()
        self.velocity = model.velocityPredictor
        self.timing = model.refinedOFPredictor

    def forward(self, attributes):
        return self.velocity(attributes), self.timing(attributes)


def load(checkpoint, conf_file):
    definition = json.loads(conf_file.read_text(encoding="utf-8-sig"))["Model"]
    if definition.get("module") != "transkun.ModelTransformer" or definition.get("configClassName", "Config") != "Config":
        raise ValueError("Only Transkun ModelTransformer 2.0 checkpoints are supported.")
    conf = Config()
    overrides = definition["config"]
    if not isinstance(overrides, dict) or overrides.keys() - vars(conf).keys():
        raise ValueError("The model config contains unsupported parameters.")
    vars(conf).update(overrides)
    required = dict(fs=44100, windowSize=4096, hopSize=1024, n_mels=229, nExtraWins=5,
                    segmentSizeInSecond=16, segmentHopSizeInSecond=8, useInnerProductScorer=True)
    if any(getattr(conf, k) != v for k, v in required.items()) or conf.baseSize * conf.scoringExpansionFactor != 256:
        raise ValueError("Unsupported architecture. Expected the 2.0 feature, context and interval dimensions.")
    model = TransKun(conf)
    model.backbone.useGradientCheckpoint = False
    weights = torch.load(checkpoint, map_location="cpu", weights_only=True)
    state = weights.get("best_state_dict", weights.get("state_dict", weights))
    model.load_state_dict(state, strict=True)
    return model.eval()


def attention(q, k, v):
    # Spell out the model's unmasked attention using ONNX operators that accept axial batches.
    scaled = q / math.sqrt(q.shape[-1])
    return (scaled @ k.transpose(-2, -1)).softmax(dim=-1) @ v


def diagonal(values):
    positions = torch.arange(values.shape[-1], device=values.device)
    return values.unsqueeze(-1) * (positions[:, None] == positions[None, :])


def export_graph(module, path, input_name, outputs, axes, inputs):
    with (patch.object(torch.nn.functional, "scaled_dot_product_attention", attention),
          patch.object(torch, "diag_embed", diagonal)):
        torch.onnx.export(module, (inputs[0],), str(path), input_names=[input_name], output_names=outputs,
                          dynamic_axes=axes, opset_version=17, dynamo=False, external_data=False)
    onnx.checker.check_model(str(path))
    options = onnxruntime.SessionOptions()
    options.intra_op_num_threads = 2
    session = onnxruntime.InferenceSession(str(path), sess_options=options, providers=["CPUExecutionProvider"])
    for sample in inputs:
        for native, converted in zip(module(sample), session.run(outputs, {input_name: sample.numpy()})):
            np.testing.assert_allclose(converted, native.numpy(), rtol=2e-4, atol=2e-3,
                                       err_msg=f"{path.name} differs from PyTorch")


def export(checkpoint, config, destination):
    if destination.exists():
        raise ValueError(f"Output path already exists: {destination}")
    destination.parent.mkdir(parents=True, exist_ok=True)
    torch.manual_seed(0)
    torch.set_num_threads(2)
    model = load(checkpoint, config)
    pitches = np.array(model.targetMIDIPitch, dtype="<i4")
    if pitches.tolist() != [-64, -67, *range(21, 109)]:
        raise ValueError("Unsupported piano/pedal map.")
    with torch.inference_mode(), tempfile.TemporaryDirectory(dir=destination.parent) as scratch:
        out = Path(scratch) / "model"
        out.mkdir()
        frontend = model.framewiseFeatureExtractor
        extractor = frontend.spectrogramExtractor
        windows = torch.vstack((extractor.win, extractor.winGen.get().T)).numpy()
        filters = frontend.freq2mels.numpy()
        if filters.shape != (2049, 229) or windows.shape != (6, 4096) or not frontend.log or not frontend.toMono or frontend.eps != 1e-5:
            raise ValueError("Unsupported audio feature extractor.")
        windows.astype("<f4").tofile(out / "windows.f32")
        filters.astype("<f4").tofile(out / "freq2mels.f32")
        pitches.tofile(out / "symbols.i32")
        params = dict(fs=model.fs, windowSize=model.windowSize, hopSize=model.hopSize, nMels=229,
                      nWindows=6, rfftBins=2049, nSymbols=90, eps=frontend.eps,
                      fMin=model.conf.f_min, fMax=model.conf.f_max,
                      segmentSizeSeconds=model.segmentSizeInSecond, segmentHopSeconds=model.segmentHopSizeInSecond)
        (out / "params.json").write_text(json.dumps(params, indent=2) + "\n", encoding="utf-8")
        export_graph(ScoreGraph(model).eval(), out / "transkun.onnx", "featuresBatch", ["S", "ctx"],
                     {"featuresBatch": {1: "frames"}, "S": {0: "frames", 1: "frames"}, "ctx": {1: "frames"}},
                     [torch.randn(1, size, 229, 6) for size in (64, 93)])
        export_graph(AttributeGraph(model).eval(), out / "transkun-heads.onnx", "attr", ["velLogits", "ofRaw"],
                     {name: {0: "intervals"} for name in ("attr", "velLogits", "ofRaw")},
                     [torch.randn(size, 768) for size in (5, 11)])
        out.rename(destination)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--checkpoint", required=True, type=Path)
    parser.add_argument("--config", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    export(args.checkpoint, args.config, args.output)
    print(f"Validated six native model assets in {args.output}")

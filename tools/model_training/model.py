"""Trainable, weight-preserving reconstruction of the supplied canvas FCN.

The original seven outputs are preserved. A separate supervised head separates
dynamic neutral fills from their static contours. No runtime model is replaced
by this module.
"""
from copy import deepcopy
from pathlib import Path

import numpy as np
import onnx
import torch
from onnx import helper, numpy_helper
from torch import nn
from torch.nn import functional as F


CLASSES = (
    "background_canvas", "static_pipe_equip", "static_text_label",
    "dynamic_value_box", "dynamic_mode_badge", "alarm_indicator",
    "process_symbol",
)
LAYERS = {
    "conv1": (3, 20, 3, 1), "convctx": (80, 20, 1, 1),
    "conv2": (20, 32, 3, 2), "conv3": (32, 20, 3, 4),
    "conv4": (20, 7, 1, 1), "ref1": (10, 20, 3, 1),
    "ref2": (20, 24, 3, 2), "ref3": (24, 20, 3, 4),
    "ref4": (20, 7, 1, 1),
}


class CanvasFCN(nn.Module):
    def __init__(self, baseline: Path, add_fill: bool = True, head_channels=(16,8)):
        super().__init__()
        self.baseline_path = str(baseline)
        self.add_fill = add_fill
        graph = onnx.load(str(baseline))
        onnx.checker.check_model(graph)
        if [i.name for i in graph.graph.input] != ["input"] or [o.name for o in graph.graph.output] != ["probs"]:
            raise ValueError("Unsupported baseline input/output contract")
        if not any("rres" in n.output for n in graph.graph.node):
            raise ValueError("Missing original refinement feature output")
        if {n.op_type for n in graph.graph.node} != {
            "Conv", "Relu", "AveragePool", "Concat", "Add", "Softmax"
        }:
            raise ValueError("Unsupported baseline architecture")
        weights = {w.name: numpy_helper.to_array(w).copy() for w in graph.graph.initializer}
        self.layers = nn.ModuleDict()
        for name, (inputs, outputs, kernel, dilation) in LAYERS.items():
            layer = nn.Conv2d(inputs, outputs, kernel,
                              padding=(kernel // 2) * dilation, dilation=dilation)
            if tuple(weights[name + "_w"].shape) != tuple(layer.weight.shape):
                raise ValueError(f"Unexpected shape for {name}")
            with torch.no_grad():
                layer.weight.copy_(torch.from_numpy(weights[name + "_w"]))
                layer.bias.copy_(torch.from_numpy(weights[name + "_b"]))
            self.layers[name] = layer
        if add_fill:
            self.register_buffer("fill_mean",torch.zeros(1,23,1,1))
            self.register_buffer("fill_scale",torch.ones(1,23,1,1))
            self.fill = nn.Sequential(
                nn.Conv2d(23, head_channels[0], 3, padding=1), nn.ReLU(),
                nn.Conv2d(head_channels[0], head_channels[1], 3, padding=2, dilation=2), nn.ReLU(),
                nn.Conv2d(head_channels[1], 1, 1),
            )
            nn.init.constant_(self.fill[-1].bias, -3.)

    def backbone(self, x):
        c = self.layers
        r1 = F.relu(c["conv1"](x))
        p1 = F.avg_pool2d(r1, 9, 1, 4, count_include_pad=True)
        p2 = F.avg_pool2d(p1, 9, 1, 4, count_include_pad=True)
        ph = F.avg_pool2d(r1, (1, 21), 1, (0, 10), count_include_pad=True)
        pv = F.avg_pool2d(r1, (21, 1), 1, (10, 0), count_include_pad=True)
        context = F.relu(c["convctx"](torch.cat((p1, p2, ph, pv), 1)))
        r2 = F.relu(c["conv2"](r1))
        r3 = F.relu(c["conv3"](r2))
        logits = c["conv4"](r1 + r3 + context)
        rr1 = F.relu(c["ref1"](torch.cat((x, logits.softmax(1)), 1)))
        rr2 = F.relu(c["ref2"](rr1))
        rr3 = F.relu(c["ref3"](rr2))
        features = rr1 + rr3
        logits = logits + c["ref4"](features)
        return logits, features

    def forward(self, x):
        logits, features = self.backbone(x)
        return (logits, self.fill_logits(torch.cat((x, features), 1))) if self.add_fill else logits

    def fill_logits(self, features):
        return self.fill((features-self.fill_mean)/self.fill_scale)

    def freeze_backbone(self):
        for parameter in self.layers.parameters():
            parameter.requires_grad_(False)

    def save_onnx(self, destination: Path):
        """Keep the baseline's opset/IR and replace only trained initializers.

        A separate Conv head exposes fill probabilities. This avoids
        an exporter rewriting the proven dynamic-shape graph or pooling pads.
        ONNX checker and independent runtime parity remain mandatory.
        """
        model = deepcopy(onnx.load(self.baseline_path))
        learned = {}
        for name, layer in self.layers.items():
            learned[name + "_w"] = layer.weight.detach().cpu().numpy()
            learned[name + "_b"] = layer.bias.detach().cpu().numpy()
        for i, parameter in enumerate(model.graph.initializer):
            if parameter.name in learned:
                model.graph.initializer[i].CopyFrom(
                    numpy_helper.from_array(learned[parameter.name], parameter.name)
                )
        if self.add_fill:
            model.graph.node.append(helper.make_node("Concat", ["input", "rres"], ["fill_in"], axis=1))
            model.graph.initializer.extend([
                numpy_helper.from_array(self.fill_mean.detach().cpu().numpy(),"fill_mean"),
                numpy_helper.from_array(self.fill_scale.detach().cpu().numpy(),"fill_scale"),
            ])
            model.graph.node.extend([
                helper.make_node("Sub",["fill_in","fill_mean"],["fill_centered"]),
                helper.make_node("Div",["fill_centered","fill_scale"],["fill_normalized"]),
            ])
            previous = "fill_normalized"
            for index, module in enumerate([self.fill[0], self.fill[2], self.fill[4]]):
                name = f"fill{index + 1}"
                model.graph.initializer.extend([
                    numpy_helper.from_array(module.weight.detach().cpu().numpy(), name + "_w"),
                    numpy_helper.from_array(module.bias.detach().cpu().numpy(), name + "_b"),
                ])
                output = name + "_out"
                padding = module.padding[0]
                model.graph.node.append(helper.make_node(
                    "Conv", [previous, name + "_w", name + "_b"], [output],
                    kernel_shape=list(module.kernel_size), pads=[padding] * 4,
                    strides=[1, 1], dilations=list(module.dilation),
                ))
                if index < 2:
                    activated = name + "_relu"
                    model.graph.node.append(helper.make_node("Relu", [output], [activated]))
                    previous = activated
                else:
                    model.graph.node.append(helper.make_node("Sigmoid", [output], ["fill_probs"]))
            model.graph.output.append(helper.make_tensor_value_info(
                "fill_probs", onnx.TensorProto.FLOAT, ["batch", 1, "height", "width"]
            ))
        model.producer_name = "HMI Migration Tool local training"
        onnx.checker.check_model(model, full_check=True)
        destination.parent.mkdir(parents=True, exist_ok=True)
        onnx.save(model, str(destination))


def rgb_tensor(image):
    return torch.from_numpy(np.asarray(image, dtype=np.float32).copy().transpose(2, 0, 1) / 255.)


def from_checkpoint(baseline, checkpoint):
    """Read both the original pilot and normalized/wider heads strictly."""
    state=dict(checkpoint["state_dict"])
    if ("fill_mean" in state)!=("fill_scale" in state):
        raise ValueError("Incomplete feature normalization in checkpoint")
    widths=(state["fill.0.weight"].shape[0],state["fill.2.weight"].shape[0])
    model=CanvasFCN(baseline,head_channels=widths)
    for name in ["fill_mean","fill_scale"]:
        state.setdefault(name,getattr(model,name).clone())
    model.load_state_dict(state)
    if not torch.isfinite(model.fill_mean).all() or not torch.isfinite(model.fill_scale).all() or (model.fill_scale<=0).any():
        raise ValueError("Invalid feature normalization in checkpoint")
    return model

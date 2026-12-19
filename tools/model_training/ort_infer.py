"""Independent ONNX Runtime CPU validation; does not import the trainer."""
import argparse
import json
import time
from pathlib import Path

import numpy as np
import onnxruntime as ort


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("model", type=Path)
    parser.add_argument("inputs", type=Path)
    parser.add_argument("outputs", type=Path)
    parser.add_argument("--threads", type=int, default=4)
    parser.add_argument("--output", action="append", help="Only materialize named outputs")
    args = parser.parse_args()
    options = ort.SessionOptions()
    options.intra_op_num_threads = args.threads
    options.inter_op_num_threads = 1
    session = ort.InferenceSession(str(args.model), options, providers=["CPUExecutionProvider"])
    inputs = np.load(args.inputs, allow_pickle=False)
    results = {}
    times = {}
    for key in inputs.files:
        before = time.perf_counter()
        names = args.output or [output.name for output in session.get_outputs()]
        for name, value in zip(names, session.run(names, {"input": inputs[key].astype(np.float32)})):
            results[key + "__" + name] = value
        times[key] = (time.perf_counter() - before) * 1000
    args.outputs.parent.mkdir(parents=True, exist_ok=True)
    np.savez_compressed(args.outputs, **results)
    args.outputs.with_suffix(".runtime.json").write_text(json.dumps({
        "runtime": ort.__version__, "provider": session.get_providers(),
        "threads": args.threads, "milliseconds": times,
    }, indent=2), encoding="utf-8")


if __name__ == "__main__":
    main()

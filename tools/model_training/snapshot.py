"""Export an immutable completed checkpoint for validation-only experiments."""
import argparse
import hashlib
import json
from pathlib import Path
import torch

from model import CanvasFCN,from_checkpoint


def main():
    p=argparse.ArgumentParser()
    p.add_argument("root",type=Path)
    p.add_argument("training",type=Path)
    p.add_argument("output",type=Path)
    a=p.parse_args()
    torch.set_num_threads(4)
    checkpoint=torch.load(a.training/'best.pt',map_location='cpu',weights_only=True)
    baseline=a.root/'baseline/canvas_v10.onnx'
    model=from_checkpoint(baseline,checkpoint).eval()
    original=CanvasFCN(baseline,add_fill=False)
    if not all(torch.equal(v,original.layers.state_dict()[k]) for k,v in model.layers.state_dict().items()):
        raise ValueError('Semantic weights changed')
    a.output.mkdir(parents=True,exist_ok=False)
    torch.save(checkpoint,a.output/'best.pt')
    model.save_onnx(a.output/'canvas_fill_candidate.onnx')
    run=dict(checkpoint['run'])
    history=json.loads((a.training/'history.json').read_text())
    run.update({'selected_epoch':checkpoint['epoch'],'validation':checkpoint['validation'],
        'epochs_observed':len(history),'seconds':history[-1]['seconds'],
        'onnx_sha256':hashlib.sha256((a.output/'canvas_fill_candidate.onnx').read_bytes()).hexdigest(),
        'semantic_weights_unchanged':True,'purpose':'validation_only_checkpoint_snapshot'})
    (a.output/'run.json').write_text(json.dumps(run,indent=2))
    (a.output/'history.json').write_text(json.dumps(history,indent=2))
    print(json.dumps(run,indent=2),flush=True)


if __name__=='__main__':main()

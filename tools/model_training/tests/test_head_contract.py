"""Synthetic initializer/serialization checks; real runtime parity is separate."""
from pathlib import Path
import sys
import tempfile
import unittest

import numpy as np
import onnx
from onnx import helper,numpy_helper,TensorProto
import torch

sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from model import CanvasFCN,LAYERS,from_checkpoint
from train import metrics


def initializer_fixture(path):
    weights=[]
    for name,(inputs,outputs,kernel,_) in LAYERS.items():
        weights.extend([
            numpy_helper.from_array(np.full((outputs,inputs,kernel,kernel),.001,np.float32),name+'_w'),
            numpy_helper.from_array(np.zeros(outputs,np.float32),name+'_b')])
    nodes=[helper.make_node('Conv',['input','conv1_w','conv1_b'],['pre'],pads=[1]*4),
           helper.make_node('Relu',['pre'],['r']),
           helper.make_node('AveragePool',['r'],['p'],kernel_shape=[1,1]),
           helper.make_node('Concat',['r','p'],['unused_context'],axis=1),
           helper.make_node('Add',['r','p'],['rres']),
           helper.make_node('Conv',['rres','conv4_w','conv4_b'],['logits']),
           helper.make_node('Softmax',['logits'],['probs'],axis=1)]
    graph=helper.make_graph(nodes,'neutral_initializer_fixture',
        [helper.make_tensor_value_info('input',TensorProto.FLOAT,['n',3,'h','w'])],
        [helper.make_tensor_value_info('probs',TensorProto.FLOAT,['n',7,'h','w'])],weights)
    model=helper.make_model(graph,opset_imports=[helper.make_opsetid('',13)])
    onnx.save(model,path)


class HeadContract(unittest.TestCase):
    def test_legacy_checkpoint_has_identity_normalization_and_strict_weights(self):
        with tempfile.TemporaryDirectory() as tmp:
            path=Path(tmp)/'baseline.onnx';initializer_fixture(path)
            original=CanvasFCN(path)
            state={k:v for k,v in original.state_dict().items() if k not in {'fill_mean','fill_scale'}}
            loaded=from_checkpoint(path,{'state_dict':state})
            self.assertTrue(torch.equal(loaded.fill_mean,torch.zeros_like(loaded.fill_mean)))
            self.assertTrue(torch.equal(loaded.fill_scale,torch.ones_like(loaded.fill_scale)))
            for key,value in original.layers.state_dict().items():self.assertTrue(torch.equal(value,loaded.layers.state_dict()[key]))

    def test_wider_normalized_head_exports_statistics_and_preserves_semantics(self):
        with tempfile.TemporaryDirectory() as tmp:
            path=Path(tmp)/'baseline.onnx';initializer_fixture(path)
            torch.set_num_threads(1)
            original=CanvasFCN(path,add_fill=False).eval()
            candidate=CanvasFCN(path,head_channels=(32,16)).eval()
            candidate.fill_mean.fill_(.25);candidate.fill_scale.fill_(2.)
            loaded=from_checkpoint(path,{'state_dict':candidate.state_dict()}).eval()
            x=torch.rand(1,3,24,32)
            with torch.no_grad():
                self.assertTrue(torch.equal(original(x),loaded(x)[0]))
                self.assertTrue(torch.equal(candidate(x)[1],loaded(x)[1]))
            destination=Path(tmp)/'candidate.onnx';loaded.save_onnx(destination)
            model=onnx.load(destination);onnx.checker.check_model(model,full_check=True)
            initializers={i.name:numpy_helper.to_array(i) for i in model.graph.initializer}
            self.assertTrue((initializers['fill_mean']==.25).all())
            self.assertTrue((initializers['fill_scale']==2.).all())
            self.assertEqual([o.name for o in model.graph.output],['probs','fill_probs'])

    def test_partial_or_invalid_normalization_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            path=Path(tmp)/'baseline.onnx';initializer_fixture(path)
            state=CanvasFCN(path).state_dict()
            partial=dict(state);del partial['fill_scale']
            with self.assertRaisesRegex(ValueError,'Incomplete'):from_checkpoint(path,{'state_dict':partial})
            state['fill_scale'].zero_()
            with self.assertRaisesRegex(ValueError,'Invalid'):from_checkpoint(path,{'state_dict':state})

    def test_object_metric_counts_false_selected_preservation_controls(self):
        class Echo:
            def fill_logits(self,x):return x[:,:1]
        def example(value,action):
            return (torch.full((23,4,4),float(value)),torch.full((1,4,4),1 if action=='fill' else 0,dtype=torch.uint8),
                    'synthetic',action,torch.ones((1,4,4),dtype=torch.bool),torch.ones((1,4,4),dtype=torch.bool))
        good=metrics(Echo(),[example(4,'fill'),example(-4,'preserve')])
        self.assertEqual(good['object_f2'],1.)
        self.assertEqual(good['negative_objects_touched'],0)
        wrong=metrics(Echo(),[example(4,'fill'),example(4,'preserve')])
        self.assertEqual(wrong['negative_objects_touched'],1)
        self.assertLess(wrong['object_precision'],1.)


if __name__=='__main__':unittest.main()

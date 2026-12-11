"""Generate a tiny, untrained ONNX contract fixture using the protobuf wire format.

The graph returns a background distribution using a zero-weight 1x1 Conv and Softmax.
It is a format/inference fixture only, never a production segmentation model.
"""
from pathlib import Path
import hashlib, json, struct

ROOT = Path(__file__).resolve().parents[1]
def varint(value):
    out=bytearray()
    while value > 127:
        out.append((value & 127)|128);value >>= 7
    out.append(value);return bytes(out)
def integer(field,value):return varint(field << 3)+varint(value)
def blob(field,value):
    if isinstance(value,str):value=value.encode()
    return varint((field << 3)|2)+varint(len(value))+value
def tensor(name,dims,values):
    return b"".join(integer(1,d) for d in dims)+integer(2,1)+blob(8,name)+blob(9,struct.pack("<"+"f"*len(values),*values))
def info(name,channels):
    shape=b"".join(blob(1,integer(1,d) if isinstance(d,int) else blob(2,d)) for d in [1,channels,"H","W"])
    return blob(1,name)+blob(2,blob(1,integer(1,1)+blob(2,shape)))
def generate():
    folder=ROOT/'tests/fixtures';folder.mkdir(parents=True,exist_ok=True)
    node1=blob(1,"input")+blob(1,"weight")+blob(1,"bias")+blob(2,"scores")+blob(4,"Conv")
    attribute=blob(1,"axis")+integer(3,1)+integer(20,2)
    node2=blob(1,"scores")+blob(2,"probs")+blob(4,"Softmax")+blob(5,attribute)
    graph=blob(1,node1)+blob(1,node2)+blob(2,"neutral_contract_fixture")+blob(5,tensor("weight",[7,3,1,1],[0.]*21))+blob(5,tensor("bias",[7],[4.]+[0.]*6))+blob(11,info("input",3))+blob(12,info("probs",7))
    data=integer(1,8)+blob(2,"HMI Migration Tool synthetic fixture")+blob(7,graph)+blob(8,integer(2,13))
    name='hmi_canvas_seg_synthetic.onnx';(folder/name).write_bytes(data)
    roles=['background','pipe_equipment','static_text','dynamic_value','dynamic_mode','alarm','process_symbol']
    actions=['preserve_background','preserve_static','preserve_static','remove_value','remove_status','remove_alarm','preserve_static']
    contract={'schema':1,'model_file':name,'model_sha256':hashlib.sha256(data).hexdigest(),'input_name':'input','output_name':'probs','license':'MIT','author':'HMI Migration Tool synthetic fixture','redistributable':False,'classes':[{'id':i,'name':r,'role':r,'action':actions[i]} for i,r in enumerate(roles)]}
    (folder/'hmi_canvas_seg_synthetic.json').write_text(json.dumps(contract,indent=2)+'\n',encoding='utf-8')
if __name__=='__main__':generate()

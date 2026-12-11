"""Validate a neutral optional segmentation contract without downloading weights."""
from pathlib import Path
import hashlib, json

MODEL = "hmi_canvas_seg.onnx"
CONTRACT = "hmi_canvas_seg.json"
ACTIONS = {
    "background": "preserve_background", "pipe_equipment": "preserve_static",
    "static_text": "preserve_static", "process_symbol": "preserve_static",
    "dynamic_value": "remove_value", "dynamic_mode": "remove_status", "alarm": "remove_alarm",
}

def validate_contract(data, expected_filename=MODEL):
    if len(data) > 1024 * 1024:
        raise ValueError("Segmentation contract exceeds 1 MiB")
    contract = json.loads(data)
    if contract.get("schema") != 1 or contract.get("model_file") != expected_filename:
        raise ValueError("Invalid segmentation schema or model filename")
    for key in ("author", "license", "input_name", "output_name"):
        if not isinstance(contract.get(key), str) or not contract[key].strip():
            raise ValueError(f"Missing contract field: {key}")
    sha = contract.get("model_sha256", "")
    if len(sha) != 64 or any(c not in "0123456789abcdefABCDEF" for c in sha):
        raise ValueError("Invalid segmentation model SHA-256")
    classes = contract.get("classes", [])
    if not classes or len(classes) > 64:
        raise ValueError("Invalid segmentation classes")
    if sorted(c.get("id", -1) for c in classes) != list(range(len(classes))):
        raise ValueError("Class IDs must be unique and contiguous")
    for item in classes:
        if not item.get("name") or ACTIONS.get(item.get("role")) != item.get("action"):
            raise ValueError("Invalid segmentation role/action")
    if not any(c.get("role") == "background" for c in classes):
        raise ValueError("Missing background class")
    return contract

def optional_files(directory, redistribution=False):
    directory = Path(directory)
    model, metadata = directory / MODEL, directory / CONTRACT
    if not model.exists() and not metadata.exists():
        return []
    if not model.is_file() or not metadata.is_file():
        raise ValueError("Optional segmentation requires both model and contract")
    if model.stat().st_size > 512 * 1024 * 1024:
        raise ValueError("Optional segmentation model exceeds 512 MiB")
    contract = validate_contract(metadata.read_bytes())
    if hashlib.sha256(model.read_bytes()).hexdigest() != contract["model_sha256"].lower():
        raise ValueError("Optional segmentation model integrity failure")
    if redistribution and not contract.get("redistributable", False):
        return []
    return [model, metadata]

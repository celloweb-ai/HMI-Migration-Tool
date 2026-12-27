import hashlib
import json
from pathlib import Path
import sys
import tempfile
import unittest

import numpy as np
import cv2
from PIL import Image, ImageDraw

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from annotate import compile_labels, neutral_components
from compare import apply_prediction, candidates, protect_recognized_text, edit_support, dependency_hashes, require_frozen_dependencies
from train import cache_split, patch, component_mask_patch


class TrainingContract(unittest.TestCase):
    def fixture(self, root):
        (root / "images").mkdir()
        (root / "proposals-v2").mkdir()
        rgb = np.full((128,128,3),192,np.uint8)
        rgb[30:48,40:60] = 128
        Image.fromarray(rgb).save(root / "images/sample.png")
        _,labels,stats,_ = neutral_components(rgb)
        index = int(labels[35,45])
        x,y,w,h,area = map(int,stats[index])
        proposal = {"id":"sample-c1","sample":"sample","split":"train",
                    "bbox":[x,y,w,h],"area":area,"component_id":index}
        manifest = {"samples":[{"id":"sample","split":"train","image":"images/sample.png",
                                "rgb_sha256":hashlib.sha256(rgb.tobytes()).hexdigest()}]}
        (root / "manifest.json").write_text(json.dumps(manifest))
        proposals = root / "proposals-v2/components.json"
        proposals.write_text(json.dumps([proposal]))
        review = {"reviewer":"synthetic-test","source_only_review":True,
                  "proposal_sha256":hashlib.sha256(proposals.read_bytes()).hexdigest(),
                  "decisions":{"sample-c1":{"action":"fill","reason":"Reviewed synthetic surface","preserve_component_rim":True}}}
        (root / "review.json").write_text(json.dumps(review))
        return review

    def test_partial_annotations_do_not_treat_unreviewed_background_as_negative(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            self.fixture(root)
            result = compile_labels(root,root / "review.json")
            target = np.asarray(Image.open(root / "labels/sample.png"))
            self.assertEqual(int(target[35,45]),1)
            self.assertEqual(int(target[29,39]),0)
            self.assertEqual(int(target[30,40]),0)
            self.assertEqual(int(target[5,5]),255)
            self.assertEqual(set(np.unique(target)),{0,1,255})
            self.assertIn("sample",result["label_sha256"])

    def test_missing_review_and_changed_source_are_rejected(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            review = self.fixture(root)
            review["decisions"] = {}
            (root / "review.json").write_text(json.dumps(review))
            with self.assertRaisesRegex(ValueError,"explicit"):
                compile_labels(root,root / "review.json")
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            self.fixture(root)
            Image.new("RGB",(128,128),"white").save(root / "images/sample.png")
            with self.assertRaisesRegex(ValueError,"Source changed"):
                compile_labels(root,root / "review.json")

    def test_changed_proposals_cannot_reuse_a_review(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            self.fixture(root)
            path = root / "proposals-v2/components.json"
            path.write_text(path.read_text()+" ")
            with self.assertRaisesRegex(ValueError,"Proposals changed"):
                compile_labels(root,root / "review.json")

    def test_fill_label_cannot_silently_include_its_structural_rim(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            review = self.fixture(root)
            del review["decisions"]["sample-c1"]["preserve_component_rim"]
            (root / "review.json").write_text(json.dumps(review))
            with self.assertRaisesRegex(ValueError,"preserve the component rim"):
                compile_labels(root,root / "review.json")

    def test_trainer_cannot_open_test_split(self):
        with self.assertRaisesRegex(ValueError,"cannot access test"):
            cache_split(Path("unused"),"test",None,{}, {})

    def test_patch_padding_preserves_source_pixel_coordinates(self):
        image = Image.new("L",(20,20),100)
        image.putpixel((0,0),7)
        result = np.asarray(patch(image,[0,0,4,4],size=16,fill=255))
        self.assertEqual(int(result[6,6]),7)
        self.assertEqual(int(result[0,0]),255)

    def test_rgb_padding_is_neutral_at_all_image_edges(self):
        source=Image.new("RGB",(10,10),(70,80,90))
        for box in [[0,0,2,2],[8,0,2,2],[0,8,2,2],[8,8,2,2]]:
            padded=np.asarray(patch(source,box,size=32))
            self.assertTrue(np.array_equal(padded[0,0],[192,192,192]))
            self.assertTrue(np.array_equal(padded[16,16],[70,80,90]))

    def test_local_component_erosion_matches_native_canvas_edges_and_holes(self):
        for box in [[0,0,21,19],[30,0,21,19],[0,30,21,19],[43,45,21,19]]:
            x,y,w,h=box
            components=np.zeros((64,64),np.int32)
            components[y:y+h,x:x+w]=7
            components[y+7:y+11,x+7:x+10]=0
            for kernel in [3,5]:
                full=cv2.erode((components==7).astype(np.uint8),np.ones((kernel,kernel),np.uint8),
                               borderType=cv2.BORDER_CONSTANT,borderValue=0)
                expected=np.asarray(patch(Image.fromarray(full),box,fill=0))>0
                actual=component_mask_patch(components,7,box,kernel)[0].numpy()
                self.assertTrue(np.array_equal(actual,expected))

    def test_model_changes_only_neutral_component_and_preserves_black_contour(self):
        source = np.full((128,128,3),192,np.uint8)
        source[29:50,39:62] = 0
        source[30:49,40:61] = 128
        labels, found = candidates(source)
        self.assertEqual(len(found),1)
        output = source.copy()
        score,count = apply_prediction(source,output,np.zeros((128,128),bool),labels,found[0],np.ones((192,192),np.float32))
        self.assertEqual(score,1.)
        self.assertEqual(count,17*19)
        self.assertTrue(np.array_equal(output[source.max(2)==0],source[source.max(2)==0]))
        self.assertTrue((output[31:48,41:60] == 192).all())
        self.assertTrue((output[30,40:61] == 128).all())

    def test_protection_veto_and_low_confidence_do_not_modify_pixels(self):
        source = np.full((128,128,3),192,np.uint8)
        source[30:50,40:60] = 128
        labels, found = candidates(source)
        for protected,probability in [(np.ones((128,128),bool),1.),(np.zeros((128,128),bool),.94)]:
            output = source.copy()
            _,count = apply_prediction(source,output,protected,labels,found[0],np.full((192,192),probability,np.float32))
            self.assertEqual(count,0)
            self.assertTrue(np.array_equal(source,output))

    def test_invalid_neural_output_cannot_bypass_the_confidence_threshold(self):
        source=np.full((128,128,3),192,np.uint8)
        source[30:50,40:60]=128
        labels,found=candidates(source)
        invalid=[np.full((192,192),value,np.float32) for value in [np.nan,np.inf,-np.inf,-.1,1.1]]
        invalid.append(np.ones((128,128),np.float32))
        for probability in invalid:
            output=source.copy()
            with self.assertRaisesRegex(ValueError,"Invalid fill probability"):
                apply_prediction(source,output,np.zeros((128,128),bool),labels,found[0],probability)
            self.assertTrue(np.array_equal(output,source))

    def test_ocr_text_veto_uses_source_crop_and_includes_pending_values(self):
        geometry = {"source_size":[256,128],"crop":[12,8,128,96]}
        region = {"kind":"Value","text":"12", "rect":{"x":44/256,"y":38/128,"w":20/256,"h":20/128}}
        mask = protect_recognized_text(np.zeros((96,128),bool),[region],geometry)
        self.assertTrue(mask[30:50,32:52].all())
        self.assertFalse(mask[5,5])

    def test_title_relocation_protects_source_and_destination_without_ocr(self):
        rect = {"x": .125, "y": .125, "w": .125, "h": .125}
        geometry = {"source_size":[128,128], "crop":[8,8,112,112],
                    "title_relocation": [rect, .5]}
        mask = protect_recognized_text(np.zeros((112,112),bool), [], geometry)
        self.assertTrue(mask[8:24,8:24].all() and mask[8:24,72:88].all())
        self.assertFalse(mask[12,40])

    def test_cross_partition_document_scene_and_raster_are_rejected(self):
        from split_audit import validate_partitions
        keys = ["document","pdf_sha256","family","rgb_sha256","scene"]
        samples = [dict(id=name,split=name,**dict.fromkeys(keys,name))
                   for name in ["train","validation","test"]]
        validate_partitions(samples)
        for key in keys:
            with self.subTest(group=key), self.assertRaises(ValueError):
                validate_partitions(samples[:2] + [{**samples[2], key: "train"}])

    def test_novelty_hash_and_header_height_are_validated_before_comparison(self):
        from novelty import fingerprint
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for h in [100,128]:
                img = Image.new("RGB",(128,h))
                img.save(root/"test.png")
                sample = dict(id="sample",image="test.png",width=128,height=h,
                              rgb_sha256=hashlib.sha256(img.tobytes()).hexdigest())
                if h == 100:
                    with self.assertRaises(ValueError):
                        fingerprint(root,sample)
                else:
                    self.assertEqual(fingerprint(root,sample).shape,(64,96))
                    with self.assertRaises(ValueError):
                        fingerprint(root,dict(sample,rgb_sha256="wrong"))

    def test_pre_inference_veto_preserves_the_same_pixel_policy(self):
        source=np.full((128,128,3),192,np.uint8)
        source[30:50,40:60]=128
        labels,found=candidates(source)
        for blocked,clear in [(True,False),(False,True),(False,False)]:
            protected=np.full((128,128),blocked,bool)
            current=np.full_like(source,192) if clear else source.copy()
            mask,reason=edit_support(current,protected,labels,found[0])
            before=current.copy()
            _,count=apply_prediction(source,current,protected,labels,found[0],np.ones((192,192),np.float32))
            if reason!="eligible":
                self.assertEqual(count,0)
                self.assertTrue(np.array_equal(current,before))
            else:self.assertEqual(count,int(mask.sum()))

    def test_final_evaluation_freezes_preprocessing_not_just_the_main_script(self):
        hashes=dependency_hashes()
        require_frozen_dependencies({"dependencies_sha256":hashes})
        changed=dict(hashes);changed["train.py"]="changed-padding"
        with self.assertRaisesRegex(ValueError,"dependencies changed"):
            require_frozen_dependencies({"dependencies_sha256":changed})
        with self.assertRaisesRegex(ValueError,"dependencies changed"):
            require_frozen_dependencies({})


if __name__ == "__main__":
    unittest.main()

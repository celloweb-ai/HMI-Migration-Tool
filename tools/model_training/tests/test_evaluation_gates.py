import copy
import json
from pathlib import Path
import sys
import tempfile
import unittest
from PIL import Image

sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from freeze_evaluation import require_safe_validation
from report import paired_page_bootstrap,relevance_gate,gallery


class EvaluationGates(unittest.TestCase):
    def summary(self):
        rows=[{"target_pixels":100,"current_cleared_pixels":80,"candidate_cleared_pixels":90} for _ in range(8)]
        return {"split":"validation","screens":8,"results":rows,"improved_screens":8,"relative_residual_reduction":.5,
                "sums":{"target_pixels":800,"extra_changes_on_preserve_pixels":0,
                        "extra_changes_on_dark_ink":0,"extra_changes_on_protected_pixels":0}}

    def test_validation_cannot_be_frozen_with_new_preservation_damage(self):
        good=self.summary();require_safe_validation(good)
        for key in ["extra_changes_on_preserve_pixels","extra_changes_on_dark_ink","extra_changes_on_protected_pixels"]:
            bad=copy.deepcopy(good);bad["sums"][key]=1
            with self.assertRaisesRegex(ValueError,"preservation damage"):require_safe_validation(bad)
        good["split"]="test"
        with self.assertRaisesRegex(ValueError,"completed validation"):require_safe_validation(good)
        incomplete=self.summary();incomplete["results"]=incomplete["results"][:-1]
        with self.assertRaisesRegex(ValueError,"incomplete"):require_safe_validation(incomplete)

    def test_low_gain_or_concentrated_gain_does_not_pass_the_declared_gate(self):
        summary=self.summary();bootstrap=paired_page_bootstrap(summary["results"])
        self.assertTrue(relevance_gate(summary,bootstrap)["passed"])
        for key,value in [("relative_residual_reduction",.249),("improved_screens",2)]:
            bad=copy.deepcopy(summary);bad[key]=value
            self.assertFalse(relevance_gate(bad,bootstrap)["passed"])
        bootstrap["difference_95pct_interval"]=[0.,.1]
        self.assertFalse(relevance_gate(summary,bootstrap)["passed"])

    def test_empty_annotated_evaluation_never_passes(self):
        summary=self.summary();summary["sums"]["target_pixels"]=0
        bootstrap=paired_page_bootstrap([])
        self.assertFalse(relevance_gate(summary,bootstrap)["passed"])
        self.assertIsNone(bootstrap["difference_95pct_interval"])

    def test_validation_and_test_galleries_share_the_review_folder(self):
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary)/"data";run=Path(temporary)/"run"
            baseline=root/"app-baseline"/"sample";baseline.mkdir(parents=True)
            for filename in ["prepared.png","current-native.png"]:
                Image.new("RGB",(64,64),(192,192,192)).save(baseline/filename)
            for split in ["validation","test"]:
                comparison=run/("comparison-"+split)
                sample=comparison/"sample";sample.mkdir(parents=True)
                Image.new("RGB",(64,64),(192,192,192)).save(sample/"candidate-native.png")
                summary={"results":[{"sample":"sample","decisions":[{"bbox":[20,20,8,8],"confidence":.99,"changed_pixels":16}]}]}
                (comparison/"summary.json").write_text(json.dumps(summary))
                self.assertEqual(gallery(root,run,split),1)
                self.assertTrue((run/"visual-review"/(split+"-01.png")).is_file())


if __name__=="__main__":unittest.main()

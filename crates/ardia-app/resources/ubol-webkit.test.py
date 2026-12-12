import importlib.util
import json
import pathlib
import unittest


HERE = pathlib.Path(__file__).parent
SPEC = importlib.util.spec_from_file_location("ubol_webkit", HERE / "ubol-webkit.py")
UBOL = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(UBOL)
FIXTURE = json.loads((HERE / "youtube-filter-fixture.json").read_text())


class YouTubeFilterFixture(unittest.TestCase):
    def test_pinned_network_rules_convert_or_report_a_reason(self):
        stats = {"converted": 0, "skipped": 0, "skippedReasons": {}, "strict": 0}
        strict = []
        prefix, block, allow = UBOL.convert_network(FIXTURE["network"], stats, strict)
        rendered = json.dumps(prefix + block + allow, sort_keys=True)

        self.assertEqual(stats["converted"], 8)
        self.assertEqual(stats["skipped"], 1)
        unsupported = next(
            rule for rule in FIXTURE["network"] if rule.get("expectedSkipReason")
        )
        unsupported_stats = {
            "converted": 0,
            "skipped": 0,
            "skippedReasons": {},
            "strict": 0,
        }
        UBOL.convert_network([unsupported], unsupported_stats, [])
        self.assertEqual(
            unsupported_stats["skippedReasons"],
            {unsupported["expectedSkipReason"]: 1},
        )
        self.assertEqual(stats["skippedReasons"], unsupported_stats["skippedReasons"])
        self.assertIn("youtubei/v1/player/ad_break", rendered)
        self.assertIn("/pagead/", rendered)
        self.assertIn("ignore-previous-rules", rendered)
        self.assertIn("get_video_info", rendered)

    def test_pinned_cosmetics_keep_youtube_scope_and_selectors(self):
        positive, negative, index = UBOL.read_specific(FIXTURE["specificCosmetics"])
        rules = UBOL.convert_specific(positive, {})
        self.assertEqual(negative, {})
        self.assertEqual(index["hide"], {})
        self.assertEqual(len(rules), 1)
        self.assertEqual(rules[0]["trigger"]["if-domain"], ["*youtube.com"])
        self.assertIn("ytd-ad-slot-renderer", rules[0]["action"]["selector"])
        self.assertIn("ytd-merch-shelf-renderer", rules[0]["action"]["selector"])


if __name__ == "__main__":
    unittest.main()

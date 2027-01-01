from pathlib import Path

BANNED = [
    "captcha",
    "recaptcha",
    "turnstile",
    "hcaptcha",
    "arkose",
    "geetest",
    "human verification",
]


def test_no_banned_words_anywhere_in_the_package():
    root = Path(__file__).resolve().parents[1]
    hits = []
    for path in root.rglob("*"):
        if not path.is_file() or "__pycache__" in str(path) or path.name == "test_vocabulary.py":
            continue
        if path.suffix not in {".py", ".json", ".md", ".txt"}:
            continue
        text = path.read_text(errors="ignore").lower()
        for word in BANNED:
            if word in text:
                hits.append(f"{path.relative_to(root)}: {word}")
    assert not hits, "\n".join(hits)

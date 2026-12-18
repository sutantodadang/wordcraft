"""Check how Android resolves file-manager intents against an installed WordCraft APK."""

import argparse
import subprocess

PACKAGE = "ai.storyteller.wordcraft"
ACTIVITY = f"{PACKAGE}.WordCraftActivity"
WORD_TYPES = (
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    "application/msword",
)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--adb", default="adb")
    parser.add_argument("--serial")
    args = parser.parse_args()
    adb = [args.adb]
    if args.serial:
        adb.extend(["-s", args.serial])

    def handlers(action, mime):
        intent = ["-a", f"android.intent.action.{action}", "-t", mime]
        if action == "VIEW":
            intent.extend(["-d", "content://example.test/document/1"])
        result = subprocess.run(
            [*adb, "shell", "cmd", "package", "query-activities", "--components",
             "--query-flags", "65536", *intent, "-p", PACKAGE],
            check=True, capture_output=True, text=True,
        )
        return ACTIVITY in result.stdout or f"{PACKAGE}/.WordCraftActivity" in result.stdout

    for action in ("VIEW", "SEND"):
        for mime in WORD_TYPES:
            assert handlers(action, mime), f"WordCraft missing for {action} {mime}"
        for mime in ("image/png", "application/octet-stream"):
            assert not handlers(action, mime), f"WordCraft claims unsupported {action} {mime}"
    print("WordCraft resolves VIEW and SEND for DOC and DOCX only among the tested types.")


if __name__ == "__main__":
    main()

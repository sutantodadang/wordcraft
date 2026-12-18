"""Exercise Android keyboard journeys and verify WordCraft's saved DOCX files."""

import argparse
import re
import subprocess
import tempfile
import time
import uuid
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path


PACKAGE = "ai.storyteller.wordcraft"
DOWNLOADS = "/sdcard/Download"
FILES = "com.google.android.documentsui/com.android.documentsui.files.FilesActivity"
WORD_NS = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
FIRST = "First original paragraph"
SECOND = "Second original paragraph"
ORIGINAL = [FIRST, SECOND]

# A tuple sends a chord through Android's keyboard input source. A string types text.
ANDROID_KEYS = {
    "LEFTCTRL": "CTRL_LEFT", "RIGHTCTRL": "CTRL_RIGHT",
    "LEFTSHIFT": "SHIFT_LEFT", "RIGHTSHIFT": "SHIFT_RIGHT",
    "LEFTALT": "ALT_LEFT", "HOME": "MOVE_HOME", "END": "MOVE_END",
    "PAGEUP": "PAGE_UP", "PAGEDOWN": "PAGE_DOWN",
    "LEFT": "DPAD_LEFT", "RIGHT": "DPAD_RIGHT", "UP": "DPAD_UP", "DOWN": "DPAD_DOWN",
    "BACKSPACE": "DEL", "DELETE": "FORWARD_DEL", "ESC": "ESCAPE",
}
CASES = {
    "select-all": ([("TAB",), ("LEFTCTRL", "A"), "Replacement"], ["Replacement"]),
    "navigation": (
        [("LEFTCTRL", "HOME"), ("DOWN",), ("HOME",), "Down", ("UP",), ("END",), "Up",
         ("LEFT",), ("LEFT",), ("DELETE",), ("RIGHT",), "R", ("HOME",), ("RIGHTSHIFT", "RIGHT"), "X"],
        ["Xirst original paragraphpR", "DownSecond original paragraph"],
    ),
    "page-navigation": (
        [("LEFTCTRL", "HOME"), ("PAGEDOWN",), ("HOME",), "2", ("PAGEUP",), ("HOME",), "1"],
        [f"1{FIRST}", f"2{SECOND}"],
    ),
    "table-tab": (
        [("LEFTCTRL", "HOME"), ("TAB",), ("DELETE",), ("LEFTSHIFT", "TAB"), ("DELETE",)],
        [FIRST[1:], "", ""],
    ),
    "breaks": (
        [("RIGHTCTRL", "A"), "128", ("BACKSPACE",), ("TAB",), "34", ("LEFTSHIFT", "ENTER"),
         "56", ("ENTER",), "78", ("NUMPAD_ENTER",), "90"],
        ["12\t34\n56", "78", "90"],
    ),
    "repeat-backspace": ([("LEFTCTRL", "END"), ("HELD_BACKSPACE",)], None),
    "undo": ([("LEFTCTRL", "HOME"), ("DELETE",), ("LEFTCTRL", "Z")], ORIGINAL),
    "redo": (
        [("LEFTCTRL", "HOME"), ("DELETE",), ("LEFTCTRL", "Z"), ("LEFTCTRL", "LEFTSHIFT", "Z")],
        [FIRST[1:], SECOND],
    ),
    "function-key": ([("LEFTCTRL", "HOME"), ("DELETE",), ("F4",)], [FIRST[2:], SECOND]),
    "formatting": (
        [("LEFTCTRL", "A"), ("LEFTCTRL", "B"), ("LEFTCTRL", "I"), ("LEFTCTRL", "U")],
        ORIGINAL,
    ),
    "clipboard": (
        [("LEFTCTRL", "HOME"), ("LEFTSHIFT", "END"), ("LEFTCTRL", "C"),
         ("LEFTCTRL", "END"), ("ENTER",), ("LEFTCTRL", "V"),
         ("LEFTCTRL", "HOME"), ("DOWN",), ("HOME",), ("LEFTSHIFT", "END"), ("LEFTCTRL", "X"),
         ("LEFTCTRL", "END"), ("ENTER",), ("LEFTSHIFT", "INSERT")],
        [FIRST, "", FIRST, SECOND],
    ),
    "alt-shift": ([("LEFTCTRL", "HOME"), ("LEFTALT", "LEFTSHIFT", "DOWN")], [SECOND, FIRST]),
    "escape": ([("LEFTCTRL", "HOME"), ("LEFTCTRL", "A"), ("ESC",), "Start"], [f"Start{FIRST}", SECOND]),
    "save-shortcut": ([("LEFTCTRL", "END"), "Saved", ("LEFTCTRL", "S")], [FIRST, f"{SECOND}Saved"]),
    "ime-commit": ([("LEFTCTRL", "A"), "Replacement", ("GBOARD_SPACE",)], ["Replacement "]),
}


def write_fixture(path, case):
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as docx:
        docx.writestr("[Content_Types].xml", """
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
    <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
    <Override PartName="/word/document.xml"
        ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>""".strip())
        docx.writestr("_rels/.rels", """
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
    <Relationship Id="rId1" Target="word/document.xml"
        Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument"/>
</Relationships>""".strip())
        second_properties = "<w:pPr><w:pageBreakBefore/></w:pPr>" if case == "page-navigation" else ""
        first_paragraph = f"<w:p><w:r><w:t>{FIRST}</w:t></w:r></w:p>"
        second_paragraph = f"<w:p>{second_properties}<w:r><w:t>{SECOND}</w:t></w:r></w:p>"
        body = first_paragraph + second_paragraph
        if case == "table-tab":
            body = f"""<w:tbl><w:tblGrid><w:gridCol w:w="3600"/><w:gridCol w:w="3600"/></w:tblGrid>
                <w:tr><w:tc>{first_paragraph}</w:tc><w:tc>{second_paragraph}</w:tc></w:tr></w:tbl>"""
        docx.writestr("word/document.xml", f"""
<w:document xmlns:w="{WORD_NS}">
    <w:body>{body}</w:body>
</w:document>""".strip())


def read_document(path):
    with zipfile.ZipFile(path) as docx:
        return ET.fromstring(docx.read("word/document.xml"))


def read_paragraphs(body):
    ns = {"w": WORD_NS}
    special = {f"{{{WORD_NS}}}tab": "\t", f"{{{WORD_NS}}}br": "\n"}
    paragraphs = []
    for paragraph in body.iterfind(".//w:p", ns):
        text = []
        for run in paragraph.iterfind(".//w:r", ns):
            for node in run:
                if node.tag == f"{{{WORD_NS}}}t":
                    text.append(node.text or "")
                elif node.tag in special:
                    text.append(special[node.tag])
        paragraphs.append("".join(text))
    return paragraphs


def run_case(args, name):
    def adb(*command):
        result = subprocess.run(
            [args.adb, "-s", args.serial, *map(str, command)],
            capture_output=True, encoding="utf-8", errors="replace", timeout=45,
        )
        if result.returncode != 0:
            raise RuntimeError(f"ADB {command!r} failed: {result.stderr.strip()}")
        return result.stdout

    def tap(x, y):
        adb("shell", "input", "tap", x, y)

    def press(keys):
        codes = [f"KEYCODE_{ANDROID_KEYS.get(key, key)}" for key in keys]
        action = "keycombination" if len(codes) > 1 else "keyevent"
        adb("shell", "input", "keyboard", action, *codes)

    def android_label(label, widget=None):
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline:
            adb("shell", "uiautomator", "dump", tree)
            root = ET.fromstring(adb("shell", "cat", tree))
            for node in root.iter("node"):
                if node.get("text") == label and (widget is None or node.get("class") == widget):
                    left, top, right, bottom = map(int, re.findall(r"\d+", node.attrib["bounds"]))
                    return (left + right) // 2, (top + bottom) // 2
        raise AssertionError(f"Android UI did not show {label!r}")

    if adb("shell", "getprop", "ro.kernel.qemu").strip() != "1":
        raise RuntimeError("Use a dedicated Android emulator")
    if "1600x2560" not in adb("shell", "wm", "size"):
        raise RuntimeError("Use the 1600x2560 portrait tablet configuration")

    steps, expected = CASES[name]
    stem = f"Keyboard{uuid.uuid4().hex[:8]}"
    source = f"{stem}.docx"
    saved = f"{stem}Result.docx"
    tree = f"/sdcard/{stem}.xml"
    with tempfile.TemporaryDirectory() as directory:
        folder = Path(directory)
        write_fixture(folder / source, name)
        adb("push", folder / source, f"{DOWNLOADS}/{source}")
        try:
            adb("shell", "am", "force-stop", PACKAGE)
            adb("shell", "am", "start", "-W", "-n", FILES, "-a", "android.intent.action.VIEW",
                "-d", "content://com.android.externalstorage.documents/document/primary%3ADownload",
                "-t", "vnd.android.document/directory")
            tap(*android_label(source))
            # The egui canvas is a SurfaceView without Android accessibility nodes.
            time.sleep(8)
            tap(410, 650)
            time.sleep(0.5)
            if name != "ime-commit" and "mInputShown=true" in adb("shell", "dumpsys input_method | grep -m 1 mInputShown"):
                adb("shell", "input", "keyevent", "KEYCODE_BACK")
                time.sleep(0.6)
            for step in steps:
                if isinstance(step, str):
                    adb("shell", "input", "text", step)
                elif step == ("GBOARD_SPACE",):
                    tap(850, 2385)
                elif step == ("HELD_BACKSPACE",):
                    adb("shell", "input", "keyboard", "keyevent", "--longpress", "KEYCODE_DEL")
                else:
                    press(step)
                # ADB acknowledges injection before the editor and IME finish handling it.
                time.sleep(0.45)
            if name != "save-shortcut":
                tap(225, 80)
            # The default name confirms that the editor had opened the fixture.
            tap(*android_label(source, "android.widget.EditText"))
            adb("shell", "input", "keycombination", "KEYCODE_CTRL_LEFT", "KEYCODE_A")
            adb("shell", "input", "text", saved)
            android_label(saved, "android.widget.EditText")
            tap(*android_label("SAVE"))
            deadline = time.monotonic() + 10
            while True:
                try:
                    adb("pull", f"{DOWNLOADS}/{saved}", folder / saved)
                except RuntimeError:
                    if time.monotonic() > deadline:
                        raise
                if zipfile.is_zipfile(folder / saved):
                    break
                if time.monotonic() > deadline:
                    raise AssertionError("WordCraft did not finish writing the DOCX")
                time.sleep(0.25)
            document = read_document(folder / saved)
            paragraphs = read_paragraphs(document)
            if name == "repeat-backspace":
                if len(paragraphs) != 2 or paragraphs[0] != FIRST or not SECOND.startswith(paragraphs[1]) \
                        or len(SECOND) - len(paragraphs[1]) < 2:
                    raise AssertionError(f"held Backspace must delete more than one character, got {paragraphs!r}")
            elif paragraphs != expected:
                raise AssertionError(f"expected {expected!r}, got {paragraphs!r}")
            if name == "formatting":
                ns = {"w": WORD_NS}
                text_runs = [run for run in document.iterfind(".//w:r", ns) if run.findtext("w:t", namespaces=ns)]
                for run in text_runs:
                    for prop in ("b", "i", "u"):
                        value = run.find(f"w:rPr/w:{prop}", ns)
                        if value is None or value.get(f"{{{WORD_NS}}}val") in {"0", "false", "off", "none"}:
                            raise AssertionError(f"shortcut did not apply {prop!r} to {run.findtext('w:t', namespaces=ns)!r}")
        finally:
            adb("shell", "rm", "-f", f"{DOWNLOADS}/{source}", f"{DOWNLOADS}/{saved}", tree)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--adb", default="adb")
    parser.add_argument("--serial", required=True, help="Dedicated Android tablet emulator")
    parser.add_argument("--case", action="append", choices=CASES, help="Run only the selected case")
    args = parser.parse_args()
    failed = []
    for name in args.case or CASES:
        try:
            run_case(args, name)
        except (AssertionError, RuntimeError) as error:
            failed.append(name)
            print(f"FAIL {name}: {error}", flush=True)
        else:
            print(f"PASS {name}", flush=True)
    if failed:
        raise SystemExit(f"{len(failed)} keyboard cases failed")


if __name__ == "__main__":
    main()

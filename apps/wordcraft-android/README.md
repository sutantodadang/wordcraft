# WordCraft for Android tablets

The Android app runs WordCraft's Rust document engine and egui editor in a native activity. The default build targets ARM64 tablets on Android 8.0 (API 26) or newer. It uses Android's file picker for local documents and keeps copied document content in WordCraft's clipboard for the current app session.

## Build and install a debug APK

Install JDK 17 or 21, Gradle 8.13, the Android SDK platform 36, Build Tools 35.0.0, Android Platform Tools, and NDK 28.2.13676358. Set `ANDROID_HOME` to the SDK directory. For a standalone NDK, set `ANDROID_NDK_HOME` to that directory.

Run these commands from the repository root.

```sh
rustup target add aarch64-linux-android
gradle -p apps/wordcraft-android assembleDebug
adb install -r apps/wordcraft-android/build/outputs/apk/debug/wordcraft-android-debug.apk
```

Open WordCraft from the tablet's app launcher. Use **File → Open → Browse** to choose a local `.docx`. Tap the page to type. Use **File → Save As → Browse** to create a copy in a location you choose. Open the saved copy to verify the edit. Repeat in portrait and landscape and with the keyboard attached and detached. Close the picker without choosing a file and verify the current document stays open.

In Android's file manager, choose WordCraft under **Open with** or **Share** for a single `.docx` or `.doc` file. WordCraft opens the document alongside any work already open. Use **Save As** to save edits to a document received this way.

Open and Save As use Android's system picker. After Save As, Save updates the selected file. Save also updates a document opened through the picker when its provider granted write access. Enable **AutoSave** to update that same file after edits. If there is no writable destination, the AutoSave switch asks where to save a copy first. When the file changes outside WordCraft, use Save As to keep your edits.

The APK handles individual files up to 32 MiB. Choose the document again through the picker after restarting the app. Desktop self-update and path-based file actions such as folder picking are unavailable in this build.

The debug build's GameActivity keyboard bridge can log typed text to Android's debug log. Use a test document when trying the APK. Android's accessibility tree currently exposes the editor surface, with individual editor controls unavailable to Android screen readers.

## x86-64 tablet emulator

Use the x86-64 build for an x86-64 Android emulator.

```sh
rustup target add x86_64-linux-android
gradle -p apps/wordcraft-android -PwordcraftAbi=x86_64 assembleDebug
adb install -r apps/wordcraft-android/build/x86_64/outputs/apk/debug/wordcraft-android-debug.apk
```

Run `python apps/wordcraft-android/tests/open_with.py` against the installed APK to check that Android offers WordCraft for both Word formats in **Open with** and **Share**, and leaves it off the list for unrelated types.

Run the keyboard suite on a dedicated Android 16 Google APIs emulator in portrait at 1600 × 2560 and 320 dpi. Install the APK, leave Downloads available in Files, and run:

```sh
python apps/wordcraft-android/tests/keyboard_e2e.py --serial emulator-5554
```

The suite injects key events through Android's keyboard input source and commits composed text with Gboard. It opens a new fixture for each case and reads the resulting DOCX to verify selection, line and page navigation, deletion and key repeat, line breaks, undo and redo, clipboard and formatting shortcuts, function keys, Escape, and Save. Use `--case select-all` to run the Ctrl+A regression by itself.

The ARM64 Gradle build disables optimization for the JNI bridge crates and the Android app shell. This works around false pending-exception reports reproduced with JNI 0.22.4 on the Android 16 emulator while keeping the JNI ABI checks enabled.

## Release CI

The **Release** workflow builds Android release APKs for ARM64 and x86-64 on `main` and `release`. Both use R8. The ARM64 APK packages Rust's workspace dev profile to avoid a native stack overflow reproduced with the Rust release profile on an Android 16 tablet emulator. Download the appropriate `WordCraft-Android-*` artifact from the workflow run. CI uses a test signing key, so installing an APK signed by a different run may require uninstalling the old copy. Save your documents before replacing an installation.

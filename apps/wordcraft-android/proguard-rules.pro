# Rust and GameActivity call these classes and methods by name through JNI.
-keep,allowoptimization class ai.storyteller.wordcraft.WordCraftActivity { *; }
-keep,allowoptimization class com.google.androidgamesdk.** { *; }

# GameTextInput's debug traces include keyboard contents.
-assumenosideeffects class android.util.Log {
    public static int d(java.lang.String, java.lang.String);
}

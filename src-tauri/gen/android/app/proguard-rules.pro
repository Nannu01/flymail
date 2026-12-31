# Rust calls it by name (`flymail_android::start`).
-keep class dev.flymail.android.Host { public static java.lang.String call(java.lang.String, java.lang.String); }
-keep class dev.flymail.android.Native { *; }

# WorkManager's database is made by name.
-keep class * extends androidx.room.RoomDatabase { <init>(); }

# The library for Gemini Nano (`Ai.kt`) makes its parts by the names in the manifest: its own
# rules keep the classes but not their constructors, and without them there is never a model.
-keep class * implements com.google.firebase.components.ComponentRegistrar { <init>(); }
# No emulator has the model, so what else would be missing could only be seen on a phone.
-keep class com.google.mlkit.** { *; }
-keep class com.google.android.gms.internal.mlkit_genai_** { *; }

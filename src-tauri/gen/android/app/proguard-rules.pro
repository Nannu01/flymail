# Rust calls it by name (`flymail_android::start`).
-keep class dev.flymail.android.Host { public static java.lang.String call(java.lang.String, java.lang.String); }
-keep class dev.flymail.android.Native { *; }

# WorkManager's database is made by name.
-keep class * extends androidx.room.RoomDatabase { <init>(); }

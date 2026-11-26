# Release (R8) keep rules for the core bridge, as ffi/README.md asks.
# JNA loads the native library and maps structs and callbacks by reflection.
-keep class com.sun.jna.** { *; }
-keepclassmembers class * extends com.sun.jna.** { public *; }
-dontwarn java.awt.**

# The uniffi-generated bindings (package app.clarity.ffi) are called by name from native code.
-keep class app.clarity.ffi.** { *; }

# T5.3 needs no rule here: the verdict call builds its schema from core's JSON Schema string
# (model/VerdictSchema.kt), so there is no @Generable class for R8 to strip.

# Room creates every database by reflection: Room.databaseBuilder loads <Name>_Impl by name and
# calls its no-argument constructor (WorkManager's WorkDatabase_Impl is the one in this app,
# T5.9's reminder). room-runtime 2.6.1, which work-runtime 2.10.0 brings, ships
#   -keep class * extends androidx.room.RoomDatabase
# with no member list. R8 full mode (AGP's default) keeps only the class for such a rule, not
# its default constructor, so the release build lost WorkDatabase_Impl.<init>() and crashed on
# launch in WorkManagerInitializer (T5.9a). Keep exactly that constructor.
-keep class * extends androidx.room.RoomDatabase { <init>(); }

# Release (R8) keep rules for the core bridge, as ffi/README.md asks.
# JNA loads the native library and maps structs and callbacks by reflection.
-keep class com.sun.jna.** { *; }
-keepclassmembers class * extends com.sun.jna.** { public *; }
-dontwarn java.awt.**

# The uniffi-generated bindings (package app.clarity.ffi) are called by name from native code.
-keep class app.clarity.ffi.** { *; }

# T5.3 adds a keep rule for its @Generable verdict class here (research/firebase.md section 2).

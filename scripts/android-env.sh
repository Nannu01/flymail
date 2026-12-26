# Tools for the Android build. Use it with `source scripts/android-env.sh`.
export ANDROID_HOME="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
export NDK_HOME="${NDK_HOME:-$ANDROID_HOME/ndk/28.2.13676358}"
export ANDROID_NDK_ROOT="$NDK_HOME" ANDROID_NDK_HOME="$NDK_HOME"
export JAVA_HOME="${FLYMAIL_JAVA_HOME:-/Applications/Android Studio.app/Contents/jbr/Contents/Home}"
_ndk_bin="$NDK_HOME/toolchains/llvm/prebuilt/darwin-x86_64/bin"
# Android 10 and later.
export CC_aarch64_linux_android="$_ndk_bin/aarch64-linux-android29-clang"
export CXX_aarch64_linux_android="$_ndk_bin/aarch64-linux-android29-clang++"
export AR_aarch64_linux_android="$_ndk_bin/llvm-ar"
export RANLIB_aarch64_linux_android="$_ndk_bin/llvm-ranlib"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"
export PATH="$_ndk_bin:$ANDROID_HOME/platform-tools:$PATH"

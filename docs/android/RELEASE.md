# Releasing the Android app

For the owner. The signing key is the owner's: it never belongs in this
repository, in CI or with an agent. Whoever has it can publish updates
that phones accept as Renard; without it nobody can, and users have to
uninstall the app (and lose its downloads) to get another one.

`<tools>` below is `$ANDROID_HOME/build-tools/36.0.0`.

## Once: the key

    keytool -genkeypair -keystore renard.jks -alias renard \
      -keyalg RSA -keysize 4096 -validity 10000

It asks for a password and a name; the name is visible in every release
and can be anything. Keep the file outside the repository, with a backup
of it and of the password in two places.

## Every release

1. In `android/app/build.gradle.kts` raise `versionCode` by one (Android
   refuses to go back) and set `versionName`. Commit that.
2. In `android/`:
   `./gradlew :app:testDebugUnitTest :app:lintDebug :app:assembleRelease`
3. Sign it; this asks for the password:

       <tools>/apksigner sign --ks renard.jks --out renard.apk \
         app/build/outputs/apk/release/app-release-unsigned.apk

4. Check it: `<tools>/apksigner verify --print-certs renard.apk` prints
   the same certificate digest for every release.
5. Try it on a phone, installed over the last release:
   `adb install -r renard.apk`.

Keep `android/app/build/outputs/mapping/release/mapping.txt` of each
release: it turns the short names in a crash report back into real ones.

## Differences from a debug build

- Shrunk by R8 (about 4 MB instead of 22). Code that is only reached by
  reflection may be missing, so try a release build after adding a
  library.
- It trusts only the certificate authorities of the system. A server with
  a certificate of its own works with debug builds only.
- Another signature: Android does not install one over the other.

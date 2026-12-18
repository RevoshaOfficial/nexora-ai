# macOS compatibility

The inherited deployment floor is macOS 14 in app/Package.swift and the app property list. The lowest actual supported version is still being tested. A compiled executable alone cannot verify the Python runtime, hardware, permissions, audio devices or installer.

| macOS | Intel x86_64 | Apple Silicon arm64 |
| --- | --- | --- |
| 13 and earlier | Unsupported by current deployment target | Unsupported by current deployment target |
| 14 | Target, untested | Target, untested |
| 15 | Target, untested | Target, untested |
| 26 | Intel i7 on 26.7.3, Swift debug build and offline tests only | Swift cross-build only, runtime untested |
| Later systems | Re-evaluate where installable | Re-evaluate on hardware |

| Hardware group | Target coverage | Evidence needed |
| --- | --- | --- |
| Intel MacBook Air, MacBook Pro, Mac mini, iMac, Mac Pro | OS-compatible machines | Low-memory, integrated graphics, external display and audio route tests |
| M1, M2, M3, M4, M5 and future supported Apple chips | Available MacBook Air, MacBook Pro, Mac mini, iMac, Mac Studio and Mac Pro combinations | Native launch, sustained workload, battery where applicable and external-device tests |

## Binary inspection

On the Intel development host both Swift debug builds linked. The combined executable passed `lipo <binary> -verify_arch arm64 x86_64`. Both load commands report macOS 14.0 and SDK 26.5. No Apple Silicon code ran on that host. A binary-only installation check for the pinned [cryptography release](https://pypi.org/project/cryptography/51.0.1/#files) found only arm64 Mac wheels. The Intel service still needs a reviewed native build.

The debug archive combines both Swift executables. A fresh extraction passed strict ad-hoc signature checks for both architectures. The bundled icon, license and model selection data matched the sources. It contains no embedded Python runtime. On the Intel host both the extracted executable and the unbundled renderer produced 30 synthetic images. LaunchServices still failed to open the app with error -10827. See [known issues](KNOWN_ISSUES.md).

## Compatibility decisions

- Keep native APIs behind capability checks. ApplicationNames already falls back to localized bundle resources before macOS 15.4. Before lowering the floor, audit ScreenCaptureKit screenshot and streaming APIs, SwiftUI availability, speech recognition, permissions and Python wheel minima. Disable unavailable features with a reason. Never substitute full screen for private capture.
- SwiftPM uses Swift tools 6 and macOS SDK 26.5 on the test Mac. For the separate service use Python 3.12 or 3.13 to include the local speech extra. Check ONNX Runtime, PyObjC and every native library on each CPU.
- scripts/build_dmg.sh rejects Intel, and scripts/dmg_brain.py pins ARM CPython 3.13.18 and an ARM dependency lock. Validate a separate hashed Intel runtime and wheel set before lifting the guard. Check architectures recursively and run the service natively. A Universal Swift binary still needs the matching runtime for each architecture.
- Validate clean install, launch, permissions denied and revoked, microphone changes, scaled displays, private capture, sleep and wake, update, rollback and removal on every supported combination. Windows is a future product target.

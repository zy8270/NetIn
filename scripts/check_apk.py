"""Verify the ABI, model API 24 shared-library exports and check NetIn's JNI names."""

import os
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile

ABI = {
    "armeabi-v7a": "arm-linux-androideabi",
    "arm64-v8a": "aarch64-linux-android",
    "x86": "i686-linux-android",
    "x86_64": "x86_64-linux-android",
}
llvm = Path(os.environ["ANDROID_NDK_HOME"]) / "toolchains/llvm/prebuilt/linux-x86_64"


def symbols(path, defined):
    args = [
        llvm / "bin/llvm-nm",
        "-D",
        "--format=posix",
        "--defined-only" if defined else "--undefined-only",
        path,
    ]
    output = subprocess.check_output(args, text=True)
    return {
        x[0].split("@")[0]
        for line in output.splitlines()
        if len(x := line.split()) >= 2 and (defined or x[1] == "U")
    }


def verify(path):
    with tempfile.TemporaryDirectory() as temp, zipfile.ZipFile(path) as apk:
        libraries = [
            name
            for name in apk.namelist()
            if name.startswith("lib/") and name.endswith(".so")
        ]
        archs = {name.split("/")[1] for name in libraries}
        assert len(archs) == 1 or archs == set(ABI), archs
        for abi in sorted(archs):
            files = [name for name in libraries if name.split("/")[1] == abi]
            verify_arch(apk, temp, abi, files)


def verify_arch(apk, temp, abi, files):
    sdk = llvm / "sysroot/usr/lib" / ABI[abi] / "24"
    required = {"libnetin.so", "libfrpc.so", "libcloudflared.so", "libngrok.so"}
    assert required <= {Path(name).name for name in files}
    for name in files:
        library = Path(apk.extract(name, temp))
        metadata = subprocess.check_output(
            [llvm / "bin/llvm-readelf", "-d", library], text=True
        )
        dependencies = [
            line.split("[")[1].split("]")[0]
            for line in metadata.splitlines()
            if "(NEEDED)" in line
        ]
        missing = symbols(library, False)
        for dependency in dependencies:
            missing -= symbols(sdk / dependency, True)
        assert not missing, (name, missing)
        if library.name == "libnetin.so":
            exports = symbols(library, True)
            for function in ("start", "stop"):
                assert "Java_io_netin_host_Native_" + function in exports
    print(
        f"PASS {abi} Android API 24 imports for {len(files)} native libraries and JNI exports"
    )


if __name__ == "__main__":
    for file in sys.argv[1:]:
        verify(file)

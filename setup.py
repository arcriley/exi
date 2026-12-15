import json
import os
from pathlib import Path
import subprocess
import sys

from setuptools import Extension, setup
from setuptools.command.build_ext import build_ext


class BuildExtension(build_ext):
    def build_extension(self, ext):
        command = [
            "cargo", "rustc", "--locked", "--release", "--features", "python",
            "--target-dir", str(Path(self.build_temp).resolve() / "cargo"),
            "--lib", "--crate-type", "staticlib",
            "--message-format=json-render-diagnostics",
        ]
        result = subprocess.run(command, check=True,
                                stdout=subprocess.PIPE, text=True)
        for line in result.stdout.splitlines():
            artifact = json.loads(line)
            if artifact["reason"] != "compiler-artifact":
                continue
            if artifact["target"]["name"] == "exi":
                ext.extra_objects = [
                    path for path in artifact["filenames"]
                    if Path(path).suffix in (".a", ".lib")
                ]
                break
        if not ext.extra_objects:
            raise RuntimeError("Cargo did not produce the CPython bindings archive")
        ext.depends.extend(ext.extra_objects)
        super().build_extension(ext)


libraries = ["m", "pthread"] if os.name == "posix" else []
if sys.platform.startswith("linux"):
    libraries.extend(["dl", "rt", "util"])

setup(
    packages=[],
    ext_modules=[
        Extension("exi", ["python/cpython.c"], depends=["python/exi_py_ffi.h"],
                  libraries=libraries),
    ],
    cmdclass={"build_ext": BuildExtension},
)

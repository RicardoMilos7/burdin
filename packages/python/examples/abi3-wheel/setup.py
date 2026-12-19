"""Offline abi3 wheel example; run after building the adjacent Carrot static library."""
import os
from setuptools import Extension, setup

setup(
    name="carrot-bytes-example",
    version="0.1.0",
    python_requires=">=3.10",
    ext_modules=[Extension(
        "carrot_bytes", ["adapter.c"], py_limited_api=True,
        extra_objects=[os.environ["CARROT_ABI3_LIBRARY"]],
        extra_link_args=["-lpthread", "-ldl", "-lm"],
    )],
    options={"bdist_wheel": {"py_limited_api": "cp310"}},
)

# BUILD file for hpc-stacktap-mvp

package(default_visibility = ["//visibility:public"])

licenses(["notice"])

load("//devtools/rust/build_defs:rules.bzl", "rust_binary")

rust_binary(
    name = "hpc-stacktap",
    srcs = glob(["src/**/*.rs"]),
    deps = [
        "//third_party/rust/anyhow/v1:anyhow",
        "//third_party/rust/bincode/v1:bincode",
        "//third_party/rust/bytes/v1:bytes",
        "//third_party/rust/futures/v0_3:futures",
        "//third_party/rust/serde/v1:serde",
        "//third_party/rust/tokio/v1:tokio",
        "//third_party/rust/tokio_util/v0_7:tokio_util",
        "//third_party/rust/tracing/v0_1:tracing",
        "//third_party/rust/nix/v0_31:nix",
        "//third_party/rust/addr2line/v0_26:addr2line",
        "//third_party/rust/object/v0_39:object",
        "//third_party/rust/memmap2/v0_9:memmap2",
        "//third_party/rust/chrono/v0_4:chrono",
        "//third_party/rust/regex/v1:regex",
        "//third_party/rust/nvml_wrapper/v0_9:nvml_wrapper",
        "//third_party/rust/unwind/v0_4:unwind",
        "//third_party/rust/py_spy/v0_3:py_spy",
    ],
)

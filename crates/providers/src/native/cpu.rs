// MSVC /arch:AVX2 may emit BMI instructions as well as vector instructions.
// Check the full x86-64-v3 SIMD/integer baseline in the portable parent.
pub(super) const INSTRUCTIONS: &[&str] = &[
    "sse2", "sse3", "ssse3", "sse4.1", "sse4.2", "popcnt", "avx", "avx2", "fma", "f16c", "bmi1",
    "bmi2", "lzcnt", "movbe",
];
pub(super) type CpuFeatures = [bool; INSTRUCTIONS.len()];

#[cfg(all(windows, target_arch = "x86_64"))]
pub(super) fn detect() -> CpuFeatures {
    use std::is_x86_feature_detected as has;
    // Rust's AVX detection requires OSXSAVE and XCR0 XMM/YMM state.
    [
        has!("sse2"),
        has!("sse3"),
        has!("ssse3"),
        has!("sse4.1"),
        has!("sse4.2"),
        has!("popcnt"),
        has!("avx"),
        has!("avx2"),
        has!("fma"),
        has!("f16c"),
        has!("bmi1"),
        has!("bmi2"),
        has!("lzcnt"),
        has!("movbe"),
    ]
}

pub(super) fn select_optimized(features: CpuFeatures, portable: bool, available: bool) -> bool {
    !portable && available && features.into_iter().all(|supported| supported)
}

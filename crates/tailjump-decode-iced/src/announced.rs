/*
 * @file announced.rs
 * @brief Which instructions the emulated processor does not have.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief Which instructions the emulated processor does not have.

use iced_x86::{CpuidFeature as Feature, Instruction};

/// @brief Tells whether an instruction belongs to an extension that
/// `tailjump_core::cpu::cpuid` does not announce, so that the processor raises
/// #UD for it.
///
/// @param instruction A valid instruction.
///
/// @return Whether it does. For an extension whose encodings an older processor
/// executes as something else, or as nothing, it is `false`.
pub fn is_absent(instruction: &Instruction) -> bool {
    instruction
        .cpuid_features()
        .iter()
        .any(|feature| !is_present(*feature))
}

/// @brief Tells whether the processor has an extension, or may do something else
/// than #UD with its encodings.
///
/// @param feature The extension.
///
/// @return Whether it does.
const fn is_present(feature: Feature) -> bool {
    use Feature as F;
    let announced = matches!(
        feature,
        F::INTEL8086
            | F::INTEL8086_ONLY
            | F::INTEL186
            | F::INTEL286
            | F::INTEL286_ONLY
            | F::INTEL386
            | F::INTEL386_ONLY
            | F::INTEL486
            | F::X64
            | F::CLFSH
            | F::CMOV
            | F::CPUID
            | F::CX8
            | F::FPU
            | F::FPU287
            | F::FPU387
            | F::FXSR
            | F::MMX
            | F::MSR
            | F::MULTIBYTENOP
            | F::PAUSE
            | F::RDPMC
            | F::SEP
            | F::SMM
            | F::SSE
            | F::SSE2
            | F::SYSCALL
            | F::TSC
    );
    // Hints, and encodings with a prefix that an older processor ignores.
    let harmless = matches!(
        feature,
        F::CET_IBT
            | F::CET_SS
            | F::CLDEMOTE
            | F::CLFLUSHOPT
            | F::MPX
            | F::PREFETCHITI
            | F::PREFETCHW
            | F::PREFETCHWT1
            | F::WBNOINVD
    );
    announced || harmless
}

/*
 * @file text.rs
 * @brief Text of an instruction in Intel syntax.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Text of an instruction in Intel syntax.

use alloc::string::String;

use iced_x86::{FormatMnemonicOptions, Formatter, Instruction, IntelFormatter, MemorySizeOptions};

/// @brief Writes a whole instruction.
///
/// @param instruction A valid instruction.
///
/// @return The text.
pub fn whole(instruction: &Instruction) -> String {
    let mut text = String::new();
    formatter().format(instruction, &mut text);
    text
}

/// @brief Writes the name of an instruction only.
///
/// @param instruction A valid instruction.
///
/// @return The mnemonic, without prefixes.
pub fn mnemonic(instruction: &Instruction) -> String {
    let mut text = String::new();
    formatter().format_mnemonic_options(instruction, &mut text, FormatMnemonicOptions::NO_PREFIXES);
    text
}

/// @brief Sets the style: numbers as in C, and the size of every memory operand.
///
/// It is close to what `objdump -M intel` prints, so that both can be compared.
///
/// @return The formatter.
fn formatter() -> IntelFormatter {
    let mut formatter = IntelFormatter::new();
    let options = formatter.options_mut();
    options.set_hex_prefix("0x");
    options.set_hex_suffix("");
    options.set_uppercase_hex(false);
    options.set_small_hex_numbers_in_decimal(false);
    options.set_branch_leading_zeros(false);
    options.set_show_branch_size(false);
    options.set_memory_size_options(MemorySizeOptions::Always);
    // As it is encoded: `[rip+0x10]` and not the address, which would look like
    // an operand with an absolute address.
    options.set_rip_relative_addresses(true);
    formatter
}
